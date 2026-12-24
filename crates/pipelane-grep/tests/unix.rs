//! Comparison with `zgrep`.
#![cfg(unix)]

mod common;

use common::{log, pl_grep, sorted_lines, write};
use std::io;
use std::path::Path;
use std::process::Command;

fn zgrep(dir: &Path, pattern: &str, files: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new("zgrep")
        .current_dir(dir)
        .env("LC_ALL", "C")
        .args(["-E", pattern])
        .args(files)
        .output()?;
    assert!(output.status.code() < Some(2), "zgrep failed");
    Ok(output.stdout)
}

#[test]
fn matches_zgrep_in_both_modes() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = [
        "big.log.gz",
        "plain.log",
        "empty.log",
        "open.log",
        "two words.gz",
    ];
    write(dir.path(), files[0], &log("big", 40_000))?;
    write(dir.path(), files[1], &log("plain", 500))?;
    write(dir.path(), files[2], b"")?;
    write(
        dir.path(),
        files[3],
        b"GET /a 500\r\n\n(x) a.b\nno newline 404",
    )?;
    write(dir.path(), files[4], b"status=500 ms=12\nstatus=200 ms=7\n")?;
    let patterns = [
        "hit",
        "^plain",
        "x$",
        "(500|404)$",
        "^$",
        "a\\.b",
        "\\(x\\)",
        "[0-9]{7} hit",
        "status=[45][0-9]+ ms=",
        ".",
        "nothing matches this",
    ];
    for pattern in patterns {
        for names in [&files[..], &files[..1], &files[3..4]] {
            let want = zgrep(dir.path(), pattern, names)?;
            let run = |mode: &[&str]| {
                pl_grep(dir.path(), &[mode, &[pattern], names].concat()).map(|o| o.stdout)
            };
            assert!(run(&["-j4"])? == want, "ordered {pattern:?} {names:?}");
            let got = run(&["--unordered", "-j4"])?;
            assert!(
                sorted_lines(&got) == sorted_lines(&want),
                "unordered {pattern:?} {names:?}"
            );
        }
    }
    Ok(())
}

/// Every v1 option and the exit status, on syntax both tools share.
#[test]
fn options_match_zgrep() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "a.gz", &log("a", 30_000))?;
    write(
        dir.path(),
        "b",
        b"HIT one\nx.y\nxzy\nhit two\nno newline hit",
    )?;
    write(dir.path(), "none", b"nothing\n")?;
    write(dir.path(), "empty", b"")?;
    let files = ["a.gz", "b", "none", "empty"];
    let options = [
        "", "-i", "-F", "-n", "-c", "-l", "-q", "-h", "-m1", "-m3", "-m0", "-in", "-hn", "-hc",
        "-ic", "-lc", "-cl", "-nc", "-ln", "-qc", "-ql", "-inm2", "-cm5", "-cm0", "-lm1", "-lm0",
        "-Fin", "-hl",
    ];
    for option in options {
        for pattern in ["hit", "x.y", "absent"] {
            for names in [&files[..], &files[1..2], &files[2..3]] {
                let mut args: Vec<&str> = Vec::new();
                if !option.is_empty() {
                    args.push(option);
                }
                args.push(pattern);
                args.extend(names);
                // zgrep takes -F in place of -E, not with it.
                let flavour: &[&str] = if option.contains('F') { &[] } else { &["-E"] };
                // Under -lc GNU grep prints only names; BSD grep prints counts
                // too. Asking the reference for -l alone gives GNU's answer.
                let mut reference = args.clone();
                if option.contains('l') && option.contains('c') {
                    reference[0] = "-l";
                }
                let mut want = Command::new("zgrep")
                    .current_dir(dir.path())
                    .env("LC_ALL", "C")
                    .args(flavour)
                    .args(&reference)
                    .output()?;
                // The zgrep script prints names under -ql; grep prints nothing.
                // BSD grep, which is zgrep on macOS, prints every line under
                // -m0; GNU grep prints nothing. pl-grep follows GNU grep.
                if option.contains('q') || option.contains("m0") {
                    want.stdout.clear();
                }
                for unordered in [false, true] {
                    let mode: &[&str] = if unordered {
                        &["--unordered", "-j4"]
                    } else {
                        &["-j4"]
                    };
                    let got = pl_grep(dir.path(), &[mode, &args].concat())?;
                    let same = if unordered {
                        sorted_lines(&got.stdout) == sorted_lines(&want.stdout)
                    } else {
                        got.stdout == want.stdout
                    };
                    assert_eq!(got.status.code(), want.status.code(), "{mode:?} {args:?}");
                    assert!(same, "{mode:?} {args:?}");
                }
            }
        }
    }
    Ok(())
}
