//! `-v` against `zgrep -v`.

#![cfg(target_os = "linux")]

use std::fs::{self, File};
use std::io::{self, Write};
use std::process::Command;

fn run(program: &str, dir: &std::path::Path, args: &[&str]) -> io::Result<(Vec<u8>, Option<i32>)> {
    let out = Command::new(program).current_dir(dir).args(args).output()?;
    Ok((out.stdout, out.status.code()))
}

#[test]
fn the_output_and_exit_status_are_those_of_zgrep() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    // Several blocks, with matches at different distances apart.
    let large = (0..200_000)
        .map(|i| format!("line {i} {}\n", if i % 7 == 0 { "hit" } else { "miss" }))
        .collect::<Vec<_>>()
        .concat();

    fs::write(dir.path().join("large"), &large)?;
    fs::write(dir.path().join("all"), "hit\nhit\n")?;
    fs::write(dir.path().join("unended"), "hit\nlast")?;
    fs::write(dir.path().join("empty"), "")?;
    let mut gz = flate2::write::GzEncoder::new(
        File::create(dir.path().join("large.gz"))?,
        flate2::Compression::fast(),
    );
    gz.write_all(large.as_bytes())?;
    gz.finish()?;

    let files = ["large", "all", "unended", "empty", "large.gz"];
    let options: [&[&str]; 9] = [
        &[],
        &["-n"],
        &["-c"],
        &["-l"],
        &["-h"],
        &["-m2"],
        &["-n", "-m3"],
        &["-c", "-m2"],
        &["-q"],
    ];
    for extra in options {
        for names in [&files[..], &files[1..2], &files[..1]] {
            let args = [&["-v"][..], extra, &["hit"], names].concat();
            let ours = run(env!("CARGO_BIN_EXE_pl-grep"), dir.path(), &args)?;
            let theirs = run("zgrep", dir.path(), &args)?;
            assert!(ours == theirs, "{args:?}: {:?} and {:?}", ours.1, theirs.1);
        }
    }
    Ok(())
}
