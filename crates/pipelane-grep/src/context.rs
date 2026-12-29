//! `-A`, `-B` and `-C`: the lines around the selected ones, as GNU `grep`
//! prints them. One `Context` follows one input from block to block.

use crate::matcher::{newlines, Matcher};
use std::collections::VecDeque;

/// Separates groups of lines that are not adjacent. Every group starts with
/// it, so whoever writes standard output drops the first one.
pub const SEPARATOR: &[u8] = b"--\n";

/// What was asked for around each selected line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Around {
    pub before: u64,
    pub after: u64,
    /// Not with `--no-group-separator`.
    pub separator: bool,
}

pub struct Context {
    around: Around,
    numbered: bool,
    /// The input's name, or nothing if names are not printed.
    name: Vec<u8>,
    /// Number of the next line.
    line: u64,
    /// Number of the last line that is part of a group, or 0.
    last: u64,
    /// Lines still to print after the last selected one.
    owed: u64,
    /// Lines of earlier blocks that `-B` may still ask for.
    held: VecDeque<Vec<u8>>,
}

impl Context {
    pub fn new(around: Around, numbered: bool, name: Vec<u8>) -> Self {
        Self {
            around,
            numbered,
            name,
            line: 1,
            last: 0,
            owed: 0,
            held: VecDeque::new(),
        }
    }

    /// Whether lines after the last selected one are still to be read.
    pub fn owes(&self) -> bool {
        self.owed > 0
    }

    /// Passes over a line that was too long to read. It keeps its number.
    pub fn skip(&mut self) {
        self.line += 1;
        self.owed = 0;
        self.held.clear();
    }

    /// Selects up to `limit` lines of the next block. Returns what to print and
    /// how many lines were selected.
    pub fn scan(&mut self, matcher: &Matcher, block: &[u8], limit: u64) -> (Vec<u8>, u64) {
        let mut out = Vec::new();
        let mut found = 0;
        // The start of the first line not yet dealt with.
        let mut at = 0;
        while at < block.len() {
            let selected = (found < limit)
                .then(|| next_selected(matcher, block, at))
                .flatten();
            let stop = selected.map_or(block.len(), |(start, _)| start);
            while self.owed > 0 && at < stop {
                let end = line_end(block, at);
                self.print(&mut out, matcher, &block[at..end], self.line, false);
                self.last = self.line;
                self.line += 1;
                self.owed -= 1;
                at = end + 1;
            }
            let Some((start, end)) = selected else {
                break;
            };
            self.line += newlines(&block[at.min(start)..start]);

            // The lines before: from this block, then from earlier ones.
            let mut first = start;
            let mut back = 0;
            while back < self.around.before && first > at {
                first = memchr::memrchr(b'\n', &block[at..first - 1]).map_or(at, |i| at + i + 1);
                back += 1;
            }
            let held = if at == 0 {
                let wanted = usize::try_from(self.around.before - back).unwrap_or(usize::MAX);
                wanted.min(self.held.len())
            } else {
                0
            };
            let mut number = self.line - back - held as u64;
            if self.around.separator && (self.last == 0 || number > self.last + 1) {
                out.extend_from_slice(SEPARATOR);
            }
            for line in self.held.iter().skip(self.held.len() - held) {
                self.print(&mut out, matcher, line, number, false);
                number += 1;
            }
            while first < start {
                let end = line_end(block, first);
                self.print(&mut out, matcher, &block[first..end], number, false);
                number += 1;
                first = end + 1;
            }
            self.print(&mut out, matcher, &block[start..end], self.line, true);
            found += 1;
            self.held.clear();
            self.last = self.line;
            self.line += 1;
            self.owed = self.around.after;
            at = end + 1;
        }
        if at < block.len() {
            self.hold(&block[at..], at == 0);
        } else {
            self.held.clear();
        }
        (out, found)
    }

    /// Counts the lines that end a block, and keeps those `-B` may ask for.
    /// `whole` says that no line of the block has been printed.
    fn hold(&mut self, rest: &[u8], whole: bool) {
        let count = newlines(rest) + u64::from(!rest.ends_with(b"\n"));
        self.line += count;
        if !whole {
            self.held.clear();
        }
        let before = usize::try_from(self.around.before).unwrap_or(usize::MAX);
        let rest = rest.strip_suffix(b"\n").unwrap_or(rest);
        let mut kept: Vec<_> = rest
            .rsplit(|&b| b == b'\n')
            .take(before)
            .map(<[u8]>::to_vec)
            .collect();
        kept.reverse();
        self.held.extend(kept);
        let excess = self.held.len().saturating_sub(before);
        self.held.drain(..excess);
    }

    /// Prints a selected line, or a line of context.
    fn print(
        &self,
        out: &mut Vec<u8>,
        matcher: &Matcher,
        line: &[u8],
        number: u64,
        selected: bool,
    ) {
        let mark = if selected { b':' } else { b'-' };
        let mut push = |text: &[u8]| {
            if !self.name.is_empty() {
                out.extend_from_slice(&self.name);
                out.push(mark);
            }
            if self.numbered {
                out.extend_from_slice(number.to_string().as_bytes());
                out.push(mark);
            }
            out.extend_from_slice(text);
            out.push(b'\n');
        };
        if !matcher.only_matching {
            push(line);
        } else if selected || matcher.invert {
            // As in `grep`, `-o` shows matches in context lines only with `-v`.
            for found in matcher.line.find_iter(line).filter(|m| !m.is_empty()) {
                push(found.as_bytes());
            }
        }
    }
}

/// The bounds of the next line to select, at or after `at`.
fn next_selected(matcher: &Matcher, block: &[u8], mut at: usize) -> Option<(usize, usize)> {
    if !matcher.invert {
        return matcher.next_match(block, at);
    }
    while at < block.len() {
        match matcher.next_match(block, at) {
            Some((start, end)) if start == at => at = end + 1,
            _ => return Some((at, line_end(block, at))),
        }
    }
    None
}

fn line_end(block: &[u8], start: usize) -> usize {
    memchr::memchr(b'\n', &block[start..]).map_or(block.len(), |i| start + i)
}
