//! Comparison with `gzip -cdf`, which is what `zcat -f` runs.
#![cfg(unix)]

#[allow(dead_code)]
mod common;

use common::{files, pl_cat};
use std::io;
use std::path::Path;
use std::process::Command;

fn shell(dir: &Path, script: &str) -> io::Result<std::process::Output> {
    Command::new("sh")
        .current_dir(dir)
        .args(["-c", script])
        .output()
}

#[test]
fn matches_gzip_and_cat() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    // The BSD `gzip` on macOS drops files of 1 to 3 bytes; `cli.rs` covers them.
    let names: Vec<&str> = files(dir.path())?
        .iter()
        .filter(|f| !(1..4).contains(&f.1.len()))
        .map(|f| f.0)
        .collect();
    let list = names.join(" ");
    for (script, flags) in [
        (format!("gzip -cdf {list}"), &[][..]),
        (format!("gzip -cdf {list} | cat -n"), &["-n"]),
        (format!("gzip -cdf missing {list}"), &[]),
    ] {
        let want = shell(dir.path(), &script)?;
        let mut args = [flags, &["-j4", "--buffer-mem=64K"]].concat();
        if script.contains("missing") {
            args.push("missing");
        }
        args.extend(&names);
        let got = pl_cat(dir.path(), &args)?;
        assert!(!want.stdout.is_empty(), "{script}");
        assert!(got.stdout == want.stdout, "{script}");
    }
    Ok(())
}
