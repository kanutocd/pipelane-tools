//! `-A`, `-B` and `-C` against GNU `grep`.

#![cfg(target_os = "linux")]

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Stdin is the file `input`, if one is named. A pipe filled by hand could
/// stall against a full output pipe.
fn run(
    program: &str,
    dir: &Path,
    args: &[&str],
    input: &str,
) -> io::Result<(Vec<u8>, Option<i32>)> {
    let stdin = if input.is_empty() {
        Stdio::null()
    } else {
        fs::File::open(dir.join(input))?.into()
    };
    let out = Command::new(program)
        .current_dir(dir)
        .args(args)
        .stdin(stdin)
        .output()?;
    Ok((out.stdout, out.status.code()))
}

#[test]
fn the_output_and_exit_status_are_those_of_grep() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    // Gaps of every small size, over several blocks, and long lines that put
    // block boundaries next to matches.
    let mut state = 7u64;
    let large = (0..30_000)
        .map(|i| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let hit = if (state >> 40) % 5 == 0 { "hit" } else { "-" };
            let long = if i % 997 == 0 { 40_000 } else { 0 };
            format!("{i} {hit} {}\n", "x".repeat(long))
        })
        .collect::<Vec<_>>()
        .concat();
    fs::write(dir.path().join("large"), &large)?;
    fs::write(dir.path().join("small"), "hit\na\nhit\nb\nc\nd\nhit\nlast")?;
    fs::write(dir.path().join("none"), "a\nb\n")?;
    fs::write(dir.path().join("end"), "a\nb\nhit")?;
    fs::write(dir.path().join("empty"), "")?;

    let contexts: [&[&str]; 9] = [
        &["-A1"],
        &["-B1"],
        &["-C2"],
        &["-C0"],
        &["-A3", "-B1"],
        &["-C3", "-A0"],
        &["-B9000", "-A2"],
        &["-C1", "--no-group-separator"],
        &["--after-context=2", "--before-context", "3"],
    ];
    let others: [&[&str]; 10] = [
        &[],
        &["-n"],
        &["-h"],
        &["-v"],
        &["-o"],
        &["-v", "-o", "-n"],
        &["-m2", "-n"],
        &["-v", "-m3"],
        &["-c"],
        &["-l"],
    ];
    let sets: [&[&str]; 3] = [
        &["none", "small", "empty", "end", "small"],
        &["large"],
        &["large", "small"],
    ];
    for context in contexts {
        for other in others {
            for files in sets {
                let args = [context, other, &["hit"], files].concat();
                let ours = run(env!("CARGO_BIN_EXE_pl-grep"), dir.path(), &args, "")?;
                let theirs = run("grep", dir.path(), &args, "")?;
                assert!(ours == theirs, "{args:?}: {:?} and {:?}", ours.1, theirs.1);
            }
            // Stdin alone, where lanes would otherwise share the blocks.
            let args = [context, other, &["hit"]].concat();
            let ours = run(env!("CARGO_BIN_EXE_pl-grep"), dir.path(), &args, "large")?;
            let theirs = run("grep", dir.path(), &args, "large")?;
            assert!(ours == theirs, "stdin {args:?}");
        }
    }
    Ok(())
}
