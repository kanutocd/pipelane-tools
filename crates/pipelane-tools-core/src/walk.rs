//! `-r` and the name filters: which files a run reads.

use crate::input::Input;
use glob::{MatchOptions, Pattern};
use same_file::Handle;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// The names `--include`, `--exclude` and `--exclude-dir` leave to read.
#[derive(Default)]
pub struct Filter {
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
    exclude_dir: Vec<Pattern>,
}

impl Filter {
    /// Adds a glob for the names of files to read: `*`, `?` and `[...]`.
    pub fn include(&mut self, glob: &OsStr) -> Result<(), String> {
        self.include.push(pattern("--include", glob)?);
        Ok(())
    }

    /// Adds a glob for the names of files to leave out. It wins over
    /// `--include`.
    pub fn exclude(&mut self, glob: &OsStr) -> Result<(), String> {
        self.exclude.push(pattern("--exclude", glob)?);
        Ok(())
    }

    /// Adds a glob for the names of directories not to enter. As in `grep`,
    /// slashes at its end are ignored.
    pub fn exclude_dir(&mut self, glob: &OsStr) -> Result<(), String> {
        let glob = glob.to_str().map_or(glob, |g| {
            OsStr::new(g.trim_end_matches(std::path::is_separator))
        });
        self.exclude_dir.push(pattern("--exclude-dir", glob)?);
        Ok(())
    }

    /// Whether `--exclude-dir` was given, which only a walk can follow.
    pub fn excludes_directories(&self) -> bool {
        !self.exclude_dir.is_empty()
    }

    fn filters_files(&self) -> bool {
        !self.include.is_empty() || !self.exclude.is_empty()
    }

    fn allows_file(&self, name: &OsStr) -> bool {
        (self.include.is_empty() || matches(&self.include, name)) && !matches(&self.exclude, name)
    }

    /// A path with no file name, such as `.`, is never excluded.
    fn allows_directory(&self, path: &Path) -> bool {
        path.file_name()
            .is_none_or(|name| !matches(&self.exclude_dir, name))
    }
}

fn pattern(option: &str, glob: &OsStr) -> Result<Pattern, String> {
    let text = glob
        .to_str()
        .ok_or_else(|| format!("{option} {glob:?} is not UTF-8"))?;
    Pattern::new(text).map_err(|e| format!("{option} {text:?}: {}", e.msg))
}

fn matches(patterns: &[Pattern], name: &OsStr) -> bool {
    // Windows file names differ in more than case.
    let options = MatchOptions {
        case_sensitive: !cfg!(windows),
        ..MatchOptions::default()
    };
    let name = name.to_string_lossy();
    patterns.iter().any(|p| p.matches_with(&name, options))
}

/// What the walk found.
pub struct Walk {
    /// The arguments in order, each directory replaced by its files by path.
    pub inputs: Vec<Input>,
    /// Paths that could not be searched. The run goes on without them.
    pub problems: Vec<String>,
}

/// Gives the files that a run reads. Stdin is always kept.
///
/// A file argument is dropped, whether or not it exists, if `filter` leaves its
/// name out. With `recursive`, each directory argument is replaced by the
/// regular files under it that `filter` allows. Links met on the way are not
/// followed; a link that is itself an argument is. With `implicit`, the
/// arguments are a `.` that nobody typed, and it is left out of the paths.
///
/// A walked file that is also standard output is not listed: reading it while
/// writing to it might never end.
pub fn walk(inputs: Vec<Input>, recursive: bool, implicit: bool, filter: &Filter) -> Walk {
    // Without either, no argument needs to be looked at.
    if !recursive && !filter.filters_files() {
        return Walk {
            inputs,
            problems: Vec::new(),
        };
    }
    let output = Handle::stdout()
        .ok()
        .filter(|out| out.as_file().metadata().is_ok_and(|m| m.is_file()));
    let mut found = Walk {
        inputs: Vec::new(),
        problems: Vec::new(),
    };
    for input in inputs {
        let root = match input {
            Input::File(path) if recursive && path.is_dir() => path,
            Input::File(path) => {
                // A directory is not a file that was filtered out: without
                // `-r` it is still reported.
                let allowed = path.file_name().is_none_or(|name| filter.allows_file(name));
                if allowed || path.is_dir() {
                    found.inputs.push(Input::File(path));
                }
                continue;
            }
            other => {
                found.inputs.push(other);
                continue;
            }
        };
        if !filter.allows_directory(&root) {
            continue;
        }
        let entries = WalkDir::new(&root)
            .min_depth(1)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !e.file_type().is_dir() || filter.allows_directory(e.path()));
        for entry in entries {
            match entry {
                Ok(entry)
                    if entry.file_type().is_file() && filter.allows_file(entry.file_name()) =>
                {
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
