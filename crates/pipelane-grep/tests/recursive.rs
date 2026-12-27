//! `-r`: searching directories.

#[allow(dead_code)]
mod common;

#[cfg(unix)]
use common::sorted_lines;
use common::{pl_grep, write};
use std::io;
use std::path::Path;
use std::process::Output;

fn put(root: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write(root, name, data)
}

/// Lines with the platform's separator written as `/`.
fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace('\\', "/")
}

fn tree(root: &Path) -> io::Result<()> {
    put(root, "logs/b/app.log", b"hit live\n")?;
    put(root, "logs/b/app.log.1", b"hit one\n")?;
    put(root, "logs/b/app.log.2.gz", b"hit two\n")?;
    put(root, "logs/a.log", b"miss\nhit a\n")?;
    put(root, "logs/.hidden", b"hit hidden\n")?;
    put(root, "logs/empty", b"")?;
    put(root, "logs/blob.bin", b"hit\0binary\n")?;
    put(root, "logs/blob.gz", b"hit\0binary\n")
}

#[test]
fn files_are_searched_in_path_order_and_binary_ones_are_skipped() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    tree(dir.path())?;
    let got = pl_grep(dir.path(), &["-r", "-j4", "hit", "logs"])?;
    assert_eq!(got.status.code(), Some(0));
    assert_eq!(
        text(&got),
        "logs/.hidden:hit hidden\nlogs/a.log:hit a\nlogs/b/app.log:hit live\n\
         logs/b/app.log.1:hit one\nlogs/b/app.log.2.gz:hit two\n"
    );
    let rotated = pl_grep(dir.path(), &["-r", "--rotated", "-h", "hit", "logs/b"])?;
    assert_eq!(text(&rotated), "hit two\nhit one\nhit live\n");
    Ok(())
}

#[test]
fn counts_and_names_leave_binary_files_out() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    tree(dir.path())?;
    let counts = pl_grep(dir.path(), &["-rc", "hit", "logs"])?;
    assert!(!text(&counts).contains("blob"), "{}", text(&counts));
    assert!(text(&counts).contains("logs/empty:0\n"));
    let names = pl_grep(dir.path(), &["-rl", "binary", "logs"])?;
    assert_eq!(names.status.code(), Some(1));
    assert!(names.stdout.is_empty());
    Ok(())
}

#[test]
fn a_named_binary_file_is_searched_as_before() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    tree(dir.path())?;
    let got = pl_grep(dir.path(), &["-r", "hit", "logs/blob.bin"])?;
    assert_eq!(got.stdout, b"hit\0binary\n");
    Ok(())
}

#[test]
fn no_path_means_the_current_directory() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    put(dir.path(), "sub/only.log", b"hit\n")?;
    assert_eq!(
        text(&pl_grep(dir.path(), &["-r", "hit"])?),
        "sub/only.log:hit\n"
    );
    let dotted = pl_grep(dir.path(), &["--recursive", "hit", "."])?;
    assert_eq!(text(&dotted), "./sub/only.log:hit\n");
    Ok(())
}

#[test]
fn an_empty_directory_has_no_match() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    for flags in [&["-r"][..], &["-r", "--unordered"], &["-rc"]] {
        let got = pl_grep(dir.path(), &[flags, &["hit"]].concat())?;
        assert_eq!(got.status.code(), Some(1), "{flags:?}");
        assert!(got.stdout.is_empty(), "{flags:?}");
    }
    Ok(())
}

#[test]
fn large_files_are_split_only_if_they_are_text() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut big = b"hit\n".repeat(5 << 20);
    put(dir.path(), "logs/text", &big)?;
    big[10] = 0;
    put(dir.path(), "logs/binary", &big)?;
    let got = pl_grep(dir.path(), &["-rc", "-j4", "hit", "logs"])?;
    assert_eq!(text(&got), format!("logs/text:{}\n", 5 << 20));
    Ok(())
}

#[cfg(unix)]
#[test]
fn matches_grep_on_text_files() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    for i in 0..300 {
        let name = format!("tree/{}/{}/f{i}.log", i % 7, i % 3);
        put(
            dir.path(),
            &name,
            format!("x {i}\nhit {i}\nHIT\n").as_bytes(),
        )?;
    }
    for flags in ["-r", "-rn", "-ri", "-rc", "-rl", "-rh"] {
        let want = std::process::Command::new("grep")
            .current_dir(dir.path())
            .args([flags, "-E", "hit", "tree"])
            .output()?;
        let got = pl_grep(dir.path(), &[flags, "-j4", "hit", "tree"])?;
        assert_eq!(got.status.code(), want.status.code(), "{flags}");
        assert!(
            sorted_lines(&got.stdout) == sorted_lines(&want.stdout),
            "{flags}"
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_in_the_tree_are_not_followed_but_a_named_one_is() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    put(dir.path(), "real/f", b"hit\n")?;
    put(dir.path(), "tree/g", b"hit g\n")?;
    symlink(dir.path().join("real"), dir.path().join("tree/link-dir"))?;
    symlink(dir.path().join("real/f"), dir.path().join("tree/link-file"))?;
    symlink(dir.path().join("real"), dir.path().join("named"))?;
    assert_eq!(
        text(&pl_grep(dir.path(), &["-r", "hit", "tree"])?),
        "tree/g:hit g\n"
    );
    assert_eq!(
        text(&pl_grep(dir.path(), &["-r", "hit", "named"])?),
        "named/f:hit\n"
    );
    Ok(())
}

/// Reading the file being written would never end.
#[cfg(unix)]
#[test]
fn the_output_file_is_not_searched() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    put(dir.path(), "in", &b"hit\n".repeat(100_000))?;
    let out = std::fs::File::create(dir.path().join("out"))?;
    let got = std::process::Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .current_dir(dir.path())
        .args(["-r", "hit"])
        .stdout(out)
        .output()?;
    assert_eq!(got.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&got.stderr).contains("also the output"));
    assert_eq!(std::fs::metadata(dir.path().join("out"))?.len(), 700_000);
    Ok(())
}

/// Root reads everything, so there is nothing to see then.
#[cfg(unix)]
#[test]
fn an_unreadable_directory_is_reported_and_the_rest_searched() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    put(dir.path(), "tree/locked/f", b"hit locked\n")?;
    put(dir.path(), "tree/open", b"hit\n")?;
    let locked = dir.path().join("tree/locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))?;
    let readable = std::fs::read_dir(&locked).is_ok();
    let got = pl_grep(dir.path(), &["-r", "hit", "tree"]);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))?;
    let got = got?;
    if !readable {
        assert_eq!(got.status.code(), Some(2));
        assert_eq!(text(&got), "tree/open:hit\n");
        assert!(String::from_utf8_lossy(&got.stderr).contains("locked"));
    }
    Ok(())
}

#[test]
fn include_keeps_matching_names_among_walked_files() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    tree(dir.path())?;
    let got = pl_grep(dir.path(), &["-r", "--include", "*.log", "hit", "logs"])?;
    assert_eq!(text(&got), "logs/a.log:hit a\nlogs/b/app.log:hit live\n");
    let bad = pl_grep(dir.path(), &["--include", "*.log", "hit", "logs/a.log"])?;
    assert_eq!(bad.status.code(), Some(2));
    Ok(())
}
