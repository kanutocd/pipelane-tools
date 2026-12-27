//! Inputs, gzip detection and line-aligned blocks.

use crate::gzip::Members;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

/// Bytes looked at to tell whether a file is binary.
const SNIFF: usize = 32 * 1024;
/// Bytes asked of each read, and the usual size of a block.
const CHUNK: usize = 64 * 1024;
/// A longer line is skipped and reported, unless the caller has it split.
const MAX_LINE: usize = 64 * 1024 * 1024;

thread_local! {
    /// What every read of a lane goes through. Zero-filling a new buffer for
    /// each file costs more than reading a small one.
    static SCRATCH: RefCell<Vec<u8>> = RefCell::new({
        keep_freed_memory();
        vec![0; CHUNK]
    });
}

/// Blocks and their output are allocated and freed all the time. glibc by
/// default returns that memory to the system, then faults it in again. Freeing
/// one large allocation raises the point at which it does so. With other
/// allocators this does nothing of note.
fn keep_freed_memory() {
    drop(std::hint::black_box(Vec::<u8>::with_capacity(1 << 20)));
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
        match self {
            Self::Stdin => text(io::stdin()),
            Self::File(path) | Self::Walked(path) => text(File::open(path)?),
        }
    }
}

/// The first bytes of an input, read once for both checks on them.
struct Start {
    bytes: Vec<u8>,
    /// A read has found the end, so there is nothing more to ask for.
    ended: bool,
}

impl Start {
    /// Reads until there are `wanted` bytes, the end, or `enough` says so. Each
    /// read asks for everything up to `wanted`, and a small file arrives whole.
    fn read(
        &mut self,
        reader: &mut impl Read,
        wanted: usize,
        enough: impl Fn(&[u8]) -> bool,
    ) -> io::Result<()> {
        while !self.ended && self.bytes.len() < wanted && !enough(&self.bytes) {
            let limit = wanted - self.bytes.len();
            match read_some(reader, &mut self.bytes, limit) {
                Ok(read) => self.ended = read == 0,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// What was read, followed by what is left in `rest`.
    fn then(self, rest: impl Read + Send + 'static) -> Box<dyn Read + Send> {
        let start = io::Cursor::new(self.bytes);
        if self.ended {
            Box::new(start)
        } else {
            Box::new(start.chain(rest))
        }
    }
}

/// Reads enough to tell gzip from plain input.
fn begin(raw: &mut impl Read) -> io::Result<(Start, bool)> {
    const MAGIC: [u8; 2] = [0x1f, 0x8b];
    let mut start = Start {
        bytes: Vec::new(),
        ended: false,
    };
    // Stop as soon as gzip is ruled out, so live input is not held.
    start.read(raw, SNIFF, |head| {
        head.len() >= MAGIC.len() || !MAGIC.starts_with(head)
    })?;
    let gzip = start.bytes.starts_with(&MAGIC);
    Ok((start, gzip))
}

fn decode(mut raw: impl Read + Send + 'static) -> io::Result<Box<dyn Read + Send>> {
    let (start, gzip) = begin(&mut raw)?;
    let all = start.then(raw);
    Ok(if gzip { members(all) } else { all })
}

/// Like `decode`, but `None` if a NUL byte is among the first bytes of the text.
fn text(mut raw: impl Read + Send + 'static) -> io::Result<Option<Box<dyn Read + Send>>> {
    let (mut start, gzip) = begin(&mut raw)?;
    if gzip {
        let mut unpacked = members(start.then(raw));
        let mut head = Start {
            bytes: Vec::new(),
            ended: false,
        };
        // An error is met again, and reported, by whoever reads on.
        let failed = head.read(&mut unpacked, SNIFF, |_| false).err();
        let binary = failed.is_none() && head.bytes.contains(&0);
        let rest: Box<dyn Read + Send> = match failed {
            Some(error) => Box::new(Failed(Some(error))),
            None => unpacked,
        };
        return Ok((!binary).then(|| head.then(rest)));
    }
    start.read(&mut raw, SNIFF, |_| false)?;
    Ok((!start.bytes.contains(&0)).then(|| start.then(raw)))
}

fn members(raw: Box<dyn Read + Send>) -> Box<dyn Read + Send> {
    Box::new(Members::new(io::BufReader::new(raw)))
}

/// Gives back an error met while looking ahead, once, and then ends.
struct Failed(Option<io::Error>);

impl Read for Failed {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        self.0.take().map_or(Ok(0), Err)
    }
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

    /// Counts the calls of `read`.
    struct Counted(io::Cursor<Vec<u8>>, Arc<std::sync::atomic::AtomicUsize>);

    impl Read for Counted {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.1.fetch_add(1, Relaxed);
            self.0.read(out)
        }
    }

    #[test]
    fn a_small_file_takes_one_read_and_one_to_find_its_end() -> io::Result<()> {
        let data = b"one short line\n".repeat(100);
        for check_binary in [false, true] {
            let calls = Arc::default();
            let counted = Counted(io::Cursor::new(data.clone()), Arc::clone(&calls));
            let reader = if check_binary {
                text(counted)?
            } else {
                Some(decode(counted)?)
            };
            let mut got = Vec::new();
            if let Some(reader) = reader {
                for block in Blocks::new(reader, false, Arc::default()) {
                    got.extend(block?);
                }
            }
            assert_eq!(got, data);
            assert_eq!(calls.load(Relaxed), 2, "{check_binary}");
        }
        Ok(())
    }

    /// One byte of a plain input is enough to hand it on.
    #[test]
    fn live_input_is_not_held_to_fill_a_start() -> io::Result<()> {
        let calls = Arc::default();
        let counted = Counted(io::Cursor::new(b"x".to_vec()), Arc::clone(&calls));
        decode(counted)?;
        assert_eq!(calls.load(Relaxed), 1);
        Ok(())
    }
}
