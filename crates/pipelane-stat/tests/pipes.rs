//! A closed output pipe. Alone in its test binary, as on macOS a process
//! spawned by another thread can inherit the pipe and keep it open.
#![cfg(unix)]

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

#[test]
fn a_closed_pipe_is_quiet() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut file = std::fs::File::create(dir.path().join("f"))?;
    for i in 0..10_000 {
        writeln!(file, "{{\"k\":\"{i:050}\"}}")?;
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .current_dir(dir.path())
        .args(["count by k", "f"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = child.stdout.take().expect("piped");
    stdout.read_exact(&mut [0; 8])?;
    drop(stdout);
    let got = child.wait_with_output()?;
    assert_eq!(got.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&got.stderr), "");
    Ok(())
}
