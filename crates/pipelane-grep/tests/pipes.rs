//! Stopping when the output pipe closes.
//!
//! These tests need every other copy of the pipe's read end to be gone. macOS
//! cannot create a pipe and mark it close-on-exec in one step, so a process
//! spawned by another thread can inherit it. That is why they have a test
//! binary of their own and run one at a time.
#![cfg(unix)]

#[allow(dead_code)]
mod common;

use common::{log, write};
use std::io::{self, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wait(child: &mut Child) -> io::Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill()?;
            panic!("pl-grep did not stop after its output closed");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads a little, closes the pipe, and expects a quiet exit.
fn close_early(child: &mut Child) -> io::Result<()> {
    let mut stdout = child.stdout.take().expect("piped");
    stdout.read_exact(&mut [0; 100])?;
    drop(stdout);
    let status = wait(child)?;
    let mut errors = String::new();
    child
        .stderr
        .take()
        .expect("piped")
        .read_to_string(&mut errors)?;
    assert_eq!((status.code(), errors.as_str()), (Some(0), ""));
    Ok(())
}

/// The second input never ends and never matches, so only a check inside the
/// file can stop the lane that reads it.
#[test]
fn a_closed_pipe_stops_a_lane_in_the_middle_of_a_file() -> io::Result<()> {
    let _alone = alone();
    for mode in [&["-j2"][..], &["--unordered", "-j2"]] {
        let dir = tempfile::tempdir()?;
        write(dir.path(), "first", &log("first", 100_000))?;
        let fifo = dir.path().join("endless");
        assert!(Command::new("mkfifo").arg(&fifo).status()?.success());
        // Not joined: if the file is never opened, this stays blocked.
        std::thread::spawn(move || -> io::Result<()> {
            let mut pipe = std::fs::OpenOptions::new().write(true).open(fifo)?;
            loop {
                pipe.write_all(&b"miss\n".repeat(1000))?;
            }
        });
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
            .current_dir(dir.path())
            .args(mode)
            .args(["hit", "first", "endless"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        close_early(&mut child)?;
    }
    Ok(())
}

/// pipelane cannot cancel a source blocked in a read, so the process exits.
#[test]
fn a_closed_pipe_stops_a_search_of_quiet_stdin() -> io::Result<()> {
    let _alone = alone();
    for args in [&["hit"][..], &["--unordered", "hit"], &["hit", "-", "-"]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped");
        let mut stdout = child.stdout.take().expect("piped");
        stdin.write_all(b"hit 1\n")?;
        stdout.read_exact(&mut [0; 4])?;
        drop(stdout);
        stdin.write_all(b"hit 2\n")?; // the write that finds the pipe closed
        let status = wait(&mut child)?; // stdin is still open
        assert_eq!(status.code(), Some(0), "{args:?}");
        drop(stdin);
    }
    Ok(())
}

#[test]
fn a_line_from_live_stdin_after_a_file_is_not_held_back() -> io::Result<()> {
    let _alone = alone();
    let dir = tempfile::tempdir()?;
    write(dir.path(), "file", b"hit in a file\n")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .current_dir(dir.path())
        .args(["-h", "-j2", "hit", "file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take();
    if let Some(stdin) = &mut stdin {
        stdin.write_all(b"hit live\n")?;
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut got = vec![0; b"hit in a file\nhit live\n".len()];
            let _ = sender.send(stdout.read_exact(&mut got).map(|()| got));
        });
    }
    // Stdin stays open, so nothing but the line itself can bring it out.
    let got = receiver.recv_timeout(Duration::from_secs(10));
    child.kill()?;
    child.wait()?;
    match got {
        Ok(got) => assert_eq!(got?, b"hit in a file\nhit live\n"),
        Err(_) => panic!("the line from stdin was held back"),
    }
    Ok(())
}
