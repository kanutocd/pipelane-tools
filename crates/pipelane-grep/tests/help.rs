//! The README shows what `--help` prints.

use std::io;
use std::process::Command;

#[test]
fn the_readme_holds_the_help_text() -> io::Result<()> {
    let help = Command::new(env!("CARGO_BIN_EXE_pl-grep"))
        .arg("--help")
        .output()?;
    // Git may check the README out with CRLF endings.
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let shown = format!("```text\n{}```", String::from_utf8_lossy(&help.stdout));
    assert!(
        readme.contains(&shown),
        "update the Usage section of README.md"
    );
    Ok(())
}
