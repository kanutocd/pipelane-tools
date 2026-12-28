//! Command line parsing.

use pipelane_tools_core::args::{jobs, size, value};
use pipelane_tools_core::input::Input;
use pipelane_tools_core::walk::Filter;
use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: pl-cat [OPTIONS] [FILE...]

Print plain and gzip files, decompressed. With no FILE, or when FILE is -,
read standard input.

Files are decompressed in parallel and printed in the order given, unless
--unordered is given. Gzip is detected by content, not by name.

Examples:
  pl-cat app.log*
  pl-cat --rotated -n access.log*
  pl-cat -r --include '*.log*' logs/

Options:
  -r, --recursive         print the files under directories; with no FILE, the current one
      --include GLOB      only print files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
  -n                      number the output lines
  -j, --jobs NUM          lanes to read with (default: CPUs)
      --unordered         print lines as they are read
      --rotated           print rotated logs oldest first
      --buffer-mem N      memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR     where output past that goes (default: temporary directory)
      --help              print this help
      --version           print the version

Exit status: 0 on success, 2 on error.
";

pub struct Args {
    pub inputs: Vec<Input>,
    pub recursive: bool,
    pub filter: Filter,
    /// The only input is a `.` that was not typed.
    pub implicit: bool,
    pub number: bool,
    pub lanes: Option<usize>,
    pub unordered: bool,
    pub rotated: bool,
    pub buffer_mem: u64,
    pub spill_dir: Option<PathBuf>,
}

pub enum Command {
    Cat(Args),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut parsed = Args {
        inputs: Vec::new(),
        recursive: false,
        filter: Filter::default(),
        implicit: false,
        number: false,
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
                        'n' => parsed.number = true,
                        'j' => {
                            parsed.lanes = Some(jobs(&value("-j", attached, &mut args)?)?);
                            break;
                        }
                        _ => return Err(format!("unknown option -{flag}")),
                    }
                }
            }
        } else if arg == "-" {
            parsed.inputs.push(Input::Stdin);
        } else {
            parsed.inputs.push(Input::File(arg.into()));
        }
    }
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
    Ok(Command::Cat(parsed))
}
