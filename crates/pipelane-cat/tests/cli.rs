//! Command-line behavior of `pl-cat`.

use std::process::Command;

#[test]
fn unimplemented_tool_reports_an_error() -> std::io::Result<()> {
    let output = Command::new(env!("CARGO_BIN_EXE_pl-cat")).output()?;
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    Ok(())
}
