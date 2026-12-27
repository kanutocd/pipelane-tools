//! Output in input order. Lanes buffer what they produce, except that the input
//! next in line writes directly.

use crate::input::Input;
use crate::spill::{Budget, Buffer};
use pipelane::stream;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// The index of the input that may write directly. Only the writer moves it,
/// after writing everything before, so there is never a second writer.
#[derive(Default)]
struct Turn {
    next: AtomicUsize,
    lock: Mutex<()>,
    moved: Condvar,
}

impl Turn {
    fn get(&self) -> usize {
        self.next.load(Ordering::Acquire)
    }

    fn set(&self, next: usize) {
        self.next.store(next, Ordering::Release);
        self.wake();
    }

    /// Has waiting lanes look again.
    fn wake(&self) {
        // Held by a lane from its check until it sleeps, so none misses this.
        drop(self.lock.lock().unwrap_or_else(PoisonError::into_inner));
        self.moved.notify_all();
    }

    /// Sleeps while `held_back` says so and the run goes on. A lane that waits
    /// by polling instead costs a millisecond an input, which is most of the
    /// time when the inputs are many small files.
    fn wait_while(&self, held_back: impl Fn(usize) -> bool, stop: &AtomicBool) {
        if !held_back(self.get()) {
            return;
        }
        let mut guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        while held_back(self.get()) && !stop.load(Ordering::Relaxed) {
            // The limit is for a `stop` set without a wake.
            guard = self
                .moved
                .wait_timeout(guard, Duration::from_millis(10))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Output made from part of an input, ending on a line boundary unless it is
/// the input's last or part of a split line. It can be empty.
pub struct Chunk {
    /// What to write.
    pub bytes: Vec<u8>,
    /// A flag passed on to the writer, such as whether a line matched.
    pub matched: bool,
}

/// What the writer is told about each input, in order.
pub struct Finished {
    /// Whether any chunk of the input was flagged.
    pub matched: bool,
    /// Messages about the input; the run goes on after them.
    pub problems: Vec<String>,
    /// An error here means nothing more can be written.
    pub written: io::Result<()>,
}

/// What one lane makes of one group.
struct Done {
    index: usize,
    parts: Vec<Part>,
}

/// Output to write before the messages that follow it.
struct Part {
    buffer: Buffer,
    matched: bool,
    problems: Vec<String>,
    fatal: Option<io::Error>,
}

/// Turns each input into chunks on `lanes` lanes and writes them in input order
/// through `out`. An `Err` item is a message about its input. `stop` is set on a
/// write error; `open` is expected to watch it.
///
/// Stdin is not read until it is next in line. A line read earlier would stay
/// buffered for as long as the following read blocks.
///
/// Only `lanes + 2` inputs, counting the one next in line, are started at once.
/// pipelane collects results whether or not the writer keeps up, so without
/// this a slow output would leave lanes filling the buffers and spilling.
pub fn write_in_order<I, C, W>(
    inputs: Vec<I>,
    lanes: usize,
    budget: Arc<Budget>,
    stop: Arc<AtomicBool>,
    open: impl Fn(I) -> C + Send + Sync + 'static,
    out: impl Fn() -> W + Send + Sync + 'static,
    finished: impl FnMut(Finished),
) where
    I: AsRef<Input> + Send + 'static,
    C: Iterator<Item = Result<Chunk, String>>,
    W: Write,
{
    let groups = inputs.into_iter().map(|input| vec![input]).collect();
    write_in_groups(groups, lanes, budget, stop, open, out, finished);
}

/// Like `write_in_order`, but a lane takes a whole group of inputs and hands
/// their results over together. The limit of `lanes + 2` counts groups. An
/// input that is large or live belongs in a group of its own.
pub fn write_in_groups<I, C, W>(
    groups: Vec<Vec<I>>,
    lanes: usize,
    budget: Arc<Budget>,
    stop: Arc<AtomicBool>,
    open: impl Fn(I) -> C + Send + Sync + 'static,
    out: impl Fn() -> W + Send + Sync + 'static,
    mut finished: impl FnMut(Finished),
) where
    I: AsRef<Input> + Send + 'static,
    C: Iterator<Item = Result<Chunk, String>>,
    W: Write,
{
    let turn = Arc::new(Turn::default());
    // Every lane can have an input in hand, with two to spare for uneven ones.
    let lead = lanes.saturating_add(2);
    let out = Arc::new(out);
    let (lane_turn, lane_out) = (Arc::clone(&turn), Arc::clone(&out));
    let writer_stop = Arc::clone(&stop);
    let indexed: Vec<(usize, Vec<I>)> = groups.into_iter().enumerate().collect();
    stream(indexed)
        .pipe_ordered_n(lanes, move |(index, group): (usize, Vec<I>)| {
            // The group next in line never waits, so this cannot deadlock.
            let stdin = group.iter().any(|i| matches!(i.as_ref(), Input::Stdin));
            let held_back = |turn: usize| {
                if stdin {
                    index > turn
                } else {
                    index >= turn.saturating_add(lead)
                }
            };
            lane_turn.wait_while(held_back, &stop);
            let part = || Part {
                buffer: Buffer::new(Arc::clone(&budget)),
                matched: false,
                problems: Vec::new(),
                fatal: None,
            };
            let mut parts = vec![part()];
            'group: for input in group {
                // Messages go between outputs, so the output of a later input
                // must not join what comes before them.
                if parts.last().is_some_and(|p| !p.problems.is_empty()) {
                    parts.push(part());
                }
                // Only the first part may be written from here: the writer
                // has the messages of any before it still to report.
                let direct = parts.len() == 1;
                let Some(current) = parts.last_mut() else {
                    break;
                };
                for item in open(input) {
                    let chunk = match item {
                        Ok(chunk) => {
                            current.matched |= chunk.matched;
                            chunk.bytes
                        }
                        Err(problem) => {
                            current.problems.push(problem);
                            continue;
                        }
                    };
                    let result = if direct && lane_turn.get() == index {
                        let mut out = lane_out();
                        current
                            .buffer
                            .drain_to(&mut out)
                            .and_then(|()| out.write_all(&chunk))
                            .and_then(|()| out.flush())
                            // Stop the other lanes now rather than when the
                            // writer gets this result.
                            .inspect_err(|_| stop.store(true, Ordering::Relaxed))
                    } else if chunk.is_empty() {
                        Ok(())
                    } else {
                        current.buffer.push(chunk)
                    };
                    if let Err(error) = result {
                        current.fatal = Some(error);
                        break 'group;
                    }
                }
            }
            Done { index, parts }
        })
        .for_each(|done| {
            // After an error, later results are dropped unwritten. The stop
            // flag alone does not say so: a lane may have set it for an input
            // whose result is still to come.
            if turn.get() != done.index {
                return;
            }
            for mut part in done.parts {
                let written = match part.fatal.take() {
                    Some(error) => Err(error),
                    None => {
                        let mut out = out();
                        part.buffer.drain_to(&mut out).and_then(|()| out.flush())
                    }
                };
                let ok = written.is_ok();
                finished(Finished {
                    matched: part.matched,
                    problems: part.problems,
                    written,
                });
                if !ok {
                    // The turn will not move again, so release any lane waiting.
                    writer_stop.store(true, Ordering::Relaxed);
                    turn.wake();
                    return;
                }
            }
            turn.set(done.index + 1);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts the chunks written, slowly.
    struct SlowSink(Arc<AtomicUsize>);

    impl Write for SlowSink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(3));
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Lanes held back are woken when the writer moves on, not found by polling.
    #[test]
    fn many_small_inputs_do_not_wait_on_a_timer() {
        let inputs: Vec<Input> = (0..20_000)
            .map(|i| Input::File(i.to_string().into()))
            .collect();
        let started = std::time::Instant::now();
        write_in_order(
            inputs,
            1,
            Arc::new(Budget::new(u64::MAX, std::env::temp_dir())),
            Arc::new(AtomicBool::new(false)),
            |_: Input| std::iter::empty(),
            io::sink,
            |_| {},
        );
        // Polling took over five seconds here.
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    /// What lanes finish ahead of the writer waits in the buffers, so an output
    /// slower than the lanes must hold them back.
    #[test]
    fn lanes_stay_close_behind_a_slow_output() {
        let written = Arc::new(AtomicUsize::new(0));
        let lead = Arc::new(AtomicUsize::new(0));
        let inputs: Vec<Input> = (0..100)
            .map(|i| Input::File(i.to_string().into()))
            .collect();
        let (seen, most) = (Arc::clone(&written), Arc::clone(&lead));
        let sink = Arc::clone(&written);
        let directory = std::env::temp_dir();
        write_in_order(
            inputs,
            4,
            Arc::new(Budget::new(u64::MAX, directory)),
            Arc::new(AtomicBool::new(false)),
            move |input: Input| {
                let index: usize = String::from_utf8_lossy(&input.label())
                    .parse()
                    .expect("a number");
                most.fetch_max(
                    index.saturating_sub(seen.load(Ordering::SeqCst)),
                    Ordering::SeqCst,
                );
                std::iter::once(Ok(Chunk {
                    bytes: b"x".to_vec(),
                    matched: false,
                }))
            },
            move || SlowSink(Arc::clone(&sink)),
            |_| {},
        );
        assert_eq!(written.load(Ordering::SeqCst), 100);
        let lead = lead.load(Ordering::SeqCst);
        assert!(lead <= 6, "a lane was {lead} inputs ahead");
    }

    /// Grouping changes neither the output nor where the messages fall in it.
    #[test]
    fn groups_keep_output_and_messages_in_order() {
        let run = |size: usize| {
            let groups: Vec<Vec<Input>> = (0..40)
                .map(|i| Input::File(i.to_string().into()))
                .collect::<Vec<_>>()
                .chunks(size)
                .map(|g| {
                    g.iter()
                        .map(|i| {
                            Input::File(String::from_utf8_lossy(&i.label()).into_owned().into())
                        })
                        .collect()
                })
                .collect();
            let written = Arc::new(Mutex::new(Vec::new()));
            let (sink, log) = (Arc::clone(&written), Arc::clone(&written));
            write_in_groups(
                groups,
                4,
                Arc::new(Budget::new(u64::MAX, std::env::temp_dir())),
                Arc::new(AtomicBool::new(false)),
                |input: Input| {
                    let name = input.label();
                    let problem = name.ends_with(b"3").then(|| Err("bad".to_owned()));
                    let chunk = Chunk {
                        bytes: [&name[..], b" "].concat(),
                        matched: true,
                    };
                    problem.into_iter().chain([Ok(chunk)])
                },
                move || Shared(Arc::clone(&sink)),
                move |done: Finished| {
                    for problem in done.problems {
                        log.lock().unwrap().extend_from_slice(problem.as_bytes());
                    }
                },
            );
            let out = written.lock().unwrap().clone();
            String::from_utf8(out).unwrap()
        };
        let alone = run(1);
        assert!(alone.contains("3 bad4 "));
        for size in [2, 7, 64] {
            assert_eq!(run(size), alone);
        }
    }

    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}
