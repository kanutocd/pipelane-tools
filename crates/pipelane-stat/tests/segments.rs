//! A large plain file is read in segments. A gzip file of the same bytes stays
//! whole, so the two have to agree.

use flate2::{write::GzEncoder, Compression};
use serde_json::Value;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;

/// Segments are 8 MiB, so this is several of them.
const SIZE: usize = 28 << 20;

fn pl_stat(dir: &Path, args: &[&str]) -> io::Result<(Vec<u8>, String)> {
    let got = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .current_dir(dir)
        .args(args)
        .output()?;
    let errors = String::from_utf8_lossy(&got.stderr).into_owned();
    assert_eq!(got.status.code(), Some(0), "{args:?}: {errors}");
    Ok((got.stdout, errors))
}

fn write_both(dir: &Path, data: &[u8]) -> io::Result<()> {
    std::fs::write(dir.join("plain"), data)?;
    let mut encoder = GzEncoder::new(std::fs::File::create(dir.join("gz"))?, Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()?;
    Ok(())
}

/// Records of varying length, so that segment ends fall all over them.
fn records() -> Vec<u8> {
    let mut out = Vec::new();
    let mut n: u64 = 0;
    while out.len() < SIZE {
        n += 1;
        let ms = (n * 7919 % 100_003) as f64 / 97.0 - 10.0;
        let pad = "x".repeat((n % 701) as usize);
        let line = if n % 997 == 0 {
            format!("not json {pad}\n")
        } else {
            format!("{{\"k\":{},\"ms\":{ms},\"pad\":\"{pad}\"}}\n", n % 5)
        };
        out.extend_from_slice(line.as_bytes());
    }
    out
}

#[test]
fn a_split_file_gives_the_results_of_a_whole_one() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write_both(dir.path(), &records())?;
    let expression = "count, min(ms), max(ms), p50(ms), p99(ms), sum(ms), avg(ms) by k";
    let run =
        |lanes: &str, file: &str| pl_stat(dir.path(), &["--json", "-j", lanes, expression, file]);
    let (whole, skipped) = run("1", "gz")?;
    let split = run("1", "plain")?;
    assert_eq!(split.1, skipped);
    for lanes in ["3", "8"] {
        assert!(
            run(lanes, "plain")? == split,
            "-j {lanes} prints other bytes"
        );
    }
    let rows = |out: &[u8]| -> Vec<Value> {
        out.split(|&b| b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|l| serde_json::from_slice(l).expect("a JSON row"))
            .collect()
    };
    let (split, whole) = (rows(&split.0), rows(&whole));
    assert_eq!(split.len(), 5);
    assert_eq!(whole.len(), 5);
    for (split, whole) in split.iter().zip(&whole) {
        for name in ["k", "count", "min(ms)", "max(ms)", "p50(ms)", "p99(ms)"] {
            assert_eq!(split[name], whole[name], "{name}");
        }
        for name in ["sum(ms)", "avg(ms)"] {
            let (got, want) = (split[name].as_f64(), whole[name].as_f64());
            let (got, want) = (got.expect("a number"), want.expect("a number"));
            assert!((got - want).abs() <= want.abs() * 1e-11, "{name}");
        }
    }
    Ok(())
}

/// A line longer than a segment is counted once, by the segment it starts in.
#[test]
fn lines_longer_than_a_segment_are_counted_once() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut data = b"first\n".to_vec();
    data.extend(vec![b'x'; 20 << 20]);
    data.extend_from_slice(b"\nshort\n");
    data.extend(vec![b'y'; 9 << 20]); // and no newline at the end
    write_both(dir.path(), &data)?;
    for file in ["plain", "gz"] {
        assert_eq!(
            pl_stat(dir.path(), &["count", "-j4", file])?.0,
            b"count\n4\n",
            "{file}"
        );
    }
    Ok(())
}
