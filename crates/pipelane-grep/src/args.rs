//! Command line parsing.

use crate::context::Around;
use crate::search::{Options, Output};
use pipelane_tools_core::args::{jobs, size, value};
use pipelane_tools_core::input::Input;
use pipelane_tools_core::walk::Filter;
use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: pl-grep [OPTIONS] PATTERN [FILE...]

Search plain and gzip files for a regular expression (Rust `regex` syntax).
With no FILE, or when FILE is -, read standard input.

With -F, PATTERN is plain text.
Lines are printed in the order of the files unless --unordered is given.

Examples:
  pl-grep 'status=(500|502)' app.log*
  pl-grep -r -i error logs/
  pl-grep -ho '[0-9]+ms' app.log* | pl-stat --raw 'count by line'
  pl-grep --rotated -v healthcheck access.log*

Options:
  -r, --recursive         search directories; with no FILE, the current one
      --include GLOB      only search files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
  -i                      ignore case
  -v                      select the lines that do not match
  -F                      PATTERN is a fixed string, not a regular expression
  -n                      print line numbers
  -o                      print only the matches, each on its own line
  -A NUM                  also print NUM lines after each selected line
  -B NUM                  also print NUM lines before it
  -C NUM                  both; -A and -B override it
      --no-group-separator  no -- between groups of lines
  -c                      print the number of matching lines in each file
  -l                      print only the names of files with a match
  -m NUM                  stop each file after NUM matching lines
  -q                      print nothing; exit 0 at the first match
  -h                      do not print file names
  -j, --jobs NUM          lanes to search with (default: CPUs)
      --unordered         print lines as they are found
      --rotated           search rotated logs oldest first
      --buffer-mem N      memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR     where output past that goes (default: temporary directory)
      --help              print this help
      --version           print the version

Exit status: 0 if a line was selected, 1 if none did, 2 on error.
With -q, a match exits 0 even after an error.
";

pub struct Args {
    pub pattern: String,
    pub ignore_case: bool,
    pub fixed: bool,
    pub invert: bool,
    pub only_matching: bool,
    pub options: Options,
    pub inputs: Vec<Input>,
    pub recursive: bool,
    pub filter: Filter,
    /// The only input is a `.` that was not typed.
    pub implicit: bool,
    pub lanes: Option<usize>,
    pub unordered: bool,
    pub rotated: bool,
    pub buffer_mem: u64,
    pub spill_dir: Option<PathBuf>,
}

// One is made in a run, so the size of `Search` does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Command {
    Search(Args),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut pattern = None;
    let mut parsed = Args {
        pattern: String::new(),
        ignore_case: false,
        fixed: false,
        invert: false,
        only_matching: false,
        options: Options {
            output: Output::Lines,
            line_numbers: false,
            max_count: u64::MAX,
            no_names: false,
            around: None,
        },
        inputs: Vec::new(),
        recursive: false,
        filter: Filter::default(),
        implicit: false,
        lanes: None,
        unordered: false,
        rotated: false,
        buffer_mem: 64 << 20,
        spill_dir: None,
    };
    let (mut count, mut names, mut quiet) = (false, false, false);
    let mut options = true;
    let (mut before, mut after, mut both) = (None, None, None);
    let mut separator = true;
    while let Some(arg) = args.next() {
        let bytes = arg.as_encoded_bytes();
        if options && bytes.len() > 1 && bytes[0] == b'-' {
            // Options are ASCII, so only an attached value can be lost by this.
            let text = arg.to_str().ok_or_else(|| {
                format!("unknown option {arg:?}; give a non-UTF-8 value as its own argument")
            })?;
            if text == "--" {
                options = false;
            } else if text.starts_with("--") {
                let (name, attached) = match text.split_once('=') {
                    Some((name, value)) => (name, Some(value)),
                    None => (text, None),
                };
                let mut value = || value(name, attached, &mut args);
                match name {
                    "--jobs" => parsed.lanes = Some(jobs(&value()?)?),
                    "--buffer-mem" => parsed.buffer_mem = size(&value()?)?,
                    "--spill-dir" => parsed.spill_dir = Some(value()?.into()),
                    "--recursive" if attached.is_none() => parsed.recursive = true,
                    "--include" => parsed.filter.include(&value()?)?,
                    "--exclude" => parsed.filter.exclude(&value()?)?,
                    "--exclude-dir" => parsed.filter.exclude_dir(&value()?)?,
                    "--after-context" => after = Some(lines(name, &value()?)?),
                    "--before-context" => before = Some(lines(name, &value()?)?),
                    "--context" => both = Some(lines(name, &value()?)?),
                    "--no-group-separator" if attached.is_none() => separator = false,
                    "--unordered" if attached.is_none() => parsed.unordered = true,
                    "--rotated" if attached.is_none() => parsed.rotated = true,
                    "--help" if attached.is_none() => return Ok(Command::Help),
                    "--version" if attached.is_none() => return Ok(Command::Version),
                    _ => return Err(format!("unknown option {text}")),
                }
            } else {
                // Grouped flags; one that takes a value ends the group.
                for (at, flag) in text.char_indices().skip(1) {
                    let rest = &text[at + flag.len_utf8()..];
                    let attached = (!rest.is_empty()).then_some(rest);
                    match flag {
                        'r' => parsed.recursive = true,
                        'i' => parsed.ignore_case = true,
                        'F' => parsed.fixed = true,
                        'v' => parsed.invert = true,
                        'o' => parsed.only_matching = true,
                        'n' => parsed.options.line_numbers = true,
                        'h' => parsed.options.no_names = true,
                        'c' => count = true,
                        'l' => names = true,
                        'q' => quiet = true,
                        'm' => {
                            let value = value("-m", attached, &mut args)?;
                            parsed.options.max_count = max_count(&value)?;
                            break;
                        }
                        'A' => {
                            after = Some(lines("-A", &value("-A", attached, &mut args)?)?);
                            break;
                        }
                        'B' => {
                            before = Some(lines("-B", &value("-B", attached, &mut args)?)?);
                            break;
                        }
                        'C' => {
                            both = Some(lines("-C", &value("-C", attached, &mut args)?)?);
                            break;
                        }
                        'j' => {
                            parsed.lanes = Some(jobs(&value("-j", attached, &mut args)?)?);
                            break;
                        }
                        _ => return Err(format!("unknown option -{flag}")),
                    }
                }
            }
        } else if pattern.is_none() {
            pattern = Some(
                arg.into_string()
                    .map_err(|_| "the pattern is not UTF-8".to_owned())?,
            );
        } else if arg == "-" {
            parsed.inputs.push(Input::Stdin);
        } else {
            parsed.inputs.push(Input::File(arg.into()));
        }
    }
    // As in `grep`: -q beats -l, which beats -c.
    parsed.options.output = match (quiet, names, count) {
        (true, ..) => Output::Quiet,
        (_, true, _) => Output::Names,
        (.., true) => Output::Count,
        _ => Output::Lines,
    };
    // As in `grep`, -A and -B beat -C, wherever each one is.
    if before.or(after).or(both).is_some() {
        parsed.options.around = Some(Around {
            before: before.or(both).unwrap_or(0),
            after: after.or(both).unwrap_or(0),
            separator,
        });
    }
    parsed.pattern = pattern.ok_or("no pattern given")?;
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
    Ok(Command::Search(parsed))
}

fn lines(option: &str, value: &OsString) -> Result<u64, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("{option} needs a number, not {value:?}"))
}

fn max_count(value: &OsString) -> Result<u64, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("-m needs a number, not {value:?}"))
}
