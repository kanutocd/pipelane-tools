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

struct Done {
    index: usize,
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
    let indexed: Vec<(usize, I)> = inputs.into_iter().enumerate().collect();
    stream(indexed)
        .pipe_ordered_n(lanes, move |(index, input): (usize, I)| {
            // The input next in line never waits, so this cannot deadlock.
            let held_back = |turn: usize| {
                if matches!(input.as_ref(), Input::Stdin) {
                    index > turn
                } else {
                    index >= turn.saturating_add(lead)
                }
            };
            lane_turn.wait_while(held_back, &stop);
            let mut done = Done {
                index,
                buffer: Buffer::new(Arc::clone(&budget)),
                matched: false,
                problems: Vec::new(),
                fatal: None,
            };
            for item in open(input) {
                let chunk = match item {
                    Ok(chunk) => {
                        done.matched |= chunk.matched;
                        chunk.bytes
                    }
                    Err(problem) => {
                        done.problems.push(problem);
                        continue;
                    }
                };
                let result = if lane_turn.get() == index {
                    let mut out = lane_out();
                    done.buffer
                        .drain_to(&mut out)
                        .and_then(|()| out.write_all(&chunk))
                        .and_then(|()| out.flush())
                        // Stop the other lanes now rather than when the writer
                        // gets this result.
                        .inspect_err(|_| stop.store(true, Ordering::Relaxed))
                } else if chunk.is_empty() {
                    Ok(())
                } else {
                    done.buffer.push(chunk)
                };
                if let Err(error) = result {
                    done.fatal = Some(error);
                    break;
                }
            }
            done
        })
        .for_each(|mut done| {
            // After an error, later results are dropped unwritten. The stop
            // flag alone does not say so: a lane may have set it for an input
            // whose result is still to come.
            if turn.get() != done.index {
                return;
            }
            let written = match done.fatal.take() {
                Some(error) => Err(error),
                None => {
                    let mut out = out();
                    done.buffer.drain_to(&mut out).and_then(|()| out.flush())
                }
            };
            let ok = written.is_ok();
            finished(Finished {
                matched: done.matched,
                problems: done.problems,
                written,
            });
            if ok {
                turn.set(done.index + 1);
            } else {
                // The turn will not move again, so release any lane waiting.
                writer_stop.store(true, Ordering::Relaxed);
                turn.wake();
            }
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
}
