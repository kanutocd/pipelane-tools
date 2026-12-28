//! `order by` and `limit`.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

const INPUT: &[u8] = b"{\"k\":\"b\",\"n\":2}\n{\"k\":\"a\",\"n\":2}\n{\"k\":\"c\",\"n\":10}\n{\"k\":\"c\",\"n\":10}\n";

fn pl_stat(args: &[&str]) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A refused expression closes the pipe before this is read.
        let _ = stdin.write_all(INPUT);
    }
    child.wait_with_output()
}

/// The groups in the order printed.
fn groups(expression: &str) -> io::Result<String> {
    let out = pl_stat(&[expression])?;
    assert!(out.status.success(), "{expression}");
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .skip(1)
        .filter_map(|line| line.split('\t').next())
        .collect())
}

#[test]
fn rows_are_sorted_with_ties_in_group_order() -> io::Result<()> {
    for (expression, expected) in [
        ("count by k", "abc"),
        ("count by k order by count", "abc"),
        ("count by k order by count desc", "cab"),
        ("count by k order by k desc", "cba"),
        ("sum(n) by k order by sum(n) asc", "abc"),
        ("sum(n) by k order by sum( n ) desc", "cab"),
        ("count by k limit 2", "ab"),
        ("count by k order by count desc limit 1", "c"),
        ("count by k limit 0", ""),
        ("count by k limit 9", "abc"),
    ] {
        assert_eq!(groups(expression)?, expected, "{expression}");
    }
    Ok(())
}

#[test]
fn the_group_limit_counts_groups_that_limit_leaves_out() -> io::Result<()> {
    let out = pl_stat(&["--max-groups", "2", "count by k limit 1"])?;
    assert_eq!(out.status.code(), Some(2));
    Ok(())
}

#[test]
fn bad_clauses_are_refused() -> io::Result<()> {
    for expression in [
        "count order",
        "count by k order by",
        "count by k order by n",
        "sum(n) order by count",
        "count by k desc",
        "count limit",
        "count limit -1",
        "count limit 1 order by count",
        "count by k order by count, k",
    ] {
        let out = pl_stat(&[expression])?;
        assert_eq!(out.status.code(), Some(2), "{expression}");
        assert!(out.stdout.is_empty(), "{expression}");
    }
    Ok(())
}
