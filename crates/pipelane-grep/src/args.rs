//! Command line parsing.

use crate::input::Input;
use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: pl-grep [OPTIONS] PATTERN [FILE...]

Search plain and gzip files for a regular expression (Rust `regex` syntax).
With no FILE, or when FILE is -, read standard input.

  -j, --jobs NUM       lanes to search with (default: CPUs)
      --unordered      print lines as they are found
      --rotated        search rotated logs oldest first
      --buffer-mem N   memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR  where output past that goes (default: temporary directory)
      --help           print this help
      --version        print the version
";

pub struct Args {
    pub pattern: String,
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
        inputs: Vec::new(),
        lanes: None,
        unordered: false,
        rotated: false,
        buffer_mem: 64 << 20,
        spill_dir: None,
    };
    let mut options = true;
    while let Some(arg) = args.next() {
        let bytes = arg.as_encoded_bytes();
        if options && bytes.len() > 1 && bytes[0] == b'-' {
            // Options are ASCII, so only a path value can be lost by this.
            let text = arg.to_str().ok_or_else(|| {
                format!("unknown option {arg:?}; give a non-UTF-8 value as its own argument")
            })?;
            let (name, attached) = match text.split_once('=') {
                Some((name, value)) if text.starts_with("--") => (name, Some(value)),
                _ if text.starts_with("-j") && text.len() > 2 => ("-j", Some(&text[2..])),
                _ => (text, None),
            };
            let mut value = || {
                attached
                    .map(OsString::from)
                    .or_else(|| args.next())
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match name {
                "-j" | "--jobs" => parsed.lanes = Some(jobs(&value()?)?),
                "--buffer-mem" => parsed.buffer_mem = size(&value()?)?,
                "--spill-dir" => parsed.spill_dir = Some(value()?.into()),
                "--unordered" if attached.is_none() => parsed.unordered = true,
                "--rotated" if attached.is_none() => parsed.rotated = true,
                "--help" if attached.is_none() => return Ok(Command::Help),
                "--version" if attached.is_none() => return Ok(Command::Version),
                "--" => options = false,
                _ => return Err(format!("unknown option {text}")),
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
    parsed.pattern = pattern.ok_or("no pattern given")?;
    if parsed.inputs.is_empty() {
        parsed.inputs.push(Input::Stdin);
    }
    Ok(Command::Search(parsed))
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
