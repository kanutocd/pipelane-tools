//! The pipelines. Ordered mode buffers each input and lets the one that is next
//! in line write directly; unordered mode writes chunks as they are ready.

use crate::context::{Around, Context, SEPARATOR};
use crate::matcher::{newlines, Matcher};
use pipelane::stream;
use pipelane_tools_core::input::{Blocks, Input};
use pipelane_tools_core::ordered::{write_in_groups, Chunk, Finished};
use pipelane_tools_core::output::{stdout, Stdout};
use pipelane_tools_core::segments::{split, Segment, SEGMENT};
use pipelane_tools_core::spill::Budget;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    /// `-A`, `-B` or `-C`.
    pub around: Option<Around>,
}

impl Options {
    /// `-l` and `-q` know their answer after one match.
    fn limit(&self) -> u64 {
        match self.output {
            Output::Lines | Output::Count => self.max_count,
            Output::Names | Output::Quiet => self.max_count.min(1),
        }
    }

    /// The context to print, which only the lines themselves can have.
    fn context(&self) -> Option<Around> {
        self.around.filter(|_| self.output == Output::Lines)
    }

    /// Whether reading has to stop as soon as the answer is known.
    fn stops_early(&self) -> bool {
        self.limit() != u64::MAX
    }

    /// Whether large files may be searched in segments. Line numbers and
    /// context need the lines before, and `-m` the matches before.
    fn may_split(&self) -> bool {
        self.max_count == u64::MAX
            && self.context().is_none()
            && !(self.line_numbers && self.output == Output::Lines)
    }
}

pub struct Search {
    pub pattern: Matcher,
    pub lanes: usize,
    /// Whether more than one file argument was given.
    pub several: bool,
    pub budget: Arc<Budget>,
    pub options: Options,
}

/// What the writer has seen, and the exit status that follows from it.
struct Report {
    /// Nothing more will be written. Checked before every read of an input.
    stop: Arc<AtomicBool>,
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
        self.stop.store(true, Ordering::Relaxed);
        if error.kind() != io::ErrorKind::BrokenPipe {
            self.problem(&error.to_string());
        }
        if self.exit_on_stop {
            std::process::exit(i32::from(self.status()));
        }
    }

    fn finished(&mut self, done: Finished) {
        self.matched |= done.matched;
        for problem in &done.problems {
            self.problem(problem);
        }
        if let Err(error) = done.written {
            self.abort(&error);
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
        self.stop.load(Ordering::Relaxed)
    }
}

fn write(chunk: &[u8]) -> io::Result<()> {
    let mut out = stdout();
    out.write_all(chunk)?;
    out.flush()
}

/// Standard output without the first of the context separators, which has no
/// group before it to be separated from.
struct Separated {
    out: Stdout,
    /// Bytes of it still to drop, shared by every writer.
    drop: Arc<AtomicUsize>,
}

impl Write for Separated {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let dropped = self.drop.load(Ordering::Acquire).min(bytes.len());
        if dropped > 0 {
            self.drop.fetch_sub(dropped, Ordering::AcqRel);
            return Ok(dropped);
        }
        self.out.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// What the segments of one file find between them.
struct Tally {
    /// Segments not yet finished. The last one prints the count or the name,
    /// which is all the output the file then has, so it is in place.
    left: AtomicUsize,
    found: AtomicU64,
    /// No count or name is due: the file is binary, or could not be opened,
    /// which one segment reports.
    silent: AtomicBool,
}

/// A segment on its way to a lane.
struct Job {
    segment: Segment,
    /// Shared by the segments of a split file.
    tally: Option<Arc<Tally>>,
}

impl AsRef<Input> for Job {
    fn as_ref(&self) -> &Input {
        self.segment.input()
    }
}

/// The output for one segment: one chunk per block, then the count or name if
/// that was asked for. An `Err` is a message about its input; the run goes on.
struct Matches {
    job: Job,
    opened: bool,
    blocks: Option<Blocks>,
    pattern: Matcher,
    options: Options,
    prefix: Vec<u8>,
    /// Number of the next line.
    line: u64,
    found: u64,
    /// Set if context is printed, which then does all the output.
    context: Option<Context>,
    finished: bool,
    stop: Arc<AtomicBool>,
}

impl Matches {
    fn error(&self, error: &io::Error) -> String {
        let label = self.job.segment.input().label();
        format!("{}: {error}", String::from_utf8_lossy(&label))
    }

    /// Whether `-l` already has its answer from another segment of the file.
    fn answered(&self) -> bool {
        self.options.output == Output::Names
            && (self.job.tally.as_ref()).is_some_and(|t| t.found.load(Ordering::Acquire) > 0)
    }

    /// Leaves the whole input unsearched and unmentioned.
    fn skip(&mut self) {
        self.finished = true;
        if let Some(tally) = &self.job.tally {
            tally.silent.store(true, Ordering::Release);
        }
    }

    fn open(&mut self) -> Option<String> {
        self.opened = true;
        match self.job.segment.open_text() {
            Ok(None) => {
                self.skip();
                None
            }
            Ok(Some(reader)) => {
                let live = matches!(self.job.segment.input(), Input::Stdin);
                self.blocks = Some(Blocks::new(reader, live, Arc::clone(&self.stop)));
                None
            }
            Err(error) => {
                if let Some(tally) = &self.job.tally {
                    if tally.silent.swap(true, Ordering::AcqRel) {
                        return None;
                    }
                } else {
                    self.finished = true;
                }
                Some(self.error(&error))
            }
        }
    }

    /// The count or name of a whole input, once all of it has been searched.
    fn summary(&self) -> Option<Chunk> {
        let found = match &self.job.tally {
            None => self.found,
            Some(tally) => {
                let last = tally.left.fetch_sub(1, Ordering::AcqRel) == 1;
                if !last || tally.silent.load(Ordering::Acquire) {
                    return None;
                }
                tally.found.load(Ordering::Acquire)
            }
        };
        let bytes = match self.options.output {
            Output::Count => [&self.prefix[..], format!("{found}\n").as_bytes()].concat(),
            Output::Names if found > 0 => [&self.job.segment.input().label()[..], b"\n"].concat(),
            _ => return None,
        };
        Some(Chunk {
            bytes,
            matched: found > 0,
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
        if !self.opened && !self.answered() {
            if let Some(message) = self.open() {
                return Some(Err(message));
            }
            if self.finished {
                return None;
            }
        }
        let owes = self.context.as_ref().is_some_and(Context::owes);
        if (self.found < limit || owes) && !self.answered() {
            match self.blocks.as_mut().and_then(Iterator::next) {
                Some(Ok(block)) => {
                    let number = self.options.line_numbers.then_some(self.line);
                    let lines = (self.options.output == Output::Lines)
                        .then_some((&self.prefix[..], number));
                    let (bytes, found) = match &mut self.context {
                        None => self.pattern.scan(&block, limit - self.found, lines),
                        Some(context) => context.scan(&self.pattern, &block, limit - self.found),
                    };
                    self.found += found;
                    if let Some(tally) = &self.job.tally {
                        tally.found.fetch_add(found, Ordering::AcqRel);
                    }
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
                    if let Some(context) = &mut self.context {
                        context.skip();
                    }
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

/// Large plain files become several jobs, unless the options rule that out.
fn jobs(inputs: Vec<Input>, options: Options) -> Vec<Job> {
    let size = if options.may_split() {
        SEGMENT
    } else {
        u64::MAX
    };
    let mut tally = None;
    split(inputs, size)
        .into_iter()
        .map(|segment| {
            if segment.is_first() {
                tally = (segment.parts() > 1).then(|| {
                    Arc::new(Tally {
                        left: AtomicUsize::new(segment.parts()),
                        found: AtomicU64::new(0),
                        silent: AtomicBool::new(false),
                    })
                });
            }
            Job {
                segment,
                tally: tally.clone(),
            }
        })
        .collect()
}

/// Small files that a lane takes at once. Fixed by measurement, whatever `-j`.
const GROUP: usize = 16;

/// Puts neighbouring small files together. Every other job stays on its own.
fn group(jobs: Vec<Job>, size: usize) -> Vec<Vec<Job>> {
    let mut groups: Vec<Vec<Job>> = Vec::new();
    for job in jobs {
        match groups.last_mut() {
            Some(last)
                if job.segment.is_small()
                    && last.len() < size
                    && last.iter().all(|j| j.segment.is_small()) =>
            {
                last.push(job);
            }
            _ => groups.push(vec![job]),
        }
    }
    groups
}

impl Search {
    /// Searches every input and returns the exit status.
    /// `problems` are what was already found wrong with the arguments.
    pub fn run(self, inputs: Vec<Input>, unordered: bool, problems: &[String]) -> u8 {
        let mut report = Report {
            stop: Arc::default(),
            failed: false,
            matched: false,
            exit_on_stop: inputs.iter().any(|i| matches!(i, Input::Stdin)),
        };
        for problem in problems {
            report.problem(problem);
        }
        // Lanes that share stdin read ahead of each other, so a search that must
        // stop at a match reads it in one lane, like a file.
        let one_lane = self.options.stops_early() || self.options.context().is_some();
        if matches!(inputs[..], [Input::Stdin]) && !one_lane {
            self.stdin(unordered, &mut report);
        } else {
            self.files(inputs, unordered, &mut report);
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
        let blocks = Blocks::new(reader, true, Arc::clone(&report.stop)).map(move |block| {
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
            block.map(|b| pattern.scan(&b, u64::MAX, lines))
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

    fn files(self, inputs: Vec<Input>, unordered: bool, report: &mut Report) {
        let Self {
            pattern,
            lanes,
            budget,
            options,
            several,
        } = self;
        // A file found in a directory is named even if it is the only one.
        let named = several || inputs.iter().any(|i| matches!(i, Input::Walked(_)));
        // A directory can be empty.
        if inputs.is_empty() {
            return;
        }
        // Only the first `-` reads stdin: lanes must not share it.
        let mut seen_stdin = false;
        let inputs: Vec<Input> = inputs
            .into_iter()
            .filter(|i| !matches!(i, Input::Stdin) || !std::mem::replace(&mut seen_stdin, true))
            .collect();
        let jobs = jobs(inputs, options);
        let lanes = lanes.min(jobs.len());
        let stop = Arc::clone(&report.stop);
        let open = move |job: Job| {
            let mut prefix = Vec::new();
            if named && !options.no_names {
                prefix = job.segment.input().label();
                prefix.push(b':');
            }
            let context = options.context().map(|around| {
                let name = prefix.strip_suffix(b":").unwrap_or_default().to_vec();
                Context::new(around, options.line_numbers, name)
            });
            Matches {
                context,
                job,
                opened: false,
                blocks: None,
                options,
                line: 1,
                found: 0,
                finished: false,
                // A clone per job, so lanes do not contend for one.
                pattern: pattern.clone(),
                prefix,
                stop: Arc::clone(&stop),
            }
        };
        // `-q` prints nothing, so any order will do and the first match ends it.
        // A group of context lines must not be split by another input's, so
        // with context the output is ordered even if that was not asked.
        let context = options.context();
        if (unordered && context.is_none()) || options.output == Output::Quiet {
            stream(jobs)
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
            let stop = Arc::clone(&report.stop);
            let groups = group(jobs, GROUP);
            let lanes = lanes.min(groups.len());
            let separated = context.is_some_and(|around| around.separator);
            let drop = Arc::new(AtomicUsize::new(if separated {
                SEPARATOR.len()
            } else {
                0
            }));
            let out = move || Separated {
                out: stdout(),
                drop: Arc::clone(&drop),
            };
            write_in_groups(groups, lanes, budget, stop, open, out, |done| {
                report.finished(done);
            });
        }
    }
}
