//! Command line parsing.

use pipelane_tools_core::args::{jobs, value};
use pipelane_tools_core::input::Input;
use pipelane_tools_core::walk::Filter;
use std::ffi::OsString;

pub const USAGE: &str = "\
Usage: pl-stat [OPTIONS] EXPRESSION [FILE...]

Summarize the lines of plain and gzip files. With no FILE, or when FILE is -,
read standard input.

EXPRESSION is one quoted argument. Parts in [ ] are optional.

  AGGREGATE[, ...] [by FIELD[, ...]] [order by KEY [asc|desc]] [limit N]

  AGGREGATE   count, sum(f), avg(f), min(f), max(f), or p1(f) to p99(f)
  by          one row for each distinct value of the fields
  order by    sort on a KEY, which is an aggregate or a `by` field of this
              expression; ascending unless `desc`
  limit       print only the first N rows

Fields come from JSON Lines, and a.b reads a nested one. `count` alone counts
any lines. With --raw, the only field is `line`, the whole line: text after
`by`, and a number inside an aggregate.

Examples:
  pl-stat 'count' app.log
  pl-stat 'count, p95(ms) by path' requests.jsonl
  pl-stat 'count by path order by count desc limit 10' requests.jsonl
  pl-stat --raw 'count by line order by count desc' app.log
  pl-grep -o '[0-9]+$' app.log | pl-stat --raw 'count, p99(line)'

Options:
  -r, --recursive         read the files under directories; with no FILE, the current one
      --include GLOB      only read files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
      --raw               read lines as they are, in the field `line`
      --json              print JSON Lines instead of a tab-separated table
      --max-groups N      fail beyond this many groups (default: 10000)
  -j, --jobs NUM          lanes to read with (default: CPUs)
      --unordered         merge results as lanes finish
      --rotated           read rotated logs oldest first
      --help              print this help
      --version           print the version

Percentiles are within 1% of the nearest-rank value.
Exit status: 0 on success, 2 on error. Skipped lines are not an error.
";

pub struct Args {
    pub expression: String,
    pub inputs: Vec<Input>,
    pub recursive: bool,
    pub filter: Filter,
    /// The only input is a `.` that was not typed.
    pub implicit: bool,
    pub lanes: Option<usize>,
    pub unordered: bool,
    pub rotated: bool,
    pub raw: bool,
    pub json: bool,
    pub max_groups: usize,
}

pub enum Command {
    Stat(Args),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut expression = None;
    let mut parsed = Args {
        expression: String::new(),
        inputs: Vec::new(),
        recursive: false,
        filter: Filter::default(),
        implicit: false,
        lanes: None,
        unordered: false,
        rotated: false,
        raw: false,
        json: false,
        max_groups: 10_000,
    };
    let mut options = true;
    while let Some(arg) = args.next() {
        let bytes = arg.as_encoded_bytes();
        if options && bytes.len() > 1 && bytes[0] == b'-' {
            let text = arg
                .to_str()
                .ok_or_else(|| format!("unknown option {arg:?}"))?;
            let (name, attached) = match text.split_once('=') {
                Some((name, value)) if text.starts_with("--") => (name, Some(value)),
                _ if text.starts_with("-j") && text.len() > 2 => ("-j", Some(&text[2..])),
                _ => (text, None),
            };
            let mut value = || value(name, attached, &mut args);
            match name {
                "-j" | "--jobs" => parsed.lanes = Some(jobs(&value()?)?),
                "--max-groups" => parsed.max_groups = max_groups(&value()?)?,
                "-r" | "--recursive" if attached.is_none() => parsed.recursive = true,
                "--include" => parsed.filter.include(&value()?)?,
                "--exclude" => parsed.filter.exclude(&value()?)?,
                "--exclude-dir" => parsed.filter.exclude_dir(&value()?)?,
                "--raw" if attached.is_none() => parsed.raw = true,
                "--json" if attached.is_none() => parsed.json = true,
                "--unordered" if attached.is_none() => parsed.unordered = true,
                "--rotated" if attached.is_none() => parsed.rotated = true,
                "--help" if attached.is_none() => return Ok(Command::Help),
                "--version" if attached.is_none() => return Ok(Command::Version),
                "--" => options = false,
                _ => return Err(format!("unknown option {text}")),
            }
        } else if expression.is_none() {
            expression = Some(
                arg.into_string()
                    .map_err(|_| "the expression is not UTF-8".to_owned())?,
            );
        } else if arg == "-" {
            // Only the first `-` reads stdin: lanes must not share it.
            if !parsed.inputs.iter().any(|i| matches!(i, Input::Stdin)) {
                parsed.inputs.push(Input::Stdin);
            }
        } else {
            parsed.inputs.push(Input::File(arg.into()));
        }
    }
    parsed.expression = expression.ok_or("no expression given")?;
    if !parsed.recursive && parsed.filter.excludes_directories() {
        return Err("--exclude-dir needs -r".to_owned());
    }
    if parsed.inputs.is_empty() {
        parsed.implicit = parsed.recursive;
        parsed.inputs.push(if parsed.recursive {
            Input::File(".".into())
        } else {
            Input::Stdin
        });
    }
    Ok(Command::Stat(parsed))
}

fn max_groups(value: &OsString) -> Result<usize, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("--max-groups needs a number above 0, not {value:?}"))
}
