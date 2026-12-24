//! Output of one file, held in memory up to a shared budget, then on disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

/// Limits and counters shared by every buffer of one run.
pub struct Budget {
    limit: u64,
    dir: PathBuf,
    held: AtomicU64,
    on_disk: AtomicU64,
    disk_peak: AtomicU64,
    files: AtomicUsize,
}

impl Budget {
    /// `limit` bytes of memory for all buffers together; spill files go in `dir`.
    pub fn new(limit: u64, dir: &Path) -> Self {
        Self {
            limit,
            dir: dir.to_owned(),
            held: AtomicU64::new(0),
            on_disk: AtomicU64::new(0),
            disk_peak: AtomicU64::new(0),
            files: AtomicUsize::new(0),
        }
    }

    /// Most bytes that were in spill files at one time.
    pub fn disk_peak(&self) -> u64 {
        self.disk_peak.load(Relaxed)
    }

    // A plain loop: `fetch_update` is deprecated on new toolchains, and its
    // replacement, `try_update`, does not exist in Rust 1.85.
    fn reserve(&self, bytes: u64) -> bool {
        let mut held = self.held.load(Relaxed);
        while held + bytes <= self.limit {
            match self
                .held
                .compare_exchange_weak(held, held + bytes, Relaxed, Relaxed)
            {
                Ok(_) => return true,
                Err(now) => held = now,
            }
        }
        false
    }

    /// Creates a file and unlinks it at once, so nothing is left behind. Unix only.
    fn temp_file(&self) -> io::Result<File> {
        let number = self.files.fetch_add(1, Relaxed);
        let name = format!("pl-spill-{}-{number}", std::process::id());
        let path = self.dir.join(name);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        std::fs::remove_file(&path)?;
        Ok(file)
    }
}

/// An append-only buffer. Once it spills, all later chunks go to disk.
pub struct Buffer {
    budget: Arc<Budget>,
    chunks: Vec<Vec<u8>>,
    reserved: u64,
    file: Option<File>,
    spilled: u64,
}

impl Buffer {
    pub fn new(budget: Arc<Budget>) -> Self {
        Self {
            budget,
            chunks: Vec::new(),
            reserved: 0,
            file: None,
            spilled: 0,
        }
    }

    pub fn push(&mut self, mut chunk: Vec<u8>) -> io::Result<()> {
        chunk.shrink_to_fit();
        let bytes = chunk.len() as u64;
        if self.file.is_none() {
            if self.budget.reserve(bytes) {
                self.reserved += bytes;
                self.chunks.push(chunk);
                return Ok(());
            }
            self.file = Some(self.budget.temp_file()?);
        }
        if let Some(file) = &mut self.file {
            file.write_all(&chunk)?;
            self.spilled += bytes;
            let now = self.budget.on_disk.fetch_add(bytes, Relaxed) + bytes;
            self.budget.disk_peak.fetch_max(now, Relaxed);
        }
        Ok(())
    }

    /// Writes everything in the order it was pushed and empties the buffer.
    pub fn drain_to(&mut self, out: &mut (impl Write + ?Sized)) -> io::Result<()> {
        for chunk in std::mem::take(&mut self.chunks) {
            out.write_all(&chunk)?;
        }
        if let Some(mut file) = self.file.take() {
            file.rewind()?;
            io::copy(&mut file, out)?;
        }
        self.release();
        Ok(())
    }
}

impl Buffer {
    fn release(&mut self) {
        let held = std::mem::take(&mut self.reserved);
        self.budget.held.fetch_sub(held, Relaxed);
        let on_disk = std::mem::take(&mut self.spilled);
        self.budget.on_disk.fetch_sub(on_disk, Relaxed);
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(limit: u64) -> io::Result<(Vec<u8>, u64)> {
        let budget = Arc::new(Budget::new(limit, &std::env::temp_dir()));
        let mut buffer = Buffer::new(Arc::clone(&budget));
        for chunk in [&b"one\n"[..], b"two\n", b"three\n"] {
            buffer.push(chunk.to_vec())?;
        }
        let mut out = Vec::new();
        buffer.drain_to(&mut out)?;
        buffer.drain_to(&mut out)?; // nothing is written twice
        assert_eq!(budget.held.load(Relaxed), 0);
        assert_eq!(budget.on_disk.load(Relaxed), 0);
        Ok((out, budget.disk_peak()))
    }

    #[test]
    fn keeps_order_in_memory_across_the_limit_and_on_disk() -> io::Result<()> {
        for (limit, on_disk) in [(100, 0), (5, 10), (0, 14)] {
            assert_eq!(round_trip(limit)?, (b"one\ntwo\nthree\n".to_vec(), on_disk));
        }
        Ok(())
    }
}
