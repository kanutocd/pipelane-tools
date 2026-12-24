//! Command line parsing.

use crate::search::{Options, Output};
use pipelane_tools_core::input::Input;
use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: pl-grep [OPTIONS] PATTERN [FILE...]

Search plain and gzip files for a regular expression (Rust `regex` syntax).
With no FILE, or when FILE is -, read standard input.

  -i                   ignore case
  -F                   PATTERN is a fixed string, not a regular expression
  -n                   print line numbers
  -c                   print the number of matching lines in each file
  -l                   print only the names of files with a match
  -m NUM               stop each file after NUM matching lines
  -q                   print nothing; exit 0 at the first match
  -h                   do not print file names
  -j, --jobs NUM       lanes to search with (default: CPUs)
      --unordered      print lines as they are found
      --rotated        search rotated logs oldest first
      --buffer-mem N   memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR  where output past that goes (default: temporary directory)
      --help           print this help
      --version        print the version

Exit status: 0 if a line matched, 1 if none did, 2 on error.
With -q, a match exits 0 even after an error.
";

pub struct Args {
    pub pattern: String,
    pub ignore_case: bool,
    pub fixed: bool,
    pub options: Options,
    pub inputs: Vec<Input>,
    pub lanes: Option<usize>,
    pub unordered: bool,
    pub rotated: bool,
    pub buffer_mem: u64,
    pub spill_dir: Option<PathBuf>,
}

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
        options: Options {
            output: Output::Lines,
            line_numbers: false,
            max_count: u64::MAX,
            no_names: false,
        },
        inputs: Vec::new(),
        lanes: None,
        unordered: false,
        rotated: false,
        buffer_mem: 64 << 20,
        spill_dir: None,
    };
    let (mut count, mut names, mut quiet) = (false, false, false);
    let mut options = true;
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
                        'i' => parsed.ignore_case = true,
                        'F' => parsed.fixed = true,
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
    parsed.pattern = pattern.ok_or("no pattern given")?;
    if parsed.inputs.is_empty() {
        parsed.inputs.push(Input::Stdin);
    }
    Ok(Command::Search(parsed))
}

/// The value of an option: what is attached to it, or the next argument.
fn value(
    name: &str,
    attached: Option<&str>,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    attached
        .map(OsString::from)
        .or_else(|| args.next())
        .ok_or_else(|| format!("{name} needs a value"))
}

fn max_count(value: &OsString) -> Result<u64, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("-m needs a number, not {value:?}"))
}

fn jobs(value: &OsString) -> Result<usize, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("-j needs a number above 0, not {value:?}"))
}

fn size(value: &OsString) -> Result<u64, String> {
    let bad = || format!("--buffer-mem needs a size such as 0, 500K or 64M, not {value:?}");
    let text = value.to_str().ok_or_else(bad)?;
    let (number, shift) = match text.as_bytes().last() {
        Some(b'K') => (&text[..text.len() - 1], 10),
        Some(b'M') => (&text[..text.len() - 1], 20),
        Some(b'G') => (&text[..text.len() - 1], 30),
        _ => (text, 0),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(1 << shift))
        .ok_or_else(bad)
}
