//! Command-line behavior of `pl-grep`, on every platform.

mod common;

use common::{gz, log, pl_grep, sorted_lines, write};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// A big first file, so later files finish while it is still being searched.
const FILES: [(&str, usize); 6] = [
    ("a.log.gz", 60_000),
    ("b.log", 9_000),
    ("c.log.gz", 100),
    ("d.log", 0),
    ("e.log.gz", 20_000),
    ("f.log", 3_000),
];

/// Writes `FILES` and returns what a serial search for `hit` prints.
fn fixture(dir: &Path) -> io::Result<Vec<u8>> {
    let mut want = Vec::new();
    for (name, lines) in FILES {
        let data = log(name, lines);
        write(dir, name, &data)?;
        for line in data.split_inclusive(|&b| b == b'\n') {
            if line.windows(3).any(|w| w == b"hit") {
                want.extend_from_slice(format!("{name}:").as_bytes());
                want.extend_from_slice(line);
            }
        }
    }
    Ok(want)
}

fn args<'a>(options: &[&'a str]) -> Vec<&'a str> {
    let mut args = options.to_vec();
    args.push("hit");
    args.extend(FILES.iter().map(|f| f.0));
    args
}

#[test]
fn ordered_output_is_identical_when_every_buffer_spills() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let spill = tempfile::tempdir()?;
    let want = fixture(dir.path())?;
    let spill_arg = spill.path().to_str().expect("UTF-8 temp path");
    for _ in 0..5 {
        let got = pl_grep(
            dir.path(),
            &args(&["-j", "4", "--buffer-mem", "0", "--spill-dir", spill_arg]),
        )?;
        assert_eq!(got.status.code(), Some(0), "{:?}", got.stderr);
        assert!(got.stdout == want, "ordered output differs");
        assert_eq!(std::fs::read_dir(spill.path())?.count(), 0, "files left");
    }
    Ok(())
}

#[test]
fn ordered_output_is_the_same_for_any_lanes_and_budget() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let want = fixture(dir.path())?;
    for options in [
        &["-j1"][..],
        &["-j", "3"],
        &["-j8", "--buffer-mem=100K"],
        &[],
    ] {
        let got = pl_grep(dir.path(), &args(options))?;
        assert!(got.stdout == want, "{options:?} differs");
    }
    Ok(())
}

#[test]
fn unordered_output_has_the_same_lines() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let want = fixture(dir.path())?;
    for _ in 0..10 {
        let got = pl_grep(dir.path(), &args(&["--unordered", "-j", "4"]))?;
        assert_eq!(got.status.code(), Some(0));
        assert!(
            sorted_lines(&got.stdout) == sorted_lines(&want),
            "lines differ"
        );
    }
    Ok(())
}

/// The spill directory is only touched when something has to spill, so a
/// missing one shows that the option is honoured.
#[test]
fn an_unusable_spill_directory_is_reported() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let want = fixture(dir.path())?;
    let got = pl_grep(
        dir.path(),
        &args(&["-j4", "--buffer-mem", "0", "--spill-dir", "missing"]),
    )?;
    assert_eq!(got.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&got.stderr).contains("spill"));
    assert!(want.starts_with(&got.stdout), "output is not a prefix");
    Ok(())
}

#[test]
fn a_bad_file_is_reported_and_the_rest_are_searched() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "a.log", b"hit a\n")?;
    write(dir.path(), "z.log", b"hit z\n")?;
    let mut cut = gz(&log("cut", 20_000))?;
    cut.truncate(cut.len() / 2);
    std::fs::write(dir.path().join("cut.gz"), cut)?;
    for mode in [&["-j4"][..], &["--unordered", "-j4"]] {
        let args = [mode, &["hit", "a.log", "nope", "cut.gz", "z.log"]].concat();
        let got = pl_grep(dir.path(), &args)?;
        let out = String::from_utf8_lossy(&got.stdout);
        let errors = String::from_utf8_lossy(&got.stderr);
        assert_eq!(got.status.code(), Some(2));
        for line in ["a.log:hit a\n", "z.log:hit z\n", "cut.gz:cut 0000000 hit"] {
            assert!(out.contains(line), "{mode:?}: missing {line}");
        }
        assert!(errors.contains("pl-grep: nope: "), "{errors}");
        assert!(errors.contains("pl-grep: cut.gz: "), "{errors}");
    }
    Ok(())
}

#[test]
fn one_file_has_no_name_prefix_and_lines_end_with_newlines() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(), "a.log", b"hit 1\nmiss\nhit 2")?;
    let got = pl_grep(dir.path(), &["^hit [0-9]$", "a.log"])?;
    assert_eq!(got.stdout, b"hit 1\nhit 2\n");
    Ok(())
}

fn with_stdin(dir: &Path, args: &[&str], input: &[u8]) -> io::Result<Vec<u8>> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output()?;
    writer.join().expect("writer")?;
    Ok(output.stdout)
}

#[test]
fn searches_plain_and_gzip_stdin() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = log("in", 50_000);
    write(dir.path(), "want", &data)?;
    let want = pl_grep(dir.path(), &["hit", "want"])?.stdout;
    assert!(!want.is_empty());
    for input in [data.clone(), gz(&data)?] {
        assert!(with_stdin(dir.path(), &["-j4", "hit"], &input)? == want);
        let got = with_stdin(dir.path(), &["--unordered", "-j4", "hit", "-"], &input)?;
        assert!(sorted_lines(&got) == sorted_lines(&want));
    }
    Ok(())
}

#[test]
fn live_stdin_lines_are_not_held_back() -> io::Result<()> {
    use std::io::{BufRead, BufReader};
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .args(["-j4", "hit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let stdout = child.stdout.take().expect("piped");
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let _ = sent.send(line);
        }
    });
    for n in 0..3 {
        writeln!(stdin, "hit {n}")?;
        let line = received
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("line held back")?;
        assert_eq!(line, format!("hit {n}"));
    }
    drop(stdin);
    assert!(child.wait()?.success());
    Ok(())
}

#[test]
fn rotated_searches_oldest_first() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let names = ["app.log", "app.log.1", "app.log.10.gz", "app.log.2.gz"];
    for name in names {
        write(dir.path(), name, b"hit\n")?;
    }
    let got = pl_grep(dir.path(), &[&["--rotated", "hit"][..], &names].concat())?;
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        "app.log.10.gz:hit\napp.log.2.gz:hit\napp.log.1:hit\napp.log:hit\n"
    );
    Ok(())
}

#[test]
fn usage_errors_exit_2_with_nothing_on_stdout() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    for args in [
        &[][..],
        &["-z", "x"],
        &["("],
        &["-j", "0", "x"],
        &["--spill-dir"],
    ] {
        let got = pl_grep(dir.path(), args)?;
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        assert!(got.stdout.is_empty());
        assert!(!got.stderr.is_empty());
    }
    Ok(())
}

/// Like `grep`, the first `-` reads all of stdin and later ones find nothing.
/// Two lanes reading it at once would cut lines apart.
#[test]
fn a_repeated_stdin_argument_reads_it_once() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = log("in", 100_000);
    write(dir.path(), "want", &data)?;
    let want: Vec<u8> = pl_grep(dir.path(), &["hit", "want"])?
        .stdout
        .split_inclusive(|&b| b == b'\n')
        .flat_map(|line| [&b"(standard input):"[..], line].concat())
        .collect();
    for _ in 0..5 {
        assert!(with_stdin(dir.path(), &["-j4", "hit", "-", "-"], &data)? == want);
    }
    Ok(())
}

#[test]
fn a_closed_pipe_is_quiet() -> io::Result<()> {
    use std::io::Read;
    let dir = tempfile::tempdir()?;
    write(dir.path(), "a.log", &log("a", 200_000))?;
    for mode in [&["-j4"][..], &["--unordered", "-j4"]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
            .current_dir(dir.path())
            .args(mode)
            .args(["hit", "a.log", "a.log", "a.log"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdout = child.stdout.take().expect("piped");
        stdout.read_exact(&mut [0; 100])?;
        drop(stdout);
        let got = child.wait_with_output()?;
        let errors = String::from_utf8_lossy(&got.stderr);
        assert_eq!((got.status.code(), &*errors), (Some(0), ""), "{mode:?}");
    }
    Ok(())
}
