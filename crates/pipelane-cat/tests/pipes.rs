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
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() > deadline {
            child.kill()?;
            panic!("pl-cat did not stop after its output closed");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read_then_close(child: &mut Child) -> io::Result<()> {
    if let Some(mut stdout) = child.stdout.take() {
        stdout.read_exact(&mut [0; 4])?;
    }
    Ok(())
}

#[test]
fn a_closed_pipe_ends_a_long_run_quietly() -> io::Result<()> {
    let _alone = alone();
    let dir = tempfile::tempdir()?;
    write(dir.path(), "a.gz", &log("a", 100_000))?;
    write(dir.path(), "b.gz", &log("b", 100_000))?;
    for flags in [&[][..], &["-n"], &["--unordered"]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-cat"))
            .current_dir(dir.path())
            .args([flags, &["-j2", "a.gz", "b.gz"]].concat())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        read_then_close(&mut child)?;
        assert_eq!(wait(&mut child)?.code(), Some(0), "{flags:?}");
        let mut errors = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            stderr.read_to_string(&mut errors)?;
        }
        assert_eq!(errors, "", "{flags:?}");
    }
    Ok(())
}

#[test]
fn a_closed_pipe_stops_a_copy_of_quiet_stdin() -> io::Result<()> {
    let _alone = alone();
    let dir = tempfile::tempdir()?;
    write(dir.path(), "file", b"from a file\n")?;
    for args in [
        &[][..],
        &["--unordered"],
        &["-", "-"],
        &["-j2", "file", "-"],
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pl-cat"))
            .current_dir(dir.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take();
        if let Some(stdin) = &mut stdin {
            stdin.write_all(b"one\n")?;
        }
        read_then_close(&mut child)?;
        if let Some(stdin) = &mut stdin {
            // The child may already be gone, if the file was enough to tell.
            let _ = stdin.write_all(b"two\n");
        }
        // Stdin is still open: only the closed output can end the run.
        assert_eq!(wait(&mut child)?.code(), Some(0), "{args:?}");
    }
    Ok(())
}

#[test]
fn a_line_from_live_stdin_after_a_file_is_not_held_back() -> io::Result<()> {
    let _alone = alone();
    let dir = tempfile::tempdir()?;
    write(dir.path(), "file", b"from a file\n")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-cat"))
        .current_dir(dir.path())
        .args(["-j2", "file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take();
    if let Some(stdin) = &mut stdin {
        stdin.write_all(b"live\n")?;
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut got = vec![0; b"from a file\nlive\n".len()];
            let _ = sender.send(stdout.read_exact(&mut got).map(|()| got));
        });
    }
    // Stdin stays open, so nothing but the line itself can bring it out.
    let got = receiver.recv_timeout(Duration::from_secs(10));
    child.kill()?;
    child.wait()?;
    match got {
        Ok(got) => assert_eq!(got?, b"from a file\nlive\n"),
        Err(_) => panic!("the line from stdin was held back"),
    }
    Ok(())
}
