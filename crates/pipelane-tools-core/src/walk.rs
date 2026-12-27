//! `-r`: replaces directory arguments with the files under them.

use crate::input::Input;
use glob::{MatchOptions, Pattern};
use same_file::Handle;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// The names `--include` allows. With none, every name is allowed.
#[derive(Default)]
pub struct Include(Vec<Pattern>);

impl Include {
    /// Adds a glob for file names: `*`, `?` and `[...]`.
    pub fn add(&mut self, glob: &OsStr) -> Result<(), String> {
        let text = glob
            .to_str()
            .ok_or_else(|| format!("--include {glob:?} is not UTF-8"))?;
        let pattern = Pattern::new(text).map_err(|e| format!("--include {text:?}: {}", e.msg))?;
        self.0.push(pattern);
        Ok(())
    }

    /// Whether no glob was given.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn allows(&self, name: &OsStr) -> bool {
        // Windows file names differ in more than case.
        let options = MatchOptions {
            case_sensitive: !cfg!(windows),
            ..MatchOptions::default()
        };
        let name = name.to_string_lossy();
        self.is_empty() || self.0.iter().any(|p| p.matches_with(&name, options))
    }
}

/// What the walk found.
pub struct Walk {
    /// The arguments in order, each directory replaced by its files by path.
    pub inputs: Vec<Input>,
    /// Paths that could not be searched. The run goes on without them.
    pub problems: Vec<String>,
}

/// Lists every regular file under each directory argument. Links met on the way
/// are not followed; a link that is itself an argument is. Other arguments are
/// left as they are. With `implicit`, the arguments are a `.` that nobody
/// typed, and it is left out of the paths. Only files that `include` allows are
/// listed; arguments that are not directories are not filtered.
///
/// A file that is also standard output is not listed: reading it while writing
/// to it might never end.
pub fn walk(inputs: Vec<Input>, implicit: bool, include: &Include) -> Walk {
    let output = Handle::stdout()
        .ok()
        .filter(|out| out.as_file().metadata().is_ok_and(|m| m.is_file()));
    let mut found = Walk {
        inputs: Vec::new(),
        problems: Vec::new(),
    };
    for input in inputs {
        let root = match input {
            Input::File(path) if path.is_dir() => path,
            other => {
                found.inputs.push(other);
                continue;
            }
        };
        for entry in WalkDir::new(&root).min_depth(1).sort_by_file_name() {
            match entry {
                Ok(entry) if entry.file_type().is_file() && include.allows(entry.file_name()) => {
                    let is_output = output.as_ref().is_some_and(|out| same(&entry, out));
                    let path = shown(entry.into_path(), implicit);
                    if is_output {
                        let name = path.display();
                        let problem = format!("{name}: input file is also the output");
                        found.problems.push(problem);
                    } else {
                        found.inputs.push(Input::Walked(path));
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    let path = error.path().unwrap_or(Path::new("?")).to_owned();
                    let name = shown(path, implicit);
                    let cause = error
                        .io_error()
                        .map_or_else(|| error.to_string(), ToString::to_string);
                    found.problems.push(format!("{}: {cause}", name.display()));
                }
            }
        }
    }
    found
}

fn shown(path: PathBuf, implicit: bool) -> PathBuf {
    match path.strip_prefix(".") {
        Ok(short) if implicit => short.to_owned(),
        _ => path,
    }
}

#[cfg(unix)]
fn same(entry: &walkdir::DirEntry, output: &Handle) -> bool {
    use std::os::unix::fs::MetadataExt;
    entry
        .metadata()
        .is_ok_and(|m| m.dev() == output.dev() && m.ino() == output.ino())
}

#[cfg(not(unix))]
fn same(entry: &walkdir::DirEntry, output: &Handle) -> bool {
    Handle::from_path(entry.path()).is_ok_and(|file| file == *output)
}
