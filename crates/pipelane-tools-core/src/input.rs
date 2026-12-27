//! Inputs, gzip detection and line-aligned blocks.

use crate::gzip::Members;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

/// Bytes looked at to tell whether a file is binary.
const SNIFF: u64 = 32 * 1024;
/// Bytes asked of each read, and the usual size of a block.
const CHUNK: usize = 64 * 1024;
/// A longer line is skipped and reported, unless the caller has it split.
const MAX_LINE: usize = 64 * 1024 * 1024;

thread_local! {
    /// What every read of a lane goes through. Zero-filling a new buffer for
    /// each file costs more than reading a small one.
    static SCRATCH: RefCell<Vec<u8>> = RefCell::new(vec![0; CHUNK]);
}

/// Makes one call of `read`, for at most `limit` bytes, and appends what it got.
fn read_some(reader: &mut impl Read, into: &mut Vec<u8>, limit: usize) -> io::Result<usize> {
    SCRATCH.with_borrow_mut(|scratch| {
        let limit = limit.min(scratch.len());
        let read = reader.read(&mut scratch[..limit])?;
        into.extend_from_slice(&scratch[..read]);
        Ok(read)
    })
}

/// Where lines are read from.
#[derive(Debug)]
pub enum Input {
    /// Standard input.
    Stdin,
    /// A file, by path.
    File(PathBuf),
    /// A file found by walking a directory, rather than named.
    Walked(PathBuf),
}

impl AsRef<Input> for Input {
    fn as_ref(&self) -> &Input {
        self
    }
}

impl Input {
    /// The name printed before matches and in errors.
    pub fn label(&self) -> Vec<u8> {
        match self {
            Self::Stdin => b"(standard input)".to_vec(),
            Self::File(path) | Self::Walked(path) => path.as_os_str().as_encoded_bytes().to_vec(),
        }
    }

    /// Opens the input, decompressing it if it starts like gzip.
    pub fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        match self {
            Self::Stdin => decode(io::stdin()),
            Self::File(path) | Self::Walked(path) => decode(File::open(path)?),
        }
    }

    /// Opens the input unless it looks binary: a NUL byte near the start, after
    /// decompression.
    pub fn open_text(&self) -> io::Result<Option<Box<dyn Read + Send>>> {
        let mut reader = self.open()?;
        let mut head = Vec::new();
        let sniffed = Read::by_ref(&mut reader).take(SNIFF).read_to_end(&mut head);
        if sniffed.is_err() {
            // Read it from the start, so the error is met where it is reported.
            return self.open().map(Some);
        }
        Ok((!head.contains(&0))
            .then(|| Box::new(io::Cursor::new(head).chain(reader)) as Box<dyn Read + Send>))
    }
}

fn decode(mut raw: impl Read + Send + 'static) -> io::Result<Box<dyn Read + Send>> {
    const MAGIC: [u8; 2] = [0x1f, 0x8b];
    let mut head = Vec::new();
    // Stop at the first byte that rules gzip out, so live input is not held.
    while head.len() < MAGIC.len() && MAGIC.starts_with(&head) {
        let mut byte = [0];
        match raw.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => head.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let gzip = head == MAGIC;
    let all = io::Cursor::new(head).chain(raw);
    Ok(if gzip {
        Box::new(Members::new(io::BufReader::new(all)))
    } else {
        Box::new(all)
    })
}

/// Replaces each file argument that holds `*` or `?` with the files it
/// matches, sorted by name. Unix shells do this before a program starts;
/// Windows shells leave it to the program. A pattern that matches nothing is
/// kept, so that it is reported as a missing file.
pub fn expand_wildcards(inputs: &mut Vec<Input>) {
    let options = glob::MatchOptions {
        case_sensitive: false,
        ..glob::MatchOptions::default()
    };
    *inputs = std::mem::take(inputs)
        .into_iter()
        .flat_map(|input| {
            let matches = match &input {
                Input::File(path) => path
                    .to_str()
                    .filter(|p| p.contains(['*', '?']))
                    .and_then(|p| glob::glob_with(&literal_brackets(p), options).ok())
                    .map(|paths| paths.filter_map(Result::ok).collect::<Vec<_>>())
                    .unwrap_or_default(),
                Input::Stdin | Input::Walked(_) => Vec::new(),
            };
            if matches.is_empty() {
                vec![input]
            } else {
                matches.into_iter().map(Input::File).collect()
            }
        })
        .collect();
}

/// `[` and `]` are common in Windows file names, so they only mean themselves.
fn literal_brackets(pattern: &str) -> String {
    let mut escaped = String::with_capacity(pattern.len());
    for c in pattern.chars() {
        match c {
            '[' => escaped.push_str("[[]"),
            ']' => escaped.push_str("[]]"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Splits an input into blocks that end on a line boundary. Only the last block
/// of an input, and the pieces of a split line, may lack the newline.
pub struct Blocks {
    reader: Option<Box<dyn Read + Send>>,
    pending: Vec<u8>,
    /// Hand out lines as they arrive instead of filling a block.
    live: bool,
    /// Set when the run is over; checked before every read.
    stop: Arc<AtomicBool>,
    max_line: usize,
    split: bool,
    skipping: bool,
    error: Option<io::Error>,
}

impl Blocks {
    /// Reads blocks from `reader` until it ends or `stop` is set. With `live`,
    /// lines are handed out as they arrive.
    pub fn new(reader: Box<dyn Read + Send>, live: bool, stop: Arc<AtomicBool>) -> Self {
        Self {
            reader: Some(reader),
            pending: Vec::new(),
            live,
            stop,
            max_line: MAX_LINE,
            split: false,
            skipping: false,
            error: None,
        }
    }

    /// Hands out a very long line in pieces instead of skipping it, for a
    /// caller that only copies bytes.
    pub fn split_long_lines(mut self) -> Self {
        self.split = true;
        self
    }
}

impl Iterator for Blocks {
    type Item = io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        // Length of the complete lines at the start of `pending`.
        let mut lines = 0;
        loop {
            if self.stop.load(Relaxed) {
                return None;
            }
            let Some(reader) = &mut self.reader else {
                return self.error.take().map(Err);
            };
            let old = self.pending.len();
            match read_some(reader, &mut self.pending, CHUNK) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) => self.reader = None,
                Ok(_) => {}
                Err(error) => {
                    // What was read before the error is still searched.
                    self.error = Some(error);
                    self.reader = None;
                }
            }
            let ended = self.reader.is_none();
            if self.skipping {
                match self.pending.iter().position(|&b| b == b'\n') {
                    Some(newline) => {
                        self.pending.drain(..=newline);
                        self.skipping = false;
                    }
                    None => {
                        self.pending.clear();
                        continue;
                    }
                }
            }
            let new = old.min(self.pending.len());
            if let Some(newline) = self.pending[new..].iter().rposition(|&b| b == b'\n') {
                lines = new + newline + 1;
            }
            if ended {
                lines = self.pending.len();
            }
            if lines > 0 && (ended || self.live || self.pending.len() >= CHUNK) {
                let rest = self.pending.split_off(lines);
                return Some(Ok(std::mem::replace(&mut self.pending, rest)));
            }
            if lines == 0 && self.pending.len() > self.max_line {
                if self.split {
                    return Some(Ok(std::mem::take(&mut self.pending)));
                }
                self.pending = Vec::new();
                self.skipping = true;
                let message = format!("skipped a line longer than {} bytes", self.max_line);
                return Some(Err(io::Error::new(io::ErrorKind::InvalidData, message)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(reader: impl Read + Send + 'static, stop: &Arc<AtomicBool>) -> Blocks {
        Blocks::new(Box::new(reader), false, Arc::clone(stop))
    }

    #[test]
    fn blocks_end_on_lines_and_lose_nothing() -> io::Result<()> {
        let text = b"a line of some length\n".repeat(20_000);
        let mut text_without_end = text.clone();
        text_without_end.extend_from_slice(b"last");
        let stop = Arc::default();
        let parts: Vec<_> =
            blocks(io::Cursor::new(text_without_end.clone()), &stop).collect::<io::Result<_>>()?;
        assert!(parts.len() > 3);
        assert!(parts[..parts.len() - 1].iter().all(|p| p.ends_with(b"\n")));
        assert_eq!(parts.concat(), text_without_end);
        Ok(())
    }

    /// Sets the stop flag during the second read of an input that never ends.
    struct Endless(usize, Arc<AtomicBool>);

    impl Read for Endless {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.0 += 1;
            assert!(self.0 <= 2, "read after the stop flag was set");
            self.1.store(self.0 == 2, Relaxed);
            out.fill(b'x');
            Ok(out.len())
        }
    }

    #[test]
    fn the_stop_flag_is_checked_between_reads_of_one_input() {
        let stop = Arc::new(AtomicBool::new(false));
        let reader = Endless(0, Arc::clone(&stop));
        assert!(blocks(reader, &stop).next().is_none());
    }

    #[test]
    fn a_line_over_the_cap_is_skipped_and_reported() {
        let mut text = b"before\n".to_vec();
        text.extend(vec![b'x'; 5 * CHUNK]);
        text.extend_from_slice(b"\nafter\n");
        let mut split = blocks(io::Cursor::new(text), &Arc::default());
        split.max_line = CHUNK;
        let (ok, errors): (Vec<_>, Vec<_>) = split.partition(Result::is_ok);
        let kept: Vec<u8> = ok.into_iter().flatten().flatten().collect();
        assert_eq!(errors.len(), 1);
        assert_eq!(kept, b"before\nafter\n");
    }

    #[test]
    fn a_split_line_loses_nothing() -> io::Result<()> {
        let mut text = vec![b'x'; 5 * CHUNK];
        text.extend_from_slice(b"\nafter\n");
        let mut split = blocks(io::Cursor::new(text.clone()), &Arc::default()).split_long_lines();
        split.max_line = CHUNK;
        let parts: Vec<_> = split.collect::<io::Result<_>>()?;
        assert!(parts.len() > 2);
        assert_eq!(parts.concat(), text);
        Ok(())
    }

    #[test]
    fn wildcards_expand_to_sorted_files_and_brackets_are_literal() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("run[1]");
        std::fs::create_dir(&root)?;
        for name in ["b.log", "a.LOG", "c.txt"] {
            std::fs::write(root.join(name), "")?;
        }
        let arg = |name: &str| Input::File(root.join(name));
        let mut inputs = vec![arg("*.log"), Input::Stdin, arg("*.none"), arg("c.txt")];
        expand_wildcards(&mut inputs);
        let got: Vec<_> = inputs.iter().map(Input::label).collect();
        let want = [
            arg("a.LOG"),
            arg("b.log"),
            Input::Stdin,
            arg("*.none"),
            arg("c.txt"),
        ];
        assert_eq!(got, want.iter().map(Input::label).collect::<Vec<_>>());
        Ok(())
    }
}
