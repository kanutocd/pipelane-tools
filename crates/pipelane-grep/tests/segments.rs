//! A large plain file is searched in segments. A gzip file stays whole, so two
//! directories holding the same names and bytes have to give the same output.

#[allow(dead_code)]
mod common;

use common::{gz, pl_grep, sorted_lines};
use std::io;
use std::path::Path;

/// Segments are 8 MiB, so this is two of them, and the long line covers three.
const SIZE: usize = 9 << 20;

/// Lines of varying length; `rare` is in one of 5000.
fn log(tag: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for n in 0.. {
        if out.len() >= SIZE {
            break;
        }
        let word = match n % 5000 {
            4999 => "rare",
            x if x % 3 == 0 => "Often",
            _ => "other",
        };
        let pad = "x".repeat(n % 307);
        out.extend_from_slice(format!("{tag} {n} {word} {pad}\n").as_bytes());
    }
    out
}

/// Writes each file plain under `split` and compressed under `whole`.
fn fixture(dir: &Path) -> io::Result<()> {
    let mut long = b"rare start\n".to_vec();
    long.extend(vec![b'y'; 17 << 20]); // a line longer than two segments
    long.extend_from_slice(b" rare\nrare end, no newline");
    let files = [
        ("a", log("a")),
        ("small", b"rare\nOften\n".to_vec()),
        ("long", long),
        ("none", vec![b'\n'; SIZE]),
        ("last", log("last")),
    ];
    for sub in ["split", "whole"] {
        std::fs::create_dir(dir.join(sub))?;
    }
    for (name, data) in files {
        std::fs::write(dir.join("split").join(name), &data)?;
        std::fs::write(dir.join("whole").join(name), gz(&data)?)?;
    }
    Ok(())
}

const FILES: [&str; 5] = ["a", "small", "long", "none", "last"];

#[test]
fn split_files_give_the_output_and_status_of_whole_ones() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    fixture(dir.path())?;
    let options: [&[&str]; 10] = [
        &[],
        &["-i"],
        &["-n"],
        &["-c"],
        &["-l"],
        &["-hc"],
        &["-nc"],
        &["-m2"],
        &["-lc"],
        &["-q"],
    ];
    for option in options {
        for pattern in ["rare", "often", "absent"] {
            // Frequent lines are only interesting where they differ.
            if pattern == "often" && !matches!(option, ["-i"]) {
                continue;
            }
            for files in [&FILES[..], &FILES[..1]] {
                let args = [option, &[pattern], files].concat();
                let want = pl_grep(&dir.path().join("whole"), &args)?;
                for lanes in ["-j1", "-j4"] {
                    let got = pl_grep(&dir.path().join("split"), &[&[lanes], &args[..]].concat())?;
                    assert!(got.stdout == want.stdout, "{lanes} {args:?}");
                    assert_eq!(got.status.code(), want.status.code(), "{lanes} {args:?}");
                }
                let args = [&["--unordered", "-j4"], &args[..]].concat();
                let got = pl_grep(&dir.path().join("split"), &args)?;
                assert!(
                    sorted_lines(&got.stdout) == sorted_lines(&want.stdout),
                    "{args:?}"
                );
                assert_eq!(got.status.code(), want.status.code(), "{args:?}");
            }
        }
    }
    Ok(())
}
