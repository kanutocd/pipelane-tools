//! Fixtures shared by the `pl-grep` tests.

use flate2::{write::GzEncoder, Compression};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output};

pub fn gz(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

/// Writes plain or, for a `.gz` name, compressed text.
pub fn write(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    if name.ends_with(".gz") {
        std::fs::write(dir.join(name), gz(data)?)
    } else {
        std::fs::write(dir.join(name), data)
    }
}

/// Lines large enough to span many chunks; every third line says `hit`.
pub fn log(tag: &str, lines: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..lines {
        let word = if i % 3 == 0 { "hit" } else { "miss" };
        out.extend_from_slice(format!("{tag} {i:07} {word} {}\n", "x".repeat(40)).as_bytes());
    }
    out
}

pub fn pl_grep(dir: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .current_dir(dir)
        .args(args)
        .output()
}

pub fn sorted_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = data.split_inclusive(|&b| b == b'\n').collect();
    lines.sort_unstable();
    lines
}
