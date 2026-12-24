//! Output of one input, held in memory up to a shared budget, then on disk.

use std::fs::File;
use std::io::{self, Seek, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// Limit shared by every buffer of one run.
pub struct Budget {
    limit: u64,
    dir: PathBuf,
    held: AtomicU64,
}

impl Budget {
    /// `limit` bytes of memory for all buffers together; spill files go in `dir`.
    pub fn new(limit: u64, dir: PathBuf) -> Self {
        Self {
            limit,
            dir,
            held: AtomicU64::new(0),
        }
    }

    // A plain loop: `fetch_update` is deprecated on new toolchains, and its
    // replacement, `try_update`, does not exist in Rust 1.85.
    fn reserve(&self, bytes: u64) -> bool {
        let mut held = self.held.load(Relaxed);
        while bytes <= self.limit.saturating_sub(held) {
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

    /// An unnamed file that the system removes when it is closed, even if the
    /// process is killed: unlinked on Unix, delete-on-close on Windows.
    fn file(&self) -> io::Result<File> {
        tempfile::tempfile_in(&self.dir).map_err(|error| {
            let message = format!("cannot create a spill file in {:?}: {error}", self.dir);
            io::Error::new(error.kind(), message)
        })
    }
}

/// An append-only buffer. Once it spills, all later chunks go to disk.
pub struct Buffer {
    budget: Arc<Budget>,
    chunks: Vec<Vec<u8>>,
    reserved: u64,
    file: Option<File>,
}

impl Buffer {
    /// An empty buffer that draws on `budget`.
    pub fn new(budget: Arc<Budget>) -> Self {
        Self {
            budget,
            chunks: Vec::new(),
            reserved: 0,
            file: None,
        }
    }

    /// Appends a chunk, in memory if the budget allows.
    pub fn push(&mut self, mut chunk: Vec<u8>) -> io::Result<()> {
        chunk.shrink_to_fit();
        let bytes = chunk.len() as u64;
        if self.file.is_none() {
            if self.budget.reserve(bytes) {
                self.reserved += bytes;
                self.chunks.push(chunk);
                return Ok(());
            }
            self.file = Some(self.budget.file()?);
        }
        if let Some(file) = &mut self.file {
            file.write_all(&chunk)
                .map_err(|e| io::Error::new(e.kind(), format!("cannot write a spill file: {e}")))?;
        }
        Ok(())
    }

    /// Writes everything in the order it was pushed and empties the buffer.
    pub fn drain_to(&mut self, out: &mut impl Write) -> io::Result<()> {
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

    fn release(&mut self) {
        let held = std::mem::take(&mut self.reserved);
        self.budget.held.fetch_sub(held, Relaxed);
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

    #[test]
    fn keeps_order_in_memory_across_the_limit_and_on_disk() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        for limit in [100, 5, 0] {
            let budget = Arc::new(Budget::new(limit, dir.path().to_owned()));
            let mut buffer = Buffer::new(Arc::clone(&budget));
            for chunk in [&b"one\n"[..], b"two\n", b"three\n"] {
                buffer.push(chunk.to_vec())?;
            }
            assert_eq!(buffer.file.is_some(), limit < 14, "limit {limit}");
            let mut out = Vec::new();
            buffer.drain_to(&mut out)?;
            buffer.drain_to(&mut out)?; // nothing is written twice
            assert_eq!(out, b"one\ntwo\nthree\n");
            assert_eq!(budget.held.load(Relaxed), 0);
        }
        Ok(())
    }
}
