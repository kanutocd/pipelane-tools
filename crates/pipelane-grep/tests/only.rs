//! `-o` against `zgrep -o`.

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
    // Several blocks, with lines of no, one and two matches.
    let large = (0..100_000)
        .map(|i| ["line 1 and 22\n", "no digits\n", "333\n", "\n"][i % 4])
        .collect::<String>();
    fs::write(dir.path().join("large"), &large)?;
    fs::write(dir.path().join("unended"), "a1 b2\r\nc3")?;
    let mut gz = flate2::write::GzEncoder::new(
        File::create(dir.path().join("large.gz"))?,
        flate2::Compression::fast(),
    );
    gz.write_all(large.as_bytes())?;
    gz.finish()?;

    let files = ["large", "unended", "large.gz"];
    let options: [&[&str]; 8] = [
        &[],
        &["-n"],
        &["-h"],
        &["-c"],
        &["-l"],
        &["-n", "-m3"],
        &["-v"],
        &["-q"],
    ];
    // Patterns that mean the same to both, including ones that match nothing.
    for pattern in ["[0-9][0-9]*", "^line", "i.", "s*$", "x*", "absent"] {
        for extra in options {
            for names in [&files[..], &files[1..2]] {
                let args = [&["-o"][..], extra, &[pattern], names].concat();
                let ours = run(env!("CARGO_BIN_EXE_pl-grep"), dir.path(), &args)?;
                let theirs = run("zgrep", dir.path(), &args)?;
                assert!(ours == theirs, "{args:?}: {:?} and {:?}", ours.1, theirs.1);
            }
        }
    }
    Ok(())
}
