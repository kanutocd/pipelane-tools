//! Command-line behavior of `pl-cat`.

mod common;

use common::{files, log, pl_cat, write};
use std::io::{self, Write};
use std::process::{Command, Stdio};

fn sorted_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = data.split_inclusive(|&b| b == b'\n').collect();
    lines.sort_unstable();
    lines
}

#[test]
fn ordered_output_is_the_files_joined() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = files(dir.path())?;
    let names: Vec<&str> = files.iter().map(|f| f.0).collect();
    let want: Vec<u8> = files.iter().flat_map(|f| f.1.clone()).collect();
    for flags in [&["-j1"][..], &["-j4"], &["-j4", "--buffer-mem=0"]] {
        let got = pl_cat(dir.path(), &[flags, &names].concat())?;
        assert_eq!(got.status.code(), Some(0), "{flags:?}");
        assert!(got.stdout == want, "{flags:?}");
    }
    Ok(())
}

#[test]
fn unordered_output_has_the_same_lines_and_never_joins_files() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = files(dir.path())?;
    let names: Vec<&str> = files.iter().map(|f| f.0).collect();
    // Each file on its own, with its last line ended.
    let want: Vec<u8> = files
        .iter()
        .flat_map(|f| {
            let mut data = f.1.clone();
            if data.last().is_some_and(|&b| b != b'\n') {
                data.push(b'\n');
            }
            data
        })
        .collect();
    let got = pl_cat(dir.path(), &[&["--unordered", "-j4"][..], &names].concat())?;
    assert_eq!(got.status.code(), Some(0));
    assert!(sorted_lines(&got.stdout) == sorted_lines(&want));
    Ok(())
}

#[test]
fn one_file_is_not_changed_in_any_mode() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "open", b"a\nb")?;
    for flags in [&["open"][..], &["--unordered", "open"]] {
        assert_eq!(pl_cat(dir.path(), flags)?.stdout, b"a\nb");
    }
    Ok(())
}

#[test]
fn numbers_run_across_files_and_joined_lines() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "one", b"a\nb")?;
    write(dir.path(), "two.gz", b"c\n\nd\n")?;
    let got = pl_cat(dir.path(), &["-n", "one", "two.gz"])?;
    assert_eq!(got.stdout, b"     1\ta\n     2\tbc\n     3\t\n     4\td\n");
    Ok(())
}

#[test]
fn a_bad_file_is_reported_and_the_rest_are_printed() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "good", b"a\n")?;
    std::fs::write(dir.path().join("bad.gz"), b"\x1f\x8bnot gzip")?;
    for flags in [&[][..], &["--unordered"]] {
        let args = [flags, &["missing", "bad.gz", "good"]].concat();
        let got = pl_cat(dir.path(), &args)?;
        assert_eq!(got.status.code(), Some(2), "{flags:?}");
        assert_eq!(got.stdout, b"a\n", "{flags:?}");
        let errors = String::from_utf8_lossy(&got.stderr);
        assert!(errors.contains("pl-cat: missing:"), "{errors}");
        assert!(errors.contains("pl-cat: bad.gz:"), "{errors}");
    }
    Ok(())
}

#[test]
fn rotated_logs_are_printed_oldest_first() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "app.log", b"new\n")?;
    write(dir.path(), "app.log.1", b"middle\n")?;
    write(dir.path(), "app.log.2.gz", b"old\n")?;
    let got = pl_cat(
        dir.path(),
        &["--rotated", "app.log", "app.log.1", "app.log.2.gz"],
    )?;
    assert_eq!(got.stdout, b"old\nmiddle\nnew\n");
    Ok(())
}

#[test]
fn stdin_is_read_once_among_files() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "file", &log("file", 10))?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-cat"))
        .current_dir(dir.path())
        .args(["file", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(b"from stdin\n")?;
    }
    let got = child.wait_with_output()?;
    let want = [&log("file", 10)[..], b"from stdin\n"].concat();
    assert_eq!(got.stdout, want);
    Ok(())
}

#[test]
fn bad_options_exit_two() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    for args in [&["-x"][..], &["-j0"], &["--buffer-mem", "lots"]] {
        let got = pl_cat(dir.path(), args)?;
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        assert!(got.stdout.is_empty(), "{args:?}");
    }
    Ok(())
}

/// `Command` passes arguments as they are, as `cmd` and PowerShell do.
#[cfg(windows)]
#[test]
fn wildcards_are_expanded_on_windows() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "b.log", b"b\n")?;
    write(dir.path(), "a.log", b"a\n")?;
    let got = pl_cat(dir.path(), &["*.log"])?;
    assert_eq!(got.status.code(), Some(0));
    assert_eq!(got.stdout, b"a\nb\n");
    Ok(())
}
