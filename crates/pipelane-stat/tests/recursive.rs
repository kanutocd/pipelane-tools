//! `-r` and `--include`: the same results as naming the walked files.

use std::io;
use std::path::Path;
use std::process::{Command, Output};

/// Writes a tree and returns its text files in path order. Some lack a final
/// newline, some are gzip, one is hidden, one is large enough to be split.
fn tree(root: &Path) -> io::Result<Vec<String>> {
    let text = [
        ("logs/.hidden.log", b"hidden\n".to_vec()),
        ("logs/a.log", b"first\nno newline".to_vec()),
        ("logs/b/app.log", b"live\n".to_vec()),
        ("logs/b/app.log.1", b"one\n".to_vec()),
        ("logs/b/app.log.2.gz", gz(b"two\n")?),
        ("logs/big.log", b"a line of text\n".repeat(1 << 20)),
        ("logs/empty.txt", Vec::new()),
        ("logs/notes.txt", b"notes\n".to_vec()),
    ];
    let mut names = Vec::new();
    for (name, data) in text {
        put(root, name, &data)?;
        names.push(name.to_owned());
    }
    Ok(names)
}

fn gz(data: &[u8]) -> io::Result<Vec<u8>> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

fn put(root: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, data)
}

fn run(dir: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .current_dir(dir)
        .args(args)
        .output()
}

/// Runs with `walked` and with `named`, and expects the same from both.
fn same(dir: &Path, walked: &[&str], named: &[&str]) -> io::Result<()> {
    let (got, want) = (run(dir, walked)?, run(dir, named)?);
    let errors = String::from_utf8_lossy(&got.stderr);
    assert_eq!(got.status.code(), Some(0), "{walked:?}: {errors}");
    assert!(!want.stdout.is_empty(), "{named:?}");
    assert!(
        got.stdout == want.stdout,
        "{walked:?} differs from {named:?}"
    );
    Ok(())
}

#[test]
fn a_directory_gives_what_its_text_files_give() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let names = tree(dir.path())?;
    // Skipped by the walk, even when large enough to be split.
    put(dir.path(), "logs/blob.bin", b"nul \0 byte\n")?;
    put(dir.path(), "logs/big.bin", &b"\0\n".repeat(5 << 20))?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for options in [&["-j4"][..], &["-j1"], &["--unordered"], &["--rotated"]] {
        let walked = [options, &["-r", "count", "logs"]].concat();
        same(dir.path(), &walked, &[options, &["count"], &names].concat())?;
    }
    same(
        dir.path(),
        &["-r", "--include=*.txt", "count", "logs"],
        &["count", "logs/empty.txt", "logs/notes.txt"],
    )
}

#[test]
fn no_path_means_the_current_directory_and_an_empty_one_counts_nothing() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    assert_eq!(run(dir.path(), &["-r", "count"])?.stdout, b"count\n0\n");
    put(dir.path(), "sub/f", b"here\n")?;
    assert_eq!(
        run(dir.path(), &["--recursive", "count"])?.stdout,
        b"count\n1\n"
    );
    for bad in [
        &["--exclude-dir", "x", "count"][..],
        &["-r", "--include", "[", "count"],
    ] {
        assert_eq!(run(dir.path(), bad)?.status.code(), Some(2), "{bad:?}");
    }
    Ok(())
}
