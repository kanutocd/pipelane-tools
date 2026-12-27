//! The pipelines: a lane summarizes a segment of the inputs, or a block of
//! stdin, and the summaries are merged here.

use crate::expr::Expression;
use crate::summary::{Summary, TooManyGroups};
use pipelane::{stream, Pipelane};
use pipelane_tools_core::input::{Blocks, Input};
use pipelane_tools_core::segments::{split, Segment, SEGMENT};
use pipelane_tools_core::EXIT_ERROR;
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// What one lane made of one segment or block.
pub struct Part {
    summary: Result<Summary, TooManyGroups>,
    problems: Vec<String>,
    /// Why a split file could not be opened. Each of its segments may say so,
    /// and it is reported once.
    unopened: Option<String>,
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

fn blocks(reader: Box<dyn Read + Send>, live: bool) -> Blocks {
    // Nothing is written before the end, so there is no reason to stop early.
    Blocks::new(reader, live, Arc::new(AtomicBool::new(false)))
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
        Part {
            summary,
            problems,
            unopened: None,
        }
    }

    fn segment(&self, segment: &Segment) -> Part {
        let input = segment.input();
        let mut summary = Summary::default();
        let mut problems = Vec::new();
        let mut unopened = None;
        let reader = match segment.open_text() {
            Ok(reader) => reader.map(|r| blocks(r, matches!(input, Input::Stdin))),
            Err(error) if segment.is_split() => {
                unopened = Some(problem(input, &error));
                None
            }
            Err(error) => {
                problems.push(problem(input, &error));
                None
            }
        };
        for block in reader.into_iter().flatten() {
            match block {
                Ok(block) => {
                    if let Err(error) = summary.add(&self.expression, self.max_groups, &block) {
                        return Part {
                            summary: Err(error),
                            problems,
                            unopened,
                        };
                    }
                }
                Err(error) => problems.push(problem(input, &error)),
            }
        }
        Part {
            summary: Ok(summary),
            problems,
            unopened,
        }
    }

    /// Returns the merged summary and whether any input failed.
    pub fn run(self, inputs: Vec<Input>, lanes: usize, unordered: bool) -> (Summary, bool) {
        let max_groups = self.max_groups;
        let parts: Pipelane<Part> = if let [Input::Stdin] = inputs[..] {
            // Lanes share the blocks of the one stream.
            match Input::Stdin.open() {
                Ok(reader) => {
                    let blocks = blocks(reader, true);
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
            // Large plain files are several segments, for lanes to share.
            let segments = split(inputs, SEGMENT);
            let lanes = lanes.min(segments.len());
            let work = move |segment: Segment| self.segment(&segment);
            if unordered {
                stream(segments).pipe_n(lanes, work)
            } else {
                stream(segments).pipe_ordered_n(lanes, work)
            }
        };
        let mut total = Summary::default();
        let mut failed = false;
        let mut unopened = HashSet::new();
        parts.for_each(|part| {
            let new = part.unopened.filter(|m| unopened.insert(m.clone()));
            for message in part.problems.iter().chain(&new) {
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
