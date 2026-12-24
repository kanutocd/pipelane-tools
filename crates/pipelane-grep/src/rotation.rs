//! `--rotated`: oldest first by rotation age.
//!
//! Files that are rotations of one log form a family. Families keep the order
//! in which they first appear. Inside a family, dated files come first (oldest
//! date first), then numbered files (highest number first), then the live file.

use crate::input::Input;
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

/// Where a file sorts inside its family. The variant order is the sort order.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Age {
    /// `yyyymmdd`, then any hour, time or index after it.
    Dated(u32, Vec<u64>),
    Numbered(Reverse<u64>),
    Live,
}

/// Sorts in place. The sort is stable, so equal ages keep the given order.
pub fn sort(inputs: &mut Vec<Input>) {
    let mut families: Vec<(Option<PathBuf>, Vec<u8>)> = Vec::new();
    let mut keyed: Vec<((usize, Age), Input)> = std::mem::take(inputs)
        .into_iter()
        .map(|input| {
            let (family, age) = match &input {
                Input::Stdin => ((None, Vec::new()), Age::Live),
                Input::File(path) => parse(path),
            };
            let number = families
                .iter()
                .position(|f| *f == family)
                .unwrap_or_else(|| {
                    families.push(family);
                    families.len() - 1
                });
            ((number, age), input)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    inputs.extend(keyed.into_iter().map(|(_, input)| input));
}

fn parse(path: &Path) -> ((Option<PathBuf>, Vec<u8>), Age) {
    let directory = path.parent().map(Path::to_owned);
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let name = name.strip_suffix(b".gz").unwrap_or(name);
    let (family, age) = split(name);
    ((directory, family), age)
}

/// Splits a file name, without `.gz`, into its family and age.
fn split(name: &[u8]) -> (Vec<u8>, Age) {
    // `app.log-20261224`, `app.log.2026-12-24.1`
    for at in 1..name.len() {
        if matches!(name[at], b'-' | b'.' | b'_') {
            if let Some((date, rest)) = date(&name[at + 1..]).and_then(|(d, r)| Some((d, rest(r)?)))
            {
                return (name[..at].to_vec(), Age::Dated(date, rest));
            }
        }
    }
    // `app.log.3`
    if let Some(dot) = name.iter().rposition(|&b| b == b'.') {
        if let Some(number) = number(&name[dot + 1..]) {
            if dot > 0 {
                return (name[..dot].to_vec(), Age::Numbered(Reverse(number)));
            }
        }
    }
    // `app-2026-12-24.log`
    if let Some(stem) = name.strip_suffix(b".log") {
        for at in 1..stem.len() {
            if matches!(stem[at], b'-' | b'.' | b'_') {
                if let Some((date, [])) = date(&stem[at + 1..]) {
                    return (
                        [&stem[..at], b".log"].concat(),
                        Age::Dated(date, Vec::new()),
                    );
                }
            }
        }
    }
    (name.to_vec(), Age::Live)
}

fn number(text: &[u8]) -> Option<u64> {
    if !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// Reads a leading `yyyymmdd` or `yyyy-mm-dd`.
fn date(text: &[u8]) -> Option<(u32, &[u8])> {
    let dashed = text.get(4) == Some(&b'-') && text.get(7) == Some(&b'-');
    let (month, day, length) = if dashed { (5, 8, 10) } else { (4, 6, 8) };
    let part = |from, len| number(text.get(from..from + len)?);
    let (year, month, day) = (part(0, 4)?, part(month, 2)?, part(day, 2)?);
    let valid = (1970..=9999).contains(&year) && (1..=12).contains(&month);
    if !valid || !(1..=31).contains(&day) {
        return None;
    }
    let date = u32::try_from(year * 10_000 + month * 100 + day).ok()?;
    Some((date, &text[length..]))
}

/// The numbers after a date, or `None` if something else follows it.
fn rest(text: &[u8]) -> Option<Vec<u64>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let (first, text) = text.split_first()?;
    if !matches!(first, b'-' | b'.' | b'_' | b'T') && !first.is_ascii_digit() {
        return None;
    }
    let text = if first.is_ascii_digit() {
        [&[*first][..], text].concat()
    } else {
        text.to_vec()
    };
    text.split(|b| matches!(b, b'-' | b'.' | b'_'))
        .map(number)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut inputs: Vec<Input> = names.iter().map(|n| Input::File(n.into())).collect();
        sort(&mut inputs);
        inputs
            .iter()
            .map(|i| String::from_utf8_lossy(&i.label()).into_owned())
            .collect()
    }

    fn check(oldest_first: &[&str]) {
        let mut given = oldest_first.to_vec();
        given.reverse();
        assert_eq!(sorted(&given), oldest_first);
        given.sort_unstable();
        assert_eq!(sorted(&given), oldest_first);
    }

    #[test]
    fn numbered_rotations() {
        check(&["a.log.10.gz", "a.log.2.gz", "a.log.1", "a.log"]);
    }

    #[test]
    fn dated_rotations() {
        check(&["a.log-20251231.gz", "a.log-20260101.gz", "a.log"]);
        check(&["a.log.2026-09-30", "a.log.2026-10-01", "a.log"]);
        check(&["a.log-2026122409", "a.log-2026122410", "a.log"]);
        check(&["a.log.2026-12-24.2", "a.log.2026-12-24.10", "a.log"]);
        check(&["a-2026-12-23.log.gz", "a-2026-12-24.log", "a.log"]);
    }

    #[test]
    fn families_keep_their_first_appearance_and_directories_stay_apart() {
        let given = ["b.log", "a.log", "old/b.log.1", "b.log.1", "a.log.1"];
        let want = ["b.log.1", "b.log", "a.log.1", "a.log", "old/b.log.1"];
        assert_eq!(sorted(&given), want);
    }

    #[test]
    fn other_names_are_left_in_the_given_order() {
        let names = ["z.txt", "v1.2.3-notes", "id-99999999", "a"];
        assert_eq!(sorted(&names), names);
    }
}
