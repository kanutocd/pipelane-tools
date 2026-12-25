//! The plan's hardening cases. `head` and quiet stdin are in the pipe tests.

use flate2::{write::GzEncoder, Compression};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output};

fn gz(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

/// Gzip files with something wrong after or inside the stream. Each holds the
/// line `good`, except `header`, which holds nothing readable.
fn corrupt(dir: &Path) -> io::Result<[&'static str; 4]> {
    let good = gz(b"good\n")?;
    let mut checksum = good.clone();
    let at = checksum.len() - 6;
    checksum[at] ^= 255;
    let cut = good[..good.len() - 4].to_vec();
    let junk = [good, b"JUNK".to_vec()].concat();
    std::fs::write(dir.join("checksum"), checksum)?;
    std::fs::write(dir.join("cut"), cut)?;
    std::fs::write(dir.join("junk"), junk)?;
    std::fs::write(dir.join("header"), b"\x1f\x8bgarbage")?;
    Ok(["checksum", "cut", "junk", "header"])
}

fn run(dir: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .current_dir(dir)
        .args(args)
        .output()
}

fn check(got: &Output, stdout: &[u8], status: i32, what: &str) {
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(stdout),
        "{what}"
    );
    let errors = String::from_utf8_lossy(&got.stderr);
    assert_eq!(got.status.code(), Some(status), "{what}: {errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}

const PREFIX: &[&str] = &["-h", "."];

#[test]
fn a_corrupt_file_is_reported_and_the_next_is_read() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("after"), "after\n")?;
    for file in corrupt(dir.path())? {
        for mode in [&[][..], &["--unordered", "-j1"]] {
            let got = run(dir.path(), &[mode, PREFIX, &[file, "after"]].concat())?;
            let want: &[u8] = if file == "header" {
                b"after\n"
            } else {
                b"good\nafter\n"
            };
            check(&got, want, 2, file);
            let errors = String::from_utf8_lossy(&got.stderr);
            assert!(errors.contains(&format!("pl-grep: {file}: ")), "{errors}");
        }
    }
    Ok(())
}

/// Tape tools pad files with zeros, which `gzip -cd` ignores.
#[test]
fn zero_padding_after_a_gzip_stream_is_ignored() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let members = [gz(b"good\n")?, gz(b"more\n")?, vec![0; 100_000]].concat();
    std::fs::write(dir.path().join("padded"), members)?;
    check(
        &run(dir.path(), &[PREFIX, &["padded"]].concat())?,
        b"good\nmore\n",
        0,
        "padded",
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_is_reported_and_the_next_is_read() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("after"), "after\n")?;
    std::fs::create_dir(dir.path().join("directory"))?;
    let locked = dir.path().join("locked");
    std::fs::write(&locked, "secret\n")?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0))?;
    let mut unreadable = vec!["directory"];
    // Root can read it anyway.
    if std::fs::File::open(&locked).is_err() {
        unreadable.push("locked");
    }
    for file in unreadable {
        let got = run(dir.path(), &[PREFIX, &[file, "after"]].concat())?;
        check(&got, b"after\n", 2, file);
    }
    Ok(())
}

#[test]
fn a_line_over_the_cap_is_skipped_and_reported() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut data = b"hit 1\n".to_vec();
    data.extend(vec![b'x'; 65 << 20]);
    data.extend_from_slice(b" hit\nhit 2\n");
    std::fs::write(dir.path().join("f"), gz(&data)?)?;
    let got = run(dir.path(), &["-n", "hit", "f"])?;
    check(&got, b"1:hit 1\n3:hit 2\n", 2, "long line");
    Ok(())
}

#[test]
fn invalid_utf8_is_matched_and_printed_as_it_is() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("f"), b"\xff hit \xfe\n\xff\n")?;
    let got = run(dir.path(), &["hit", "f"])?;
    assert_eq!(got.stdout, b"\xff hit \xfe\n");
    Ok(())
}
