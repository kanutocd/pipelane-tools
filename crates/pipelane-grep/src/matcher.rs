//! Finding the matching lines of a block.
//!
//! The answer is defined line by line: a line matches if the pattern matches it
//! on its own. Trying every line is slow, so a second regex searches the whole
//! block for the next line worth trying, and only that line is matched again.

use regex::bytes::{Regex, RegexBuilder};
use regex_automata::meta;
use regex_automata::Input;
use regex_syntax::hir::{Class, ClassBytes, ClassBytesRange, ClassUnicode, ClassUnicodeRange};
use regex_syntax::hir::{Hir, HirKind, Look};

/// The size limit that `regex` uses by default.
const SIZE_LIMIT: usize = 10 << 20;

#[derive(Clone)]
pub struct Matcher {
    /// Matches one line, without its newline. This decides.
    pub(crate) line: Regex,
    /// Finds candidate lines in a block. `None` if that could miss one.
    block: Option<meta::Regex>,
    /// Select the lines that do not match.
    pub(crate) invert: bool,
    /// Return the matches of a selected line rather than the line.
    pub(crate) only_matching: bool,
}

impl Matcher {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Self, regex::Error> {
        let line = RegexBuilder::new(pattern)
            .case_insensitive(ignore_case)
            .build()?;
        let block = block_regex(pattern, ignore_case);
        Ok(Self {
            line,
            block,
            invert: false,
            only_matching: false,
        })
    }

    /// Selects the lines that do not match instead, as `-v` does.
    pub fn inverted(mut self, invert: bool) -> Self {
        self.invert = invert;
        self
    }

    /// Returns each non-empty match on its own line, as `-o` does. Lines are
    /// still selected and counted as before.
    pub fn only_matching(mut self, only_matching: bool) -> Self {
        self.only_matching = only_matching;
        self
    }

    /// Selects up to `limit` lines of a block and returns how many it selected.
    /// With `output`, also returns them, each with the prefix, its line number
    /// if the first line's number is given, and a newline.
    pub fn scan(
        &self,
        block: &[u8],
        limit: u64,
        output: Option<(&[u8], Option<u64>)>,
    ) -> (Vec<u8>, u64) {
        let mut lines = Selected {
            block,
            limit,
            output,
            only: self.only_matching.then_some(&self.line),
            out: Vec::new(),
            found: 0,
            number: output.and_then(|(_, first)| first),
            counted: 0,
        };
        // Where to look for the next match, which is the start of a line.
        let mut at = 0;
        while lines.found < limit && at < block.len() {
            let matched = self.next_match(block, at);
            let (start, end) = matched.unwrap_or((block.len(), block.len()));
            if self.invert {
                // Every line up to the match is selected.
                lines.take_all(at, start);
            } else if matched.is_some() {
                lines.take(start, end);
            }
            at = end + 1;
        }
        (lines.out, lines.found)
    }

    /// The bounds of the first matching line at or after `at`, without its
    /// newline.
    // The plain search and the context each call this. Without the attribute it
    // is not inlined into either, which costs the plain search a few percent.
    #[inline(always)]
    pub(crate) fn next_match(&self, block: &[u8], mut at: usize) -> Option<(usize, usize)> {
        while at < block.len() {
            let start = match &self.block {
                Some(candidates) => {
                    let input = Input::new(block).range(at..);
                    let hit = candidates.search_half(&input)?;
                    // No match holds a newline, so it ends on its own line.
                    memchr::memrchr(b'\n', &block[at..hit.offset()]).map_or(at, |i| at + i + 1)
                }
                None => at,
            };
            // An empty match after the last newline is not a line.
            if start == block.len() {
                break;
            }
            let end = line_end(block, start);
            if self.line.is_match(&block[start..end]) {
                return Some((start, end));
            }
            at = end + 1;
        }
        None
    }
}

/// The lines of a block selected so far.
struct Selected<'a> {
    block: &'a [u8],
    limit: u64,
    output: Option<(&'a [u8], Option<u64>)>,
    /// Finds the parts of a line to return instead of the whole of it.
    only: Option<&'a Regex>,
    out: Vec<u8>,
    found: u64,
    /// The number of the line at `counted`, if lines are numbered.
    number: Option<u64>,
    counted: usize,
}

impl Selected<'_> {
    /// Takes the line from `start` to `end`.
    fn take(&mut self, start: usize, end: usize) {
        self.found += 1;
        if self.output.is_none() {
            return;
        }
        if let Some(number) = &mut self.number {
            *number += newlines(&self.block[self.counted..start]);
            self.counted = start;
        }
        let line = &self.block[start..end];
        match self.only {
            None => self.push(line),
            Some(regex) => {
                for found in regex.find_iter(line).filter(|m| !m.is_empty()) {
                    self.push(found.as_bytes());
                }
            }
        }
    }

    /// Writes one line of output for the current line of the block.
    fn push(&mut self, text: &[u8]) {
        if let Some((prefix, _)) = self.output {
            self.out.extend_from_slice(prefix);
        }
        if let Some(number) = self.number {
            self.out.extend_from_slice(format!("{number}:").as_bytes());
        }
        self.out.extend_from_slice(text);
        self.out.push(b'\n');
    }

    /// Takes the whole lines from `start` to `end`, up to the limit.
    fn take_all(&mut self, mut start: usize, end: usize) {
        let plain = self.output.is_none_or(|(prefix, first)| {
            prefix.is_empty() && first.is_none() && self.only.is_none()
        });
        // With nothing to add to a line and no limit, they are copied at once.
        if plain && self.limit == u64::MAX {
            let lines = &self.block[start..end];
            let unended = lines.last().is_some_and(|&b| b != b'\n');
            self.found += newlines(lines) + u64::from(unended);
            if self.output.is_some() {
                self.out.extend_from_slice(lines);
                if unended {
                    self.out.push(b'\n');
                }
            }
            return;
        }
        while start < end && self.found < self.limit {
            let stop = line_end(self.block, start);
            self.take(start, stop);
            start = stop + 1;
        }
    }
}

fn line_end(block: &[u8], start: usize) -> usize {
    memchr::memchr(b'\n', &block[start..]).map_or(block.len(), |i| start + i)
}

pub fn newlines(bytes: &[u8]) -> u64 {
    memchr::memchr_iter(b'\n', bytes).count() as u64
}

/// The pattern as searched for in a block: `^` and `$` also match at newlines,
/// and nothing else does, so that no match runs on into other lines.
fn block_regex(pattern: &str, ignore_case: bool) -> Option<meta::Regex> {
    let hir = regex_syntax::ParserBuilder::new()
        .utf8(false)
        .multi_line(true)
        .case_insensitive(ignore_case)
        .build()
        .parse(pattern)
        .ok()?;
    // `\A`, `\z` and `(?-m)` anchors would only match at the ends of a block,
    // and with `(?R)`, `$` does not match between `\r` and `\n`.
    let looks = hir.properties().look_set();
    let unsafe_looks = [Look::Start, Look::End, Look::StartCRLF, Look::EndCRLF];
    if unsafe_looks.iter().any(|&look| looks.contains(look)) {
        return None;
    }
    meta::Regex::builder()
        .configure(
            meta::Config::new()
                .utf8_empty(false)
                .nfa_size_limit(Some(SIZE_LIMIT)),
        )
        .build_from_hir(&without_newlines(hir))
        .ok()
}

/// The same pattern, matching what it matched before except where that takes a
/// newline. A line has none, so no line's matches change.
fn without_newlines(hir: Hir) -> Hir {
    match hir.into_kind() {
        HirKind::Empty => Hir::empty(),
        HirKind::Literal(literal) if literal.0.contains(&b'\n') => Hir::fail(),
        HirKind::Literal(literal) => Hir::literal(literal.0),
        HirKind::Class(Class::Unicode(mut class)) => {
            class.difference(&ClassUnicode::new([ClassUnicodeRange::new('\n', '\n')]));
            Hir::class(Class::Unicode(class))
        }
        HirKind::Class(Class::Bytes(mut class)) => {
            class.difference(&ClassBytes::new([ClassBytesRange::new(b'\n', b'\n')]));
            Hir::class(Class::Bytes(class))
        }
        HirKind::Look(look) => Hir::look(look),
        HirKind::Repetition(mut repetition) => {
            repetition.sub = Box::new(without_newlines(*repetition.sub));
            Hir::repetition(repetition)
        }
        HirKind::Capture(mut capture) => {
            capture.sub = Box::new(without_newlines(*capture.sub));
            Hir::capture(capture)
        }
        HirKind::Concat(parts) => Hir::concat(parts.into_iter().map(without_newlines).collect()),
        HirKind::Alternation(parts) => {
            Hir::alternation(parts.into_iter().map(without_newlines).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Patterns that are searched for in blocks.
    const BY_BLOCK: &[&str] = &[
        "a",
        "ab",
        "",
        "x*",
        "^",
        "$",
        "^$",
        "^a",
        "b$",
        "^ab$",
        "a|^b",
        r"\ba",
        r"a\b",
        r"\Ba",
        r"a\B",
        r"\B",
        r"\b",
        r"a\s*b",
        r"\s",
        r"\s$",
        r"^\s",
        "[^x]b",
        "a[^=]*=b",
        "(?s)a.*b",
        "(?s)a.b",
        "a.*b",
        r"\W+$",
        "a\nb",
        "a\n|b",
        "[\n]",
        r"(a\s)+b",
        r"\r$",
        "(?-u)\\xff",
        "(?-u)[^a]b",
        ".",
        "é",
        "[[:space:]]b",
        r"\b{start}a",
        r"a\b{end}",
        r"\b{start-half}a",
    ];
    /// Patterns that have to be tried line by line.
    const BY_LINE: &[&str] = &[r"\Aa", r"b\z", "(?-m)^a", "(?-m)b$", "(?R)a$", r"(?R)\r$"];

    fn line_by_line(pattern: &str, ignore_case: bool) -> Result<Matcher, regex::Error> {
        let mut matcher = Matcher::new(pattern, ignore_case)?;
        matcher.block = None;
        Ok(matcher)
    }

    /// Short lines over a few bytes that matter to the patterns.
    fn blocks() -> impl Iterator<Item = Vec<u8>> {
        const PIECES: &[&[u8]] = &[
            b"a",
            b"b",
            b"x",
            b"A",
            b"=",
            b" ",
            b"\t",
            b"\r",
            b"\n",
            b"\n",
            b"\n",
            b"\xff",
            "é".as_bytes(),
            b".",
        ];
        let mut state = 1u64;
        let mut random = move |below: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as usize % below
        };
        (0..3_000).map(move |i| {
            (0..i % 40)
                .flat_map(|_| PIECES[random(PIECES.len())].to_vec())
                .collect()
        })
    }

    #[test]
    fn blocks_give_the_lines_that_line_by_line_matching_gives() -> Result<(), regex::Error> {
        for &pattern in BY_BLOCK.iter().chain(BY_LINE) {
            for ignore_case in [false, true] {
                let fast = Matcher::new(pattern, ignore_case)?;
                let slow = line_by_line(pattern, ignore_case)?;
                assert_eq!(
                    fast.block.is_some(),
                    BY_BLOCK.contains(&pattern),
                    "{pattern:?}"
                );
                for block in blocks() {
                    for limit in [u64::MAX, 2] {
                        let output = Some((&b"p:"[..], Some(7)));
                        assert_eq!(
                            fast.scan(&block, limit, output),
                            slow.scan(&block, limit, output),
                            "{pattern:?} {ignore_case} {limit} {:?}",
                            String::from_utf8_lossy(&block)
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_rejected_match_across_lines_does_not_hide_the_next_line() -> Result<(), regex::Error> {
        let found = Matcher::new(r"a\s*b", false)?.scan(b"a\nb ab\n", u64::MAX, Some((b"", None)));
        assert_eq!(found, (b"b ab\n".to_vec(), 1));
        Ok(())
    }

    #[test]
    fn inverted_selects_the_lines_that_do_not_match() -> Result<(), regex::Error> {
        for &pattern in BY_BLOCK.iter().chain(BY_LINE) {
            let matcher = Matcher::new(pattern, false)?;
            let inverted = matcher.clone().inverted(true);
            for block in blocks() {
                let lines: Vec<&[u8]> = block
                    .split_inclusive(|&b| b == b'\n')
                    .map(|l| l.strip_suffix(b"\n").unwrap_or(l))
                    .collect();
                for (limit, prefix, first) in [
                    (u64::MAX, "", None),
                    (u64::MAX, "p:", Some(7)),
                    (2, "", None),
                    (2, "p:", Some(7)),
                ] {
                    let expected: Vec<Vec<u8>> = (7..)
                        .zip(&lines)
                        .filter(|(_, line)| !matcher.line.is_match(line))
                        .take(usize::try_from(limit).unwrap_or(usize::MAX))
                        .map(|(n, line)| {
                            let number = first.map(|_| format!("{n}:")).unwrap_or_default();
                            [prefix.as_bytes(), number.as_bytes(), line, b"\n"].concat()
                        })
                        .collect();
                    let output = Some((prefix.as_bytes(), first));
                    let count = expected.len() as u64;
                    assert_eq!(
                        inverted.scan(&block, limit, output),
                        (expected.concat(), count),
                        "{pattern:?} {limit} {:?}",
                        String::from_utf8_lossy(&block)
                    );
                    assert_eq!(inverted.scan(&block, limit, None).1, count);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn no_match_runs_past_its_line() {
        for pattern in ["(?s)a.*b", r"a\s+b", "a[^x]*b"] {
            let block = block_regex(pattern, false);
            assert!(
                block.is_some_and(|r| !r.is_match(&b"a\n\nb\n"[..])),
                "{pattern:?}"
            );
        }
    }
}
