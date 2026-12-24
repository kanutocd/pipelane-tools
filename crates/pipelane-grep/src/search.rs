//! The pipelines. Ordered mode buffers each input and lets the one that is next
//! in line write directly; unordered mode writes chunks as they are ready.

use crate::input::{Blocks, Input};
use crate::spill::{Budget, Buffer};
use pipelane::{stream, Pipelane};
use regex::bytes::Regex;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

pub struct Search {
    pub pattern: Regex,
    pub lanes: usize,
    pub budget: Arc<Budget>,
}

/// State of one run, shared with the lanes.
#[derive(Default)]
struct Run {
    /// Nothing more will be written. Checked before every read of an input.
    stop: Arc<AtomicBool>,
    /// Index of the input that may write directly in ordered mode.
    turn: AtomicUsize,
}

/// What the writer has seen, and the exit status that follows from it.
struct Report {
    run: Arc<Run>,
    failed: bool,
    /// A source may be blocked in a read, which pipelane cannot cancel.
    exit_on_stop: bool,
}

impl Report {
    fn problem(&mut self, message: &str) {
        self.failed = true;
        // A closed stderr leaves nowhere to report it.
        let _ = writeln!(io::stderr(), "pl-grep: {message}");
    }

    /// Ends the run after an error that no other input can get past.
    fn abort(&mut self, error: &io::Error) {
        self.run.stop.store(true, Ordering::Relaxed);
        if error.kind() != io::ErrorKind::BrokenPipe {
            self.problem(&error.to_string());
        }
        if self.exit_on_stop {
            std::process::exit(i32::from(self.status()));
        }
    }

    fn status(&self) -> u8 {
        if self.failed {
            pipelane_tools_core::EXIT_ERROR
        } else {
            0
        }
    }

    fn stopped(&self) -> bool {
        self.run.stop.load(Ordering::Relaxed)
    }
}

fn write(chunk: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(chunk)?;
    out.flush()
}

/// The matching lines of a block, each with `prefix` and a newline.
fn grep(pattern: &Regex, prefix: &[u8], block: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in block.split_inclusive(|&b| b == b'\n') {
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        if pattern.is_match(text) {
            out.extend_from_slice(prefix);
            out.extend_from_slice(text);
            out.push(b'\n');
        }
    }
    out
}

/// The matches in one input, one line-aligned chunk per block, which is empty
/// when the block has none. An `Err` is a message about this input; the run
/// goes on.
struct Matches {
    input: Input,
    opened: bool,
    blocks: Option<Blocks>,
    pattern: Regex,
    prefix: Vec<u8>,
    stop: Arc<AtomicBool>,
}

impl Matches {
    fn error(&self, error: &io::Error) -> String {
        format!("{}: {error}", String::from_utf8_lossy(&self.input.label()))
    }
}

impl Iterator for Matches {
    type Item = Result<Vec<u8>, String>;

    fn next(&mut self) -> Option<Self::Item> {
        if !self.opened {
            self.opened = true;
            if self.stop.load(Ordering::Relaxed) {
                return None;
            }
            match self.input.open() {
                Ok(reader) => {
                    let live = matches!(self.input, Input::Stdin);
                    self.blocks = Some(Blocks::new(reader, live, Arc::clone(&self.stop)));
                }
                Err(error) => return Some(Err(self.error(&error))),
            }
        }
        Some(match self.blocks.as_mut()?.next()? {
            Ok(block) => Ok(grep(&self.pattern, &self.prefix, &block)),
            Err(error) => Err(self.error(&error)),
        })
    }
}

/// What a lane hands to the writer for one input.
struct Done {
    index: usize,
    buffer: Buffer,
    problems: Vec<String>,
    fatal: Option<io::Error>,
}

impl Search {
    /// Searches every input and returns the exit status.
    pub fn run(self, inputs: Vec<Input>, unordered: bool) -> u8 {
        let run = Arc::new(Run::default());
        let mut report = Report {
            run: Arc::clone(&run),
            failed: false,
            exit_on_stop: inputs.iter().any(|i| matches!(i, Input::Stdin)),
        };
        if let [Input::Stdin] = inputs[..] {
            self.stdin(unordered, &mut report);
        } else {
            self.files(inputs, unordered, &run, &mut report);
        }
        report.status()
    }

    /// Lanes share the blocks of stdin, so one stream is searched in parallel.
    fn stdin(self, unordered: bool, report: &mut Report) {
        let reader = match Input::Stdin.open() {
            Ok(reader) => reader,
            Err(error) => return report.problem(&format!("(standard input): {error}")),
        };
        let blocks = stream(Blocks::new(reader, true, Arc::clone(&report.run.stop)));
        let pattern = self.pattern;
        let search = move |block: io::Result<Vec<u8>>| block.map(|b| grep(&pattern, b"", &b));
        let found = if unordered {
            blocks.pipe_n(self.lanes, search)
        } else {
            blocks.pipe_ordered_n(self.lanes, search)
        };
        found.for_each(|chunk| match chunk {
            _ if report.stopped() => {}
            Ok(chunk) => {
                if let Err(error) = write(&chunk) {
                    report.abort(&error);
                }
            }
            Err(error) => report.problem(&format!("(standard input): {error}")),
        });
    }

    fn files(self, inputs: Vec<Input>, unordered: bool, run: &Arc<Run>, report: &mut Report) {
        let Self {
            pattern,
            lanes,
            budget,
        } = self;
        let named = inputs.len() > 1;
        // Only the first `-` reads stdin: lanes must not share it.
        let mut seen_stdin = false;
        let inputs: Vec<Input> = inputs
            .into_iter()
            .filter(|i| !matches!(i, Input::Stdin) || !std::mem::replace(&mut seen_stdin, true))
            .collect();
        let lanes = lanes.min(inputs.len());
        let stop = Arc::clone(&run.stop);
        let open = move |input: Input| {
            let mut prefix = Vec::new();
            if named {
                prefix = input.label();
                prefix.push(b':');
            }
            Matches {
                input,
                opened: false,
                blocks: None,
                // A clone per input, so lanes do not contend for one.
                pattern: pattern.clone(),
                prefix,
                stop: Arc::clone(&stop),
            }
        };
        if unordered {
            stream(inputs)
                .flat_pipe_n(lanes, move |input| {
                    open(input).filter(|item| !matches!(item, Ok(chunk) if chunk.is_empty()))
                })
                .for_each(|item| match item {
                    _ if report.stopped() => {}
                    Ok(chunk) => {
                        if let Err(error) = write(&chunk) {
                            report.abort(&error);
                        }
                    }
                    Err(message) => report.problem(&message),
                });
        } else {
            let indexed: Vec<(usize, Input)> = inputs.into_iter().enumerate().collect();
            ordered(stream(indexed), lanes, open, budget, run, report);
        }
    }
}

/// Only the writer moves the turn, after it has written everything before it,
/// so there is never more than one writer.
fn ordered(
    source: Pipelane<(usize, Input)>,
    lanes: usize,
    open: impl Fn(Input) -> Matches + Send + Sync + 'static,
    budget: Arc<Budget>,
    run: &Arc<Run>,
    report: &mut Report,
) {
    let lane_run = Arc::clone(run);
    source
        .pipe_ordered_n(lanes, move |(index, input): (usize, Input)| {
            let mut done = Done {
                index,
                buffer: Buffer::new(Arc::clone(&budget)),
                problems: Vec::new(),
                fatal: None,
            };
            for item in open(input) {
                let chunk = match item {
                    Ok(chunk) => chunk,
                    Err(problem) => {
                        done.problems.push(problem);
                        continue;
                    }
                };
                let result = if lane_run.turn.load(Ordering::Acquire) == index {
                    done.buffer
                        .drain_to(&mut io::stdout())
                        .and_then(|()| write(&chunk))
                        // Nothing more can be written, so stop the other lanes
                        // now rather than when the writer gets this result.
                        .inspect_err(|_| lane_run.stop.store(true, Ordering::Relaxed))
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
            // After an abort, later results are dropped unwritten. The stop
            // flag alone does not say so: a lane may have set it for an input
            // whose result is still to come.
            if report.run.turn.load(Ordering::Relaxed) != done.index {
                return;
            }
            let written = match done.fatal.take() {
                Some(error) => Err(error),
                None => done
                    .buffer
                    .drain_to(&mut io::stdout())
                    .and_then(|()| io::stdout().flush()),
            };
            for problem in &done.problems {
                report.problem(problem);
            }
            match written {
                Ok(()) => report.run.turn.store(done.index + 1, Ordering::Release),
                Err(error) => report.abort(&error),
            }
        });
}
