//! `pl-grep`: search plain and gzip files. See `docs/plan.md`.

mod args;
mod input;
mod rotation;
mod search;
mod spill;

use pipelane_tools_core::EXIT_ERROR;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;

/// More lanes than this only cost threads.
const MAX_LANES: usize = 256;

fn run() -> Result<u8, String> {
    let mut args = match args::parse(std::env::args_os().skip(1))? {
        args::Command::Search(args) => args,
        args::Command::Help => return print(args::USAGE),
        args::Command::Version => {
            return print(concat!("pl-grep ", env!("CARGO_PKG_VERSION"), "\n"))
        }
    };
    let source = if args.fixed {
        regex::escape(&args.pattern)
    } else {
        args.pattern
    };
    let pattern = regex::bytes::RegexBuilder::new(&source)
        .case_insensitive(args.ignore_case)
        .build()
        .map_err(|e| e.to_string())?;
    if args.rotated {
        rotation::sort(&mut args.inputs);
    }
    let lanes = args
        .lanes
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .min(MAX_LANES);
    let spill_dir = args.spill_dir.unwrap_or_else(std::env::temp_dir);
    let search = search::Search {
        pattern,
        options: args.options,
        lanes,
        budget: Arc::new(spill::Budget::new(args.buffer_mem, spill_dir)),
    };
    Ok(search.run(args.inputs, args.unordered))
}

fn print(text: &str) -> Result<u8, String> {
    // A closed pipe is not an error.
    let _ = io::stdout().write_all(text.as_bytes());
    Ok(0)
}

fn main() -> ExitCode {
    ExitCode::from(run().unwrap_or_else(|message| {
        let _ = writeln!(io::stderr(), "pl-grep: {message}");
        EXIT_ERROR
    }))
}
