//! `--raw`: lines as text.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

fn pl_stat(args: &[&str], input: &[u8]) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A refused expression closes the pipe before this is read.
        let _ = stdin.write_all(input);
    }
    child.wait_with_output()
}

#[test]
fn lines_are_grouped_without_their_endings() -> io::Result<()> {
    let out = pl_stat(&["--raw", "count by line"], b"b\r\na\nb\n{\"x\":1}\nb")?;
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "line\tcount\na\t1\nb\t3\n{\"x\":1}\t1\n"
    );
    Ok(())
}

#[test]
fn no_field_but_line_is_allowed_and_it_is_not_a_number() -> io::Result<()> {
    for expression in ["count by status", "sum(line)", "max(bytes) by line"] {
        let out = pl_stat(&["--raw", expression], b"1\n")?;
        assert_eq!(out.status.code(), Some(2), "{expression}");
        assert!(out.stdout.is_empty(), "{expression}");
    }
    Ok(())
}
