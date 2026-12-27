//! Cuts large plain files into ranges that lanes can read at the same time.
//!
//! A line belongs to the segment it starts in, and the last segment reads to
//! the end of the file. Gzip files, stdin and pipes are not split.

use crate::input::Input;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// Bytes in a segment. It does not depend on the number of lanes, so that what
/// is computed per segment comes out the same for any `-j`.
pub const SEGMENT: u64 = 8 << 20;

/// A file of at most this many bytes, as stored, is small enough to be handled
/// in a group with others.
const SMALL: u64 = 64 << 10;

/// An input and the file handle that its segments share.
struct Shared {
    input: Input,
    /// Opened by the first segment that is read and closed with the last, so
    /// that a log rotated meanwhile does not mix two files.
    file: OnceLock<File>,
}

/// A whole input, or one range of a file.
pub struct Segment {
    shared: Arc<Shared>,
    /// The first byte and, except in the last segment, the end.
    range: Option<(u64, Option<u64>)>,
    /// How many segments the input is cut into.
    parts: usize,
    /// A regular file of no more than `SMALL` bytes.
    small: bool,
}

impl AsRef<Input> for Segment {
    fn as_ref(&self) -> &Input {
        self.input()
    }
}

impl Segment {
    /// The input this is all or part of.
    pub fn input(&self) -> &Input {
        &self.shared.input
    }

    /// How many segments the input is cut into. They follow one another.
    pub fn parts(&self) -> usize {
        self.parts
    }

    /// Whether this is a small file, rather than a large or a live input.
    pub fn is_small(&self) -> bool {
        self.small
    }

    /// Whether this is the start of its input.
    pub fn is_first(&self) -> bool {
        self.range.is_none_or(|(start, _)| start == 0)
    }

    /// Whether this is a part of a file.
    pub fn is_split(&self) -> bool {
        self.range.is_some()
    }

    /// Like `open`, but `None` for a binary file found by a walk. The segments
    /// of a split file each look at its start, and so agree.
    pub fn open_text(&self) -> io::Result<Option<Box<dyn Read + Send>>> {
        if let input @ Input::Walked(_) = self.input() {
            let text = input.open_text()?;
            if text.is_none() || !self.is_split() {
                return Ok(text);
            }
        }
        self.open().map(Some)
    }

    /// A reader of the lines of this segment. A whole input is decompressed if
    /// it starts like gzip.
    pub fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        let (Some((start, end)), Input::File(path) | Input::Walked(path)) =
            (self.range, &self.shared.input)
        else {
            return self.shared.input.open();
        };
        if self.shared.file.get().is_none() {
            // Another segment may get there first; its handle is then used.
            let _ = self.shared.file.set(File::open(path)?);
        }
        let mut range = Range {
            shared: Arc::clone(&self.shared),
            position: start,
            end,
            done: false,
        };
        if start > 0 {
            range.skip_to_a_line(start)?;
        }
        Ok(Box::new(range))
    }
}

/// Cuts each plain regular file that is longer than `size` into segments of
/// about that size. Everything else is one segment.
pub fn split(inputs: Vec<Input>, size: u64) -> Vec<Segment> {
    let size = size.max(1);
    let mut segments = Vec::new();
    for input in inputs {
        let found = match &input {
            Input::File(path) | Input::Walked(path) => file_length(path),
            Input::Stdin => None,
        };
        let small = found.is_some_and(|length| length <= SMALL);
        let length = match &input {
            Input::File(path) | Input::Walked(path) => {
                found.filter(|&n| n > size && splittable(path))
            }
            Input::Stdin => None,
        };
        let shared = Arc::new(Shared {
            input,
            file: OnceLock::new(),
        });
        let Some(length) = length else {
            segments.push(Segment {
                shared,
                range: None,
                parts: 1,
                small,
            });
            continue;
        };
        let count = length.div_ceil(size);
        for index in 0..count {
            let end = (index + 1 < count).then(|| (index + 1) * size);
            segments.push(Segment {
                shared: Arc::clone(&shared),
                range: Some((index * size, end)),
                parts: usize::try_from(count).unwrap_or(usize::MAX),
                small: false,
            });
        }
    }
    segments
}

/// The length of a regular file. A file that cannot be read has none, and is
/// left for the lane that opens it to report.
fn file_length(path: &Path) -> Option<u64> {
    // Asked before opening, as opening a FIFO waits for a writer.
    let metadata = std::fs::metadata(path).ok()?;
    metadata.is_file().then_some(metadata.len())
}

/// Whether a file can be cut into ranges: it can be read and is not gzip.
fn splittable(path: &Path) -> bool {
    let mut magic = [0; 2];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok()
        && magic != [0x1f, 0x8b]
}

/// Reads at a position of its own, so that segments can share a handle.
struct Range {
    shared: Arc<Shared>,
    position: u64,
    end: Option<u64>,
    done: bool,
}

impl Range {
    fn read_here(&self, out: &mut [u8]) -> io::Result<usize> {
        let Some(file) = self.shared.file.get() else {
            return Ok(0);
        };
        #[cfg(unix)]
        return std::os::unix::fs::FileExt::read_at(file, out, self.position);
        #[cfg(windows)]
        return std::os::windows::fs::FileExt::seek_read(file, out, self.position);
    }

    /// Moves to the first line that starts at or after `start`. Looks no
    /// further than the end, so that a file without newlines is not read over
    /// again by every segment.
    fn skip_to_a_line(&mut self, start: u64) -> io::Result<()> {
        // A line starts at `start` if a newline comes just before it.
        self.position = start - 1;
        let mut buffer = vec![0; 64 * 1024];
        while !self.done {
            let read = match self.read_here(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                read => read?,
            };
            let newline = buffer[..read].iter().position(|&b| b == b'\n');
            self.position += newline.map_or(read, |at| at + 1) as u64;
            self.done = read == 0 || self.end.is_some_and(|end| self.position >= end);
            if newline.is_some() {
                break;
            }
        }
        Ok(())
    }
}

impl Read for Range {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.done || out.is_empty() {
            return Ok(0);
        }
        let mut read = self.read_here(out)?;
        if let Some(end) = self.end {
            // The newline that ends the last line of this segment is the first
            // one at or after the byte before the end.
            let from = usize::try_from((end - 1).saturating_sub(self.position))
                .map_or(read, |from| from.min(read));
            if let Some(at) = out[from..read].iter().position(|&b| b == b'\n') {
                read = from + at + 1;
                self.done = true;
            }
        }
        self.position += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(segments: &[Segment]) -> io::Result<Vec<Vec<u8>>> {
        segments
            .iter()
            .map(|segment| {
                let mut part = Vec::new();
                segment.open()?.read_to_end(&mut part)?;
                Ok(part)
            })
            .collect()
    }

    #[test]
    fn every_line_is_in_exactly_one_segment_whatever_the_size() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("f");
        for text in [
            &b"one\ntwo\n\n\nthree and a longer line\nx\n"[..],
            b"no newline at the end\nlast",
            b"one line with no newline at all",
            b"\n\n\n\n\n\n",
        ] {
            std::fs::write(&path, text)?;
            for size in 1..=text.len() as u64 {
                let segments = split(vec![Input::File(path.clone())], size);
                let parts = read(&segments)?;
                assert_eq!(parts.concat(), text, "size {size}");
                let mut at = 0;
                for part in parts.iter().filter(|p| !p.is_empty()) {
                    assert!(at == 0 || text[at - 1] == b'\n', "size {size}");
                    at += part.len();
                }
            }
        }
        Ok(())
    }

    #[test]
    fn segments_keep_reading_the_file_that_was_rotated_away() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("f");
        std::fs::write(&path, "old 1\nold 2\nold 3\n")?;
        let segments = split(vec![Input::File(path.clone())], 6);
        let first = read(&segments[..1])?;
        std::fs::rename(&path, dir.path().join("f.1"))?;
        std::fs::write(&path, "new 1\nnew 2\nnew 3\n")?;
        let rest = read(&segments[1..])?;
        assert_eq!([first, rest].concat().concat(), b"old 1\nold 2\nold 3\n");
        Ok(())
    }

    #[test]
    fn gzip_small_and_missing_files_are_not_split() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("gz"), b"\x1f\x8b and more than a segment")?;
        std::fs::write(dir.path().join("small"), b"abc")?;
        let names = ["gz", "small", "missing", "."];
        let inputs = names.map(|n| Input::File(dir.path().join(n)));
        let segments = split(inputs.into_iter().chain([Input::Stdin]).collect(), 8);
        assert_eq!(segments.len(), 5);
        assert!(segments.iter().all(|s| !s.is_split()));
        Ok(())
    }
}
