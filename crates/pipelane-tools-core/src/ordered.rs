//! Output in input order. Lanes buffer what they produce, except that the input
//! next in line writes directly.

use crate::input::Input;
use crate::spill::{Budget, Buffer};
use pipelane::stream;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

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
    // The index of the input that may write directly. Only this thread moves
    // it, after writing everything before, so there is never a second writer.
    let turn = Arc::new(AtomicUsize::new(0));
    let out = Arc::new(out);
    let (lane_turn, lane_out) = (Arc::clone(&turn), Arc::clone(&out));
    let indexed: Vec<(usize, I)> = inputs.into_iter().enumerate().collect();
    stream(indexed)
        .pipe_ordered_n(lanes, move |(index, input): (usize, I)| {
            let mut done = Done {
                index,
                buffer: Buffer::new(Arc::clone(&budget)),
                matched: false,
                problems: Vec::new(),
                fatal: None,
            };
            if matches!(input.as_ref(), Input::Stdin) {
                while lane_turn.load(Ordering::Acquire) != index && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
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
                let result = if lane_turn.load(Ordering::Acquire) == index {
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
            if turn.load(Ordering::Relaxed) != done.index {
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
                turn.store(done.index + 1, Ordering::Release);
            }
        });
}
