//! `pl-grep`: search plain and gzip files. See `docs/plan.md`.

mod args;
mod context;
mod matcher;
mod search;

use pipelane_tools_core::{args::lanes, input, rotation, spill, walk, EXIT_ERROR};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;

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
    let pattern = matcher::Matcher::new(&source, args.ignore_case)
        .map_err(|e| e.to_string())?
        .inverted(args.invert)
        .only_matching(args.only_matching);
    if cfg!(windows) {
        input::expand_wildcards(&mut args.inputs);
    }
    // Name prefixes follow the arguments, not the files that are left.
    let several = args.inputs.len() > 1;
    let found = walk::walk(args.inputs, args.recursive, args.implicit, &args.filter);
    args.inputs = found.inputs;
    let problems = found.problems;
    if args.rotated {
        rotation::sort(&mut args.inputs);
    }
    let lanes = lanes(args.lanes);
    let spill_dir = args.spill_dir.unwrap_or_else(std::env::temp_dir);
    let search = search::Search {
        pattern,
        options: args.options,
        lanes,
        several,
        budget: Arc::new(spill::Budget::new(args.buffer_mem, spill_dir)),
    };
    Ok(search.run(args.inputs, args.unordered, &problems))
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
