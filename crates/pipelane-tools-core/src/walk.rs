//! `-r`: replaces directory arguments with the files under them.

use crate::input::Input;
use same_file::Handle;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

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
/// typed, and it is left out of the paths.
///
/// A file that is also standard output is not listed: reading it while writing
/// to it might never end.
pub fn walk(inputs: Vec<Input>, implicit: bool) -> Walk {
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
                Ok(entry) if entry.file_type().is_file() => {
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
