//! `pl-stat` against a serial pass written here: every value kept, sorted.

use flate2::{write::GzEncoder, Compression};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

const EXPRESSION: &str = "count, sum(ms), avg(ms), min(ms), max(ms), p1(ms), p50(ms), p95(ms), \
                          p99(ms) by http.status, path";

fn gz(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

/// Skewed values of both signs and zero, with lines to skip among them.
fn records(seed: u64, lines: usize) -> Vec<u8> {
    let mut state = seed;
    let mut next = move |below: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % below
    };
    let mut out = Vec::new();
    for _ in 0..lines {
        let ms = match next(20) {
            0 => 0.0,
            1 => -(next(5000) as f64) / 8.0,
            2 => next(10_000_000) as f64,
            _ => next(100_000) as f64 / 97.0,
        };
        let status = [200, 404, 500][next(3) as usize];
        let path = ["/a", "/b", "/long/path"][next(3) as usize];
        let line = match next(50) {
            0 => "not json".to_owned(),
            1 => format!("{{\"path\":\"{path}\",\"http\":{{\"status\":{status}}}}}"),
            2 => format!("{{\"ms\":\"12\",\"path\":\"{path}\",\"http\":{{\"status\":{status}}}}}"),
            3 => format!("{{\"ms\":{ms},\"path\":[1],\"http\":{{\"status\":{status}}}}}"),
            _ => format!("{{\"ms\":{ms},\"path\":\"{path}\",\"http\":{{\"status\":{status}}}}}"),
        };
        out.extend_from_slice(line.as_bytes());
        out.push(b'\n');
    }
    out
}

/// The values of each group, and the number of lines skipped.
fn serial(data: &[u8]) -> (BTreeMap<(u64, String), Vec<f64>>, usize) {
    let mut groups = BTreeMap::new();
    let mut skipped = 0;
    for line in data.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let record: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
        let fields = (
            record["http"]["status"].as_u64(),
            record["path"].as_str(),
            record["ms"].as_f64(),
        );
        match fields {
            (Some(status), Some(path), Some(ms)) => groups
                .entry((status, path.to_owned()))
                .or_insert_with(Vec::new)
                .push(ms),
            _ => skipped += 1,
        }
    }
    for values in groups.values_mut() {
        values.sort_by(f64::total_cmp);
    }
    (groups, skipped)
}

fn close(got: f64, want: f64, relative: f64) -> bool {
    (got - want).abs() <= want.abs() * relative
}

fn check(output: &Output, data: &[u8], label: &str) {
    let (groups, skipped) = serial(data);
    assert_eq!(output.status.code(), Some(0), "{label}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("pl-stat: skipped {skipped} lines\n"),
        "{label}"
    );
    let rows: Vec<Value> = output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).expect("a JSON row"))
        .collect();
    assert_eq!(rows.len(), groups.len(), "{label}");
    for (row, ((status, path), values)) in rows.iter().zip(&groups) {
        let number = |name: &str| row[name].as_f64().expect("a number");
        assert_eq!(row["http.status"].as_u64(), Some(*status), "{label}");
        assert_eq!(row["path"].as_str(), Some(path.as_str()), "{label}");
        assert_eq!(number("count"), values.len() as f64, "{label}");
        assert_eq!(number("min(ms)"), values[0], "{label}");
        assert_eq!(number("max(ms)"), values[values.len() - 1], "{label}");
        let sum: f64 = values.iter().sum();
        assert!(close(number("sum(ms)"), sum, 1e-11), "{label}");
        let average = sum / values.len() as f64;
        assert!(close(number("avg(ms)"), average, 1e-11), "{label}");
        for percent in [1, 50, 95, 99] {
            let rank = (percent * values.len()).div_ceil(100);
            let exact = values[rank - 1];
            let got = number(&format!("p{percent}(ms)"));
            // The promised 1%, plus rounding at a bucket's edge.
            assert!(
                close(got, exact, 0.01 + 1e-9),
                "{label}: p{percent} is {got}, exactly {exact}"
            );
        }
    }
}

fn pl_stat(dir: &Path, args: &[&str], input: Option<&[u8]>) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let input = input.unwrap_or_default().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output()?;
    let _ = writer.join();
    Ok(output)
}

#[test]
fn files_and_stdin_match_a_serial_pass() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = ["a.gz", "b.jsonl", "c.gz", "d.jsonl"];
    let mut all = Vec::new();
    for (seed, (name, lines)) in (1..).zip(files.into_iter().zip([60_000, 7_000, 100, 20_000])) {
        let data = records(seed, lines);
        let stored = if name.ends_with(".gz") {
            gz(&data)?
        } else {
            data.clone()
        };
        std::fs::write(dir.path().join(name), stored)?;
        all.extend(data);
    }
    let mut ordered = None;
    for options in [
        &["-j1"][..],
        &["-j4"],
        &["-j4", "--unordered"],
        &["--rotated"],
    ] {
        let args = [options, &["--json", EXPRESSION], &files].concat();
        let output = pl_stat(dir.path(), &args, None)?;
        check(&output, &all, &format!("{options:?}"));
        // Ordered mode prints the same bytes whatever the lanes.
        if matches!(options, ["-j1"] | ["-j4"]) {
            assert_eq!(*ordered.get_or_insert(output.stdout.clone()), output.stdout);
        }
    }
    for input in [all.clone(), gz(&all)?] {
        for options in [&["-j4"][..], &["-j4", "--unordered"]] {
            let args = [options, &["--json", EXPRESSION]].concat();
            let output = pl_stat(dir.path(), &args, Some(&input))?;
            check(&output, &all, &format!("stdin {options:?}"));
        }
    }
    Ok(())
}

fn text(output: &Output) -> (String, String, Option<i32>) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code(),
    )
}

fn run(args: &[&str], input: &str) -> io::Result<(String, String, Option<i32>)> {
    let dir = tempfile::tempdir()?;
    Ok(text(&pl_stat(dir.path(), args, Some(input.as_bytes()))?))
}

#[test]
fn count_alone_counts_any_lines() -> io::Result<()> {
    let got = run(&["count"], "text\n\n{\"a\":1}\nno newline")?;
    assert_eq!(got, ("count\n4\n".into(), String::new(), Some(0)));
    assert_eq!(run(&["count"], "")?.0, "count\n0\n");
    Ok(())
}

#[test]
fn tables_and_json_rows() -> io::Result<()> {
    let input = "{\"k\":\"b\\tc\",\"v\":2}\n{\"k\":null,\"v\":1.5}\n{\"k\":10,\"v\":-1}\n\
                 {\"k\":9,\"v\":4}\n{\"k\":true,\"v\":0}\n{\"k\":9.0,\"v\":6}\n";
    let (table, errors, status) = run(&["count, sum(v), avg(v) by k"], input)?;
    assert_eq!(
        table,
        "k\tcount\tsum(v)\tavg(v)\n\
         null\t1\t1.5\t1.5\n\
         true\t1\t0\t0\n\
         9\t2\t10\t5\n\
         10\t1\t-1\t-1\n\
         b\\tc\t1\t2\t2\n"
    );
    assert_eq!((errors.as_str(), status), ("", Some(0)));
    let rows = run(&["--json", "max(v) by k"], input)?.0;
    assert!(rows.starts_with("{\"k\":null,\"max(v)\":1.5}\n{\"k\":true,"));
    assert!(rows.ends_with("{\"k\":\"b\\tc\",\"max(v)\":2}\n"));
    Ok(())
}

#[test]
fn no_values_give_nulls_and_no_groups_give_a_header() -> io::Result<()> {
    let got = run(&["count, sum(v), min(v), p50(v)"], "")?.0;
    assert_eq!(got, "count\tsum(v)\tmin(v)\tp50(v)\n0\t0\tnull\tnull\n");
    assert_eq!(run(&["count by k"], "")?.0, "k\tcount\n");
    Ok(())
}

#[test]
fn too_many_groups_is_an_error_with_no_table() -> io::Result<()> {
    let keys: Vec<String> = (0..100).map(|i| format!("{{\"k\":{i}}}\n")).collect();
    let input = keys.concat();
    let (out, errors, status) = run(&["--max-groups", "99", "count by k"], &input)?;
    assert_eq!((out.as_str(), status), ("", Some(2)));
    assert!(errors.contains("--max-groups"), "{errors}");
    assert_eq!(run(&["--max-groups=100", "count by k"], &input)?.2, Some(0));
    Ok(())
}

/// The limit has to be reported without waiting for stdin to close.
#[test]
fn too_many_groups_ends_a_live_run() -> io::Result<()> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pl-stat"))
        .args(["--max-groups", "1", "count by k"])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(b"{\"k\":1}\n{\"k\":2}\n")?;
    let start = std::time::Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed().as_secs() > 20 {
            child.kill()?;
            panic!("still waiting for stdin");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(child.wait()?.code(), Some(2));
    drop(stdin);
    Ok(())
}

#[test]
fn a_bad_file_is_reported_and_the_rest_are_counted() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("f"), "one\ntwo\n")?;
    let got = text(&pl_stat(dir.path(), &["count", "f", "nope", "f"], None)?);
    assert_eq!((got.0.as_str(), got.2), ("count\n4\n", Some(2)));
    assert!(got.1.starts_with("pl-stat: nope: "), "{}", got.1);
    Ok(())
}

#[test]
fn a_bad_expression_or_option_is_a_usage_error() -> io::Result<()> {
    for args in [
        &[][..],
        &[""],
        &["total"],
        &["count(a)"],
        &["sum"],
        &["sum()"],
        &["p0(a)"],
        &["p100(a)"],
        &["count by"],
        &["count,"],
        &["count count"],
        &["count, count"],
        &["count by count"],
        &["--max-groups", "0", "count"],
        &["-n", "count"],
    ] {
        let (out, errors, status) = run(args, "")?;
        assert_eq!((out.as_str(), status), ("", Some(2)), "{args:?}");
        assert!(errors.starts_with("pl-stat: "), "{args:?}: {errors}");
    }
    Ok(())
}
