//! Options and exit statuses, on every platform.

mod common;

use common::{gz, log, pl_grep, sorted_lines, write};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Runs `pl-grep` and returns its output and exit status.
fn run(dir: &Path, args: &[&str]) -> io::Result<(String, i32)> {
    let got = pl_grep(dir, args)?;
    let out = String::from_utf8_lossy(&got.stdout).into_owned();
    Ok((out, got.status.code().expect("exit code")))
}

#[test]
fn exit_status_follows_matches_and_errors() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "f", b"a\n")?;
    for mode in [&["-j4"][..], &["--unordered", "-j4"]] {
        for (args, status) in [
            (&["a", "f"][..], 0),
            (&["z", "f", "f"], 1),
            (&["a", "f", "nope"], 2),
            (&["z", "nope", "f"], 2),
            (&["-q", "a", "nope", "f"], 0),
            (&["-q", "a", "f", "nope"], 0),
            (&["-q", "z", "nope", "f"], 2),
            (&["-q", "z", "f"], 1),
            (&["-c", "z", "f"], 1),
            (&["-l", "z", "f"], 1),
        ] {
            let (out, got) = run(dir.path(), &[mode, args].concat())?;
            assert_eq!(got, status, "{mode:?} {args:?}");
            if args[0] == "-q" {
                assert_eq!(out, "");
            }
        }
    }
    Ok(())
}

#[test]
fn options_can_be_grouped() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "f", b"A.\nab\nxa.\na.\n")?;
    write(dir.path(), "g", b"a.\n")?;
    let want = ("1:A.\n3:xa.\n1:a.\n".to_owned(), 0);
    for options in [&["-inFhm2"][..], &["-i", "-n", "-F", "-h", "-m", "2"]] {
        let got = run(dir.path(), &[options, &["a.", "f", "g"]].concat())?;
        assert_eq!(got, want, "{options:?}");
    }
    for bad in [&["-m"][..], &["-m", "x", "a"], &["-nz", "a"]] {
        assert_eq!(run(dir.path(), bad)?.1, 2, "{bad:?}");
    }
    Ok(())
}

fn with_stdin(args: &[&str], input: &[u8]) -> io::Result<(Vec<u8>, i32)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let input = input.to_vec();
    // The write fails if `pl-grep` rightly stops reading early.
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let got = child.wait_with_output()?;
    let _ = writer.join();
    Ok((got.stdout, got.status.code().expect("exit code")))
}

/// Lanes search stdin in blocks, so numbers and counts must be put together.
#[test]
fn stdin_line_numbers_and_counts_match_a_file() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = log("in", 60_000);
    write(dir.path(), "f", &data)?;
    for options in [&["-n"][..], &["-c"], &["-m", "7", "-n"], &["-c", "-m7"]] {
        let want = pl_grep(dir.path(), &[options, &["hit", "f"]].concat())?.stdout;
        for input in [data.clone(), gz(&data)?] {
            let args = [options, &["-j4", "hit"]].concat();
            assert!(with_stdin(&args, &input)?.0 == want, "{options:?}");
            let args = [options, &["--unordered", "-j4", "hit"]].concat();
            let got = with_stdin(&args, &input)?.0;
            assert!(sorted_lines(&got) == sorted_lines(&want), "{options:?}");
        }
    }
    Ok(())
}

/// Each of these knows its answer after one line, while stdin stays open.
#[test]
fn options_that_need_one_line_stop_reading_stdin() -> io::Result<()> {
    for (args, want) in [
        (&["-q", "hit"][..], ""),
        (&["-l", "hit"], "(standard input)\n"),
        (&["-m1", "hit"], "hit\n"),
        (&["-m1", "-c", "hit"], "1\n"),
        (&["-q", "--unordered", "hit", "-", "-"], ""),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped");
        stdin.write_all(b"hit\n")?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(20) {
                child.kill()?;
                panic!("{args:?} kept reading");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut out = String::new();
        child
            .stdout
            .take()
            .expect("piped")
            .read_to_string(&mut out)?;
        assert_eq!(
            (out.as_str(), child.wait()?.code()),
            (want, Some(0)),
            "{args:?}"
        );
        drop(stdin);
    }
    Ok(())
}
