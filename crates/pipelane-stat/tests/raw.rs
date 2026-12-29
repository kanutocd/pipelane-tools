//! `--raw`: lines as text.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

fn pl_stat(args: &[&str], input: &[u8]) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A refused expression closes the pipe before this is read.
        let _ = stdin.write_all(input);
    }
    child.wait_with_output()
}

#[test]
fn lines_are_grouped_without_their_endings() -> io::Result<()> {
    let out = pl_stat(&["--raw", "count by line"], b"b\r\na\nb\n{\"x\":1}\nb")?;
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "line\tcount\na\t1\nb\t3\n{\"x\":1}\t1\n"
    );
    Ok(())
}

#[test]
fn no_field_but_line_is_allowed() -> io::Result<()> {
    for expression in ["count by status", "sum(status)", "max(bytes) by line"] {
        let out = pl_stat(&["--raw", expression], b"1\n")?;
        assert_eq!(out.status.code(), Some(2), "{expression}");
        assert!(out.stdout.is_empty(), "{expression}");
    }
    Ok(())
}

#[test]
fn every_aggregate_reads_line_as_a_number() -> io::Result<()> {
    // Spaces and endings are ignored. The last four lines are not finite numbers.
    let input = b" 4 \r\n2\n\t6\nnan\ninf\n\nms=5\n";
    let expression = "count, sum(line), avg(line), min(line), max(line), p99(line)";
    let out = pl_stat(&["--raw", expression], input)?;
    assert!(out.status.success());
    let table = String::from_utf8_lossy(&out.stdout);
    let (row, p99) = table.trim_end().rsplit_once('\t').unwrap_or_default();
    assert_eq!(
        row,
        "count\tsum(line)\tavg(line)\tmin(line)\tmax(line)\tp99(line)\n3\t12\t4\t2\t6"
    );
    // Percentiles are within 1%.
    assert!(
        p99.parse().is_ok_and(|p: f64| (p - 6.0).abs() <= 0.06),
        "{p99}"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains('4'));
    Ok(())
}

#[test]
fn line_is_text_after_by_and_a_number_inside_an_aggregate() -> io::Result<()> {
    let expression = "count, sum(line) by line order by sum(line) desc";
    let out = pl_stat(&["--raw", expression], b"5\n7\n5\nx\n")?;
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "line\tcount\tsum(line)\n5\t2\t10\n7\t1\t7\n"
    );
    Ok(())
}

#[test]
fn lanes_give_the_same_results_as_a_serial_pass() -> io::Result<()> {
    // Over 8 MiB, so the file is cut into segments.
    let path = std::env::temp_dir().join(format!("pl-stat-raw-{}", std::process::id()));
    let mut text = String::new();
    for i in 0..1_500_000u32 {
        writeln!(text, "{}.{}", i % 9973, i % 10).map_err(io::Error::other)?;
    }
    std::fs::write(&path, text)?;
    let file = path.to_string_lossy();
    let expression = "count, sum(line), avg(line), min(line), max(line), p50(line), p99(line)";
    let serial = pl_stat(&["--raw", "-j1", expression, &file], b"")?;
    let lanes = pl_stat(&["--raw", "-j4", expression, &file], b"")?;
    std::fs::remove_file(&path)?;
    assert!(serial.status.success() && lanes.status.success());
    assert_eq!(serial.stdout, lanes.stdout);
    Ok(())
}
