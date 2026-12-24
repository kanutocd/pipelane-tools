//! Phase 0 spike: four ways to search many `.gz` files. See `run.py`.

mod spill;

use flate2::read::MultiGzDecoder;
use pipelane::{stream, Pipelane};
use regex::bytes::Regex;
use spill::{Budget, Buffer};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::Arc;

const CHUNK: usize = 64 * 1024;
/// A line longer than this is split.
const MAX_LINE: usize = 1024 * 1024;

/// Counts matched bytes that files after the first produced before the first
/// file finished. It shows overlap between files even on a single core.
#[derive(Default)]
struct Overlap {
    later: AtomicU64,
    later_when_first_done: AtomicU64,
}

/// The matching lines of one file, as line-aligned chunks of about `CHUNK`.
struct Matches {
    index: usize,
    path: PathBuf,
    reader: Option<MultiGzDecoder<File>>,
    pattern: Arc<Regex>,
    overlap: Arc<Overlap>,
    pending: Vec<u8>,
    opened: bool,
}

impl Matches {
    fn fill(&mut self, out: &mut Vec<u8>) -> io::Result<()> {
        if !self.opened {
            self.opened = true;
            self.reader = Some(MultiGzDecoder::new(File::open(&self.path)?));
        }
        while out.len() < CHUNK {
            let Some(reader) = &mut self.reader else {
                break;
            };
            let read = reader.take(CHUNK as u64).read_to_end(&mut self.pending)?;
            let end = if read == 0 {
                self.reader = None;
                self.pending.len()
            } else {
                match self.pending.iter().rposition(|&b| b == b'\n') {
                    Some(newline) => newline + 1,
                    None if self.pending.len() >= MAX_LINE => self.pending.len(),
                    None => continue,
                }
            };
            for line in self.pending[..end].split_inclusive(|&b| b == b'\n') {
                let text = line.strip_suffix(b"\n").unwrap_or(line);
                if self.pattern.is_match(text) {
                    out.extend_from_slice(text);
                    out.push(b'\n');
                }
            }
            self.pending.drain(..end);
        }
        Ok(())
    }
}

impl Iterator for Matches {
    type Item = io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut out = Vec::new();
        if let Err(error) = self.fill(&mut out) {
            self.reader = None;
            self.pending.clear();
            let message = format!("{}: {error}", self.path.display());
            return Some(Err(io::Error::new(error.kind(), message)));
        }
        if self.index > 0 {
            self.overlap.later.fetch_add(out.len() as u64, Relaxed);
        } else if self.reader.is_none() {
            let later = self.overlap.later.load(Relaxed);
            self.overlap.later_when_first_done.fetch_max(later, Relaxed);
        }
        (!out.is_empty()).then_some(Ok(out))
    }
}

/// Peak resident memory in KiB. `None` off Linux; `run.py` then uses `wait4`.
fn peak_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    line.split_whitespace().next()?.parse().ok()
}

struct Args {
    strategy: String,
    lanes: usize,
    mem_limit: u64,
    tmp_dir: PathBuf,
    pattern: Regex,
    files: Vec<PathBuf>,
}

fn parse_args() -> Option<Args> {
    let mut args = std::env::args().skip(1);
    Some(Args {
        strategy: args.next()?,
        lanes: args.next()?.parse().ok()?,
        mem_limit: args.next()?.parse().ok()?,
        tmp_dir: args.next()?.into(),
        pattern: Regex::new(&args.next()?).ok()?,
        files: args.map(PathBuf::from).collect(),
    })
}

/// Buffers each file, except that the file whose turn it is goes straight to
/// stdout. Only the consumer moves the turn, after it has written everything
/// before it, so there is never more than one writer.
fn direct(
    source: Pipelane<(usize, PathBuf)>,
    lanes: usize,
    open: impl Fn((usize, PathBuf)) -> Matches + Send + Sync + 'static,
    budget: Arc<Budget>,
) -> io::Result<()> {
    let turn = Arc::new(AtomicUsize::new(0));
    let lane_turn = Arc::clone(&turn);
    source
        .pipe_ordered_n(lanes, move |file: (usize, PathBuf)| {
            let index = file.0;
            let mut buffer = Buffer::new(Arc::clone(&budget));
            for chunk in open(file) {
                let chunk = chunk?;
                if lane_turn.load(Acquire) == index {
                    let mut out = io::stdout().lock();
                    buffer.drain_to(&mut out)?;
                    out.write_all(&chunk)?;
                } else {
                    buffer.push(chunk)?;
                }
            }
            Ok((index, buffer))
        })
        .map_ok_each(|done: io::Result<(usize, Buffer)>| {
            let (index, mut buffer) = done?;
            buffer.drain_to(&mut io::stdout())?;
            turn.store(index + 1, Release);
            Ok(())
        })
}

fn run(args: Args) -> io::Result<()> {
    // Locked for each write, not for the run: `direct` writes from its lanes.
    let out = &mut io::stdout();
    let pattern = Arc::new(args.pattern);
    let overlap = Arc::new(Overlap::default());
    let budget = Arc::new(Budget::new(args.mem_limit, &args.tmp_dir));
    let files: Vec<(usize, PathBuf)> = args.files.into_iter().enumerate().collect();
    let open = {
        let overlap = Arc::clone(&overlap);
        move |(index, path): (usize, PathBuf)| Matches {
            index,
            path,
            reader: None,
            pattern: Arc::clone(&pattern),
            overlap: Arc::clone(&overlap),
            pending: Vec::new(),
            opened: false,
        }
    };
    let source = stream(files);
    let write = |out: &mut dyn Write, chunk: io::Result<Vec<u8>>| out.write_all(&chunk?);

    match args.strategy.as_str() {
        "stream" => source
            .flat_pipe_ordered_n(args.lanes, open)
            .map_ok_each(|chunk| write(out, chunk))?,
        "unordered" => source
            .flat_pipe_n(args.lanes, open)
            .map_ok_each(|chunk| write(out, chunk))?,
        "buffer" => {
            let spill = Arc::clone(&budget);
            source
                .pipe_ordered_n(args.lanes, move |file| {
                    let mut buffer = Buffer::new(Arc::clone(&spill));
                    for chunk in open(file) {
                        buffer.push(chunk?)?;
                    }
                    Ok(buffer)
                })
                .map_ok_each(|buffer: io::Result<Buffer>| buffer?.drain_to(out))?;
        }
        "direct" => direct(source, args.lanes, open, Arc::clone(&budget))?,
        other => return Err(io::Error::other(format!("unknown strategy {other}"))),
    }
    out.flush()?;

    let rss = peak_rss_kb().map_or_else(|| "-".to_owned(), |kb| kb.to_string());
    eprintln!(
        "stats rss_kb={rss} spill_peak={} overlap={}",
        budget.disk_peak(),
        overlap.later_when_first_done.load(Relaxed)
    );
    Ok(())
}

/// Stops the pipeline at the first error the callback returns.
trait MapOkEach<T> {
    fn map_ok_each(self, f: impl FnMut(T) -> io::Result<()>) -> io::Result<()>;
}

impl<T: Send + 'static> MapOkEach<T> for Pipelane<T> {
    fn map_ok_each(self, mut f: impl FnMut(T) -> io::Result<()>) -> io::Result<()> {
        let mut result = Ok(());
        self.for_each(|item| {
            // A spike can drain the rest; the real tools must cancel here.
            if result.is_ok() {
                result = f(item);
            }
        });
        result
    }
}

fn main() {
    let Some(args) = parse_args() else {
        eprintln!(
            "usage: phase0-spike stream|buffer|direct|unordered LANES MEM_BYTES TMPDIR REGEX FILE..."
        );
        std::process::exit(2);
    };
    if let Err(error) = run(args) {
        eprintln!("phase0-spike: {error}");
        std::process::exit(2);
    }
}
