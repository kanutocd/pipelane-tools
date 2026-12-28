//! `pl-stat`: summarize lines or JSON Lines. See `docs/plan.md`.

mod args;
mod expr;
mod output;
mod sketch;
mod stat;
mod summary;

use pipelane_tools_core::{args::lanes, input, rotation, walk, EXIT_ERROR};
use stat::report;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;

fn run() -> Result<u8, String> {
    let mut args = match args::parse(std::env::args_os().skip(1))? {
        args::Command::Stat(args) => args,
        args::Command::Help => return Ok(print(|out| out.write_all(args::USAGE.as_bytes()))),
        args::Command::Version => {
            return Ok(print(|out| {
                writeln!(out, "pl-stat {}", env!("CARGO_PKG_VERSION"))
            }))
        }
    };
    let mut expression = expr::parse(&args.expression)?;
    if args.raw {
        expression = expression.into_raw()?;
    }
    let expression = Arc::new(expression);
    if cfg!(windows) {
        input::expand_wildcards(&mut args.inputs);
    }
    let mut unsearched = false;
    let found = walk::walk(args.inputs, args.recursive, args.implicit, &args.filter);
    args.inputs = found.inputs;
    for problem in &found.problems {
        report(problem);
        unsearched = true;
    }
    if args.rotated {
        rotation::sort(&mut args.inputs);
    }
    let stat = stat::Stat {
        expression: Arc::clone(&expression),
        max_groups: args.max_groups,
    };
    let (mut summary, failed) = stat.run(args.inputs, lanes(args.lanes), args.unordered);
    summary.finish(&expression);
    if summary.skipped > 0 {
        report(&format!("skipped {} lines", summary.skipped));
    }
    let written = print(|out| output::write(out, &expression, &summary, args.json));
    Ok(if failed || unsearched {
        EXIT_ERROR
    } else {
        written
    })
}

/// Writes to stdout and returns the exit status. A closed pipe is not an error.
fn print(write: impl FnOnce(&mut io::BufWriter<io::StdoutLock<'_>>) -> io::Result<()>) -> u8 {
    let mut out = io::BufWriter::new(io::stdout().lock());
    match write(&mut out).and_then(|()| out.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            report(&error.to_string());
            EXIT_ERROR
        }
        _ => 0,
    }
}

fn main() -> ExitCode {
    ExitCode::from(run().unwrap_or_else(|message| {
        report(&message);
        EXIT_ERROR
    }))
}
