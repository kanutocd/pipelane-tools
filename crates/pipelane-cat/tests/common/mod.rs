//! Fixtures shared by the `pl-cat` tests.

use flate2::{write::GzEncoder, Compression};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output};

/// Writes plain or, for a `.gz` name, compressed text.
pub fn write(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    if !name.ends_with(".gz") {
        return std::fs::write(dir.join(name), data);
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    std::fs::write(dir.join(name), encoder.finish()?)
}

/// Lines large enough to span many blocks.
pub fn log(tag: &str, lines: usize) -> Vec<u8> {
    (0..lines)
        .flat_map(|i| format!("{tag} {i:07} {}\n", "x".repeat(40)).into_bytes())
        .collect()
}

pub fn pl_cat(dir: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_pl-cat"))
        .current_dir(dir)
        .args(args)
        .output()
}

/// Names and contents: big first, so later files finish early, then the small
/// cases. `short` and `open` have no final newline.
pub fn files(dir: &Path) -> io::Result<Vec<(&'static str, Vec<u8>)>> {
    let files = vec![
        ("big.gz", log("big", 40_000)),
        ("plain", log("plain", 3_000)),
        ("empty", Vec::new()),
        ("empty.gz", Vec::new()),
        ("short", b"ab".to_vec()),
        ("open.gz", b"first\nno newline".to_vec()),
        ("last", b"\nblank before\n\n".to_vec()),
    ];
    for (name, data) in &files {
        write(dir, name, data)?;
    }
    Ok(files)
}
