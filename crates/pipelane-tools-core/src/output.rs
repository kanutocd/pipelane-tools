//! Standard output.

use std::io::{self, IsTerminal, Write};
use std::sync::{Mutex, PoisonError};

/// The start of a character whose end has not been written yet.
static PARTIAL: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Standard output for file contents. A Windows console rejects bytes that are
/// not UTF-8, so there they are shown as U+FFFD. Everywhere else, and for pipes
/// and files, bytes are written as they are.
pub struct Stdout {
    console: bool,
}

/// A handle on standard output.
pub fn stdout() -> Stdout {
    Stdout {
        console: cfg!(windows) && io::stdout().is_terminal(),
    }
}

impl Write for Stdout {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut out = io::stdout().lock();
        if self.console {
            let mut partial = PARTIAL.lock().unwrap_or_else(PoisonError::into_inner);
            out.write_all(utf8(&mut partial, bytes).as_bytes())?;
        } else {
            out.write_all(bytes)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

/// `partial` followed by `bytes` as text. A character cut off at the end is
/// left in `partial` for the next call.
fn utf8(partial: &mut Vec<u8>, bytes: &[u8]) -> String {
    let mut data = std::mem::take(partial);
    data.extend_from_slice(bytes);
    let mut text = String::with_capacity(data.len());
    let mut seen = 0;
    for chunk in data.utf8_chunks() {
        text.push_str(chunk.valid());
        let invalid = chunk.invalid();
        seen += chunk.valid().len() + invalid.len();
        if invalid.is_empty() {
            continue;
        }
        let cut_off = seen == data.len()
            && std::str::from_utf8(invalid).is_err_and(|e| e.error_len().is_none());
        if cut_off {
            partial.extend_from_slice(invalid);
        } else {
            text.push(char::REPLACEMENT_CHARACTER);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_bytes_are_replaced_and_split_characters_are_kept() {
        let text = "a € b".as_bytes();
        for at in 0..=text.len() {
            let mut partial = Vec::new();
            let first = utf8(&mut partial, &text[..at]);
            let second = utf8(&mut partial, &text[at..]);
            assert_eq!(first + &second, "a € b", "split at {at}");
            assert!(partial.is_empty());
        }
        assert_eq!(
            utf8(&mut Vec::new(), b"x\xff\xfey\n"),
            "x\u{fffd}\u{fffd}y\n"
        );
    }
}
