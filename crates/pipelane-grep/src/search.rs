//! The pipelines. Ordered mode buffers each input and lets the one that is next
//! in line write directly; unordered mode writes chunks as they are ready.

use pipelane::{stream, Pipelane};
use pipelane_tools_core::input::{Blocks, Input};
use pipelane_tools_core::spill::{Budget, Buffer};
use regex::bytes::Regex;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// What is printed for the matches of an input.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Lines,
    /// `-c`
    Count,
    /// `-l`
    Names,
    /// `-q`
    Quiet,
}

/// How to search, shared with the lanes.
#[derive(Clone, Copy)]
pub struct Options {
    pub output: Output,
    pub line_numbers: bool,
    /// Matching lines to stop after, in each input.
    pub max_count: u64,
    pub no_names: bool,
}

impl Options {
    /// `-l` and `-q` know their answer after one match.
    fn limit(&self) -> u64 {
        match self.output {
            Output::Lines | Output::Count => self.max_count,
            Output::Names | Output::Quiet => self.max_count.min(1),
        }
    }

    /// Whether reading has to stop as soon as the answer is known.
    fn stops_early(&self) -> bool {
        self.limit() != u64::MAX
    }
}

pub struct Search {
    pub pattern: Regex,
    pub lanes: usize,
    pub budget: Arc<Budget>,
    pub options: Options,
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
    matched: bool,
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
            u8::from(!self.matched)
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

/// Matches up to `limit` lines of a block and returns how many matched. With
/// `output`, also returns them, each with the prefix, its line number if the
/// first line's number is given, and a newline.
fn scan(
    pattern: &Regex,
    block: &[u8],
    limit: u64,
    output: Option<(&[u8], Option<u64>)>,
) -> (Vec<u8>, u64) {
    let mut out = Vec::new();
    let mut found = 0;
    for (offset, line) in (0..).zip(block.split_inclusive(|&b| b == b'\n')) {
        if found == limit {
            break;
        }
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        if !pattern.is_match(text) {
            continue;
        }
        found += 1;
        if let Some((prefix, first)) = output {
            out.extend_from_slice(prefix);
            if let Some(first) = first {
                out.extend_from_slice(format!("{}:", first + offset).as_bytes());
            }
            out.extend_from_slice(text);
            out.push(b'\n');
        }
    }
    (out, found)
}

fn newlines(block: &[u8]) -> u64 {
    block.iter().filter(|&&b| b == b'\n').count() as u64
}

/// Output of an input, ending on a line boundary. It can be empty.
struct Chunk {
    bytes: Vec<u8>,
    /// A line matched in the making of this chunk.
    matched: bool,
}

/// The output for one input: one chunk per block, then the count or name if
/// that was asked for. An `Err` is a message about this input; the run goes on.
struct Matches {
    input: Input,
    opened: bool,
    blocks: Option<Blocks>,
    pattern: Regex,
    options: Options,
    prefix: Vec<u8>,
    /// Number of the next line.
    line: u64,
    found: u64,
    finished: bool,
    stop: Arc<AtomicBool>,
}

impl Matches {
    fn error(&self, error: &io::Error) -> String {
        format!("{}: {error}", String::from_utf8_lossy(&self.input.label()))
    }

    fn summary(&self) -> Option<Chunk> {
        let bytes = match self.options.output {
            Output::Count => [&self.prefix[..], format!("{}\n", self.found).as_bytes()].concat(),
            Output::Names if self.found > 0 => [&self.input.label()[..], b"\n"].concat(),
            _ => return None,
        };
        Some(Chunk {
            bytes,
            matched: self.found > 0,
        })
    }
}

impl Iterator for Matches {
    type Item = Result<Chunk, String>;

    fn next(&mut self) -> Option<Self::Item> {
        let limit = self.options.limit();
        // Like `grep`, `-m0` does not even open the input.
        if self.finished || limit == 0 || self.stop.load(Ordering::Relaxed) {
            return None;
        }
        if !self.opened {
            self.opened = true;
            match self.input.open() {
                Ok(reader) => {
                    let live = matches!(self.input, Input::Stdin);
                    self.blocks = Some(Blocks::new(reader, live, Arc::clone(&self.stop)));
                }
                Err(error) => {
                    self.finished = true;
                    return Some(Err(self.error(&error)));
                }
            }
        }
        if self.found < limit {
            match self.blocks.as_mut()?.next() {
                Some(Ok(block)) => {
                    let number = self.options.line_numbers.then_some(self.line);
                    let lines = (self.options.output == Output::Lines)
                        .then_some((&self.prefix[..], number));
                    let (bytes, found) = scan(&self.pattern, &block, limit - self.found, lines);
                    self.found += found;
                    if number.is_some() {
                        self.line += newlines(&block);
                    }
                    return Some(Ok(Chunk {
                        bytes,
                        matched: found > 0,
                    }));
                }
                Some(Err(error)) => {
                    self.line += 1; // a skipped line still has a number
                    return Some(Err(self.error(&error)));
                }
                None => {}
            }
        }
        self.finished = true;
        self.blocks = None;
        // A stopped search has no total to report.
        if self.stop.load(Ordering::Relaxed) {
            return None;
        }
        self.summary().map(Ok)
    }
}

/// What a lane hands to the writer for one input.
struct Done {
    index: usize,
    buffer: Buffer,
    matched: bool,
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
            matched: false,
            exit_on_stop: inputs.iter().any(|i| matches!(i, Input::Stdin)),
        };
        // Lanes that share stdin read ahead of each other, so a search that must
        // stop at a match reads it in one lane, like a file.
        if matches!(inputs[..], [Input::Stdin]) && !self.options.stops_early() {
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
        let Options {
            output,
            line_numbers,
            ..
        } = self.options;
        // Lanes get blocks out of turn, so each is numbered before it is sent.
        let mut next = 1;
        let blocks = Blocks::new(reader, true, Arc::clone(&report.run.stop)).map(move |block| {
            let first = next;
            if line_numbers {
                next += block.as_ref().map_or(1, |b| newlines(b));
            }
            (first, block)
        });
        let pattern = self.pattern;
        let search = move |(first, block): (u64, io::Result<Vec<u8>>)| {
            let lines =
                (output == Output::Lines).then_some((&b""[..], line_numbers.then_some(first)));
            block.map(|b| scan(&pattern, &b, u64::MAX, lines))
        };
        let found = if unordered {
            stream(blocks).pipe_n(self.lanes, search)
        } else {
            stream(blocks).pipe_ordered_n(self.lanes, search)
        };
        let mut total = 0;
        found.for_each(|result| match result {
            _ if report.stopped() => {}
            Ok((bytes, found)) => {
                total += found;
                report.matched |= found > 0;
                if let Err(error) = write(&bytes) {
                    report.abort(&error);
                }
            }
            Err(error) => report.problem(&format!("(standard input): {error}")),
        });
        if output == Output::Count && !report.stopped() {
            if let Err(error) = write(format!("{total}\n").as_bytes()) {
                report.abort(&error);
            }
        }
    }

    fn files(self, inputs: Vec<Input>, unordered: bool, run: &Arc<Run>, report: &mut Report) {
        let Self {
            pattern,
            lanes,
            budget,
            options,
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
            if named && !options.no_names {
                prefix = input.label();
                prefix.push(b':');
            }
            Matches {
                input,
                opened: false,
                blocks: None,
                options,
                line: 1,
                found: 0,
                finished: false,
                // A clone per input, so lanes do not contend for one.
                pattern: pattern.clone(),
                prefix,
                stop: Arc::clone(&stop),
            }
        };
        // `-q` prints nothing, so any order will do and the first match ends it.
        if unordered || options.output == Output::Quiet {
            stream(inputs)
                .flat_pipe_n(lanes, move |input| {
                    open(input)
                        .filter(|item| !matches!(item, Ok(c) if c.bytes.is_empty() && !c.matched))
                })
                .for_each(|item| match item {
                    _ if report.stopped() => {}
                    Ok(chunk) => {
                        report.matched |= chunk.matched;
                        // A match is success even after an error. Nothing is
                        // left to write, and a lane may be blocked in a read.
                        if chunk.matched && options.output == Output::Quiet {
                            std::process::exit(0);
                        }
                        if let Err(error) = write(&chunk.bytes) {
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
            report.matched |= done.matched;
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
