//! The pipelines: a lane summarizes a file, or a block of stdin, and the
//! summaries are merged here.

use crate::expr::Expression;
use crate::summary::{Summary, TooManyGroups};
use pipelane::{stream, Pipelane};
use pipelane_tools_core::input::{Blocks, Input};
use pipelane_tools_core::EXIT_ERROR;
use std::io::{self, Write};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// What one lane made of one input or block.
pub struct Part {
    summary: Result<Summary, TooManyGroups>,
    problems: Vec<String>,
}

#[derive(Clone)]
pub struct Stat {
    pub expression: Arc<Expression>,
    pub max_groups: usize,
}

pub fn report(message: &str) {
    // A closed stderr leaves nowhere to report it.
    let _ = writeln!(io::stderr(), "pl-stat: {message}");
}

fn problem(input: &Input, error: &io::Error) -> String {
    format!("{}: {error}", String::from_utf8_lossy(&input.label()))
}

fn blocks(input: &Input) -> io::Result<Blocks> {
    let live = matches!(input, Input::Stdin);
    // Nothing is written before the end, so there is no reason to stop early.
    let never = Arc::new(AtomicBool::new(false));
    Ok(Blocks::new(input.open()?, live, never))
}

impl Stat {
    /// Summarizes one block, or an error met in reading it.
    fn block(&self, input: &Input, block: io::Result<Vec<u8>>) -> Part {
        let mut summary = Summary::default();
        let mut problems = Vec::new();
        let summary = match block {
            Ok(block) => summary
                .add(&self.expression, self.max_groups, &block)
                .map(|()| summary),
            Err(error) => {
                problems.push(problem(input, &error));
                Ok(summary)
            }
        };
        Part { summary, problems }
    }

    fn file(&self, input: &Input) -> Part {
        let mut summary = Summary::default();
        let mut problems = Vec::new();
        let blocks = match blocks(input) {
            Ok(blocks) => Some(blocks),
            Err(error) => {
                problems.push(problem(input, &error));
                None
            }
        };
        for block in blocks.into_iter().flatten() {
            match block {
                Ok(block) => {
                    if let Err(error) = summary.add(&self.expression, self.max_groups, &block) {
                        return Part {
                            summary: Err(error),
                            problems,
                        };
                    }
                }
                Err(error) => problems.push(problem(input, &error)),
            }
        }
        Part {
            summary: Ok(summary),
            problems,
        }
    }

    /// Returns the merged summary and whether any input failed.
    pub fn run(self, inputs: Vec<Input>, lanes: usize, unordered: bool) -> (Summary, bool) {
        let max_groups = self.max_groups;
        let parts: Pipelane<Part> = if let [Input::Stdin] = inputs[..] {
            // Lanes share the blocks of the one stream.
            match blocks(&Input::Stdin) {
                Ok(blocks) => {
                    let work = move |block| self.block(&Input::Stdin, block);
                    if unordered {
                        stream(blocks).pipe_n(lanes, work)
                    } else {
                        stream(blocks).pipe_ordered_n(lanes, work)
                    }
                }
                Err(error) => {
                    report(&problem(&Input::Stdin, &error));
                    return (Summary::default(), true);
                }
            }
        } else {
            let lanes = lanes.min(inputs.len());
            let work = move |input: Input| self.file(&input);
            if unordered {
                stream(inputs).pipe_n(lanes, work)
            } else {
                stream(inputs).pipe_ordered_n(lanes, work)
            }
        };
        let mut total = Summary::default();
        let mut failed = false;
        parts.for_each(|part| {
            for message in &part.problems {
                report(message);
                failed = true;
            }
            let merged = part
                .summary
                .and_then(|summary| total.merge(summary, max_groups));
            if merged.is_err() {
                report(&format!(
                    "more than {max_groups} groups; raise the limit with --max-groups"
                ));
                // There is no table to print, and stdin may be blocked in a
                // read that pipelane cannot cancel.
                std::process::exit(i32::from(EXIT_ERROR));
            }
        });
        (total, failed)
    }
}
