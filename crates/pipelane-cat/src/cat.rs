//! The pipelines, and the one writer they share.

use pipelane::stream;
use pipelane_tools_core::input::{Blocks, Input};
use pipelane_tools_core::ordered::{write_in_order, Chunk};
use pipelane_tools_core::output::stdout;
use pipelane_tools_core::spill::Budget;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Where `-n` is up to.
struct Numbering {
    next: u64,
    at_line_start: bool,
}

/// Standard output, numbering lines if asked. Numbers follow what is written,
/// so they run across inputs, and a line joined from two files gets one.
#[derive(Clone)]
struct Out(Option<Arc<Mutex<Numbering>>>);

impl Write for Out {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut out = stdout();
        let Some(numbering) = &self.0 else {
            out.write_all(bytes)?;
            return Ok(bytes.len());
        };
        let mut numbering = numbering.lock().unwrap_or_else(PoisonError::into_inner);
        let mut numbered = Vec::with_capacity(bytes.len() + bytes.len() / 4);
        for line in bytes.split_inclusive(|&b| b == b'\n') {
            if numbering.at_line_start {
                write!(numbered, "{:>6}\t", numbering.next)?;
                numbering.next += 1;
            }
            numbered.extend_from_slice(line);
            numbering.at_line_start = line.ends_with(b"\n");
        }
        out.write_all(&numbered)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        stdout().flush()
    }
}

/// The blocks of one input. An `Err` is a message about it; the run goes on.
struct File {
    input: Input,
    opened: bool,
    blocks: Option<Blocks>,
    /// Copy a very long line in pieces.
    split: bool,
    /// End the last line, so that another input's cannot join it.
    end_lines: bool,
    stop: Arc<AtomicBool>,
}

impl File {
    fn error(&self, error: &io::Error) -> String {
        format!("{}: {error}", String::from_utf8_lossy(&self.input.label()))
    }
}

impl Iterator for File {
    type Item = Result<Chunk, String>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stop.load(Ordering::Relaxed) {
            return None;
        }
        if !self.opened {
            self.opened = true;
            match self.input.open() {
                Ok(reader) => {
                    let live = matches!(self.input, Input::Stdin);
                    let blocks = Blocks::new(reader, live, Arc::clone(&self.stop));
                    self.blocks = Some(if self.split {
                        blocks.split_long_lines()
                    } else {
                        blocks
                    });
                }
                Err(error) => return Some(Err(self.error(&error))),
            }
        }
        Some(match self.blocks.as_mut()?.next()? {
            Ok(mut bytes) => {
                if self.end_lines && !bytes.ends_with(b"\n") {
                    bytes.push(b'\n');
                }
                Ok(Chunk {
                    bytes,
                    matched: false,
                })
            }
            Err(error) => Err(self.error(&error)),
        })
    }
}

/// What the writer has seen.
struct Report {
    stop: Arc<AtomicBool>,
    failed: bool,
    /// A source may be blocked in a read, which pipelane cannot cancel.
    exit_on_stop: bool,
}

impl Report {
    fn problem(&mut self, message: &str) {
        self.failed = true;
        // A closed stderr leaves nowhere to report it.
        let _ = writeln!(io::stderr(), "pl-cat: {message}");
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

    fn status(&self) -> u8 {
        if self.failed {
            pipelane_tools_core::EXIT_ERROR
        } else {
            0
        }
    }
}

pub struct Cat {
    pub number: bool,
    pub unordered: bool,
    pub lanes: usize,
    pub budget: Arc<Budget>,
}

impl Cat {
    /// Prints every input and returns the exit status. `problems` are what was
    /// already found wrong with the arguments.
    pub fn run(self, inputs: Vec<Input>, problems: &[String]) -> u8 {
        // Only the first `-` reads stdin: lanes must not share it.
        let mut seen_stdin = false;
        let inputs: Vec<Input> = inputs
            .into_iter()
            .filter(|i| !matches!(i, Input::Stdin) || !std::mem::replace(&mut seen_stdin, true))
            .collect();
        let mut report = Report {
            stop: Arc::default(),
            failed: false,
            exit_on_stop: seen_stdin,
        };
        for problem in problems {
            report.problem(problem);
        }
        // A directory can be empty.
        if inputs.is_empty() {
            return report.status();
        }
        let lanes = self.lanes.min(inputs.len());
        let several = inputs.len() > 1;
        let unordered = self.unordered;
        let stop = Arc::clone(&report.stop);
        let open = move |input| File {
            input,
            opened: false,
            blocks: None,
            // Pieces of a line would mix with other inputs' lines.
            split: !(unordered && several),
            end_lines: unordered && several,
            stop: Arc::clone(&stop),
        };
        let out = Out(self.number.then(|| {
            Arc::new(Mutex::new(Numbering {
                next: 1,
                at_line_start: true,
            }))
        }));
        if unordered {
            let mut out = out;
            stream(inputs)
                .flat_pipe_n(lanes, open)
                .for_each(|item| match item {
                    _ if report.stop.load(Ordering::Relaxed) => {}
                    Ok(chunk) => {
                        let written = out.write_all(&chunk.bytes).and_then(|()| out.flush());
                        if let Err(error) = written {
                            report.abort(&error);
                        }
                    }
                    Err(message) => report.problem(&message),
                });
        } else {
            let stop = Arc::clone(&report.stop);
            let writer = move || out.clone();
            write_in_order(inputs, lanes, self.budget, stop, open, writer, |done| {
                for problem in &done.problems {
                    report.problem(problem);
                }
                if let Err(error) = done.written {
                    report.abort(&error);
                }
            });
        }
        report.status()
    }
}
