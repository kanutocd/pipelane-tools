//! Option values that the tools share.

use std::ffi::OsString;

/// More lanes than this only cost threads.
pub const MAX_LANES: usize = 256;

/// The value of an option: what is attached to it, or the next argument.
pub fn value(
    name: &str,
    attached: Option<&str>,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    attached
        .map(OsString::from)
        .or_else(|| args.next())
        .ok_or_else(|| format!("{name} needs a value"))
}

/// The value of `-j`.
pub fn jobs(value: &OsString) -> Result<usize, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("-j needs a number above 0, not {value:?}"))
}

/// The value of `--buffer-mem`, in bytes.
pub fn size(value: &OsString) -> Result<u64, String> {
    let bad = || format!("--buffer-mem needs a size such as 0, 500K or 64M, not {value:?}");
    let text = value.to_str().ok_or_else(bad)?;
    let (number, shift) = match text.as_bytes().last() {
        Some(b'K') => (&text[..text.len() - 1], 10),
        Some(b'M') => (&text[..text.len() - 1], 20),
        Some(b'G') => (&text[..text.len() - 1], 30),
        _ => (text, 0),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(1 << shift))
        .ok_or_else(bad)
}

/// The lanes to use: what was asked for, or one per CPU.
pub fn lanes(requested: Option<usize>) -> usize {
    requested
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .min(MAX_LANES)
}
