//! `pl-cat`: print plain and gzip files. See `docs/plan.md`.

mod args;
mod cat;

use pipelane_tools_core::{args::lanes, input, rotation, spill, walk, EXIT_ERROR};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;

fn run() -> Result<u8, String> {
    let mut args = match args::parse(std::env::args_os().skip(1))? {
        args::Command::Cat(args) => args,
        args::Command::Help => return print(args::USAGE),
        args::Command::Version => {
            return print(concat!("pl-cat ", env!("CARGO_PKG_VERSION"), "\n"))
        }
    };
    if cfg!(windows) {
        input::expand_wildcards(&mut args.inputs);
    }
    let mut problems = Vec::new();
    if args.recursive {
        let found = walk::walk(args.inputs, args.implicit, &args.include);
        args.inputs = found.inputs;
        problems = found.problems;
    }
    if args.rotated {
        rotation::sort(&mut args.inputs);
    }
    let spill_dir = args.spill_dir.unwrap_or_else(std::env::temp_dir);
    let cat = cat::Cat {
        number: args.number,
        unordered: args.unordered,
        lanes: lanes(args.lanes),
        budget: Arc::new(spill::Budget::new(args.buffer_mem, spill_dir)),
    };
    Ok(cat.run(args.inputs, &problems))
}

fn print(text: &str) -> Result<u8, String> {
    // A closed pipe is not an error.
    let _ = io::stdout().write_all(text.as_bytes());
    Ok(0)
}

fn main() -> ExitCode {
    ExitCode::from(run().unwrap_or_else(|message| {
        let _ = writeln!(io::stderr(), "pl-cat: {message}");
        EXIT_ERROR
    }))
}
