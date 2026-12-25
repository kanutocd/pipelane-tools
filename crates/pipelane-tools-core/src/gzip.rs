//! Reading a file of gzip members.

use flate2::bufread::GzDecoder;
use std::io::{self, BufRead, Read};

/// Every member of a gzip stream in turn, like `flate2`'s `MultiGzDecoder`,
/// except that zero padding after the last one is accepted, as `gzip` does.
pub(crate) struct Members<R: BufRead> {
    state: State<R>,
}

enum State<R: BufRead> {
    Member(Box<GzDecoder<R>>),
    Done,
}

impl<R: BufRead> Members<R> {
    pub(crate) fn new(reader: R) -> Self {
        Self {
            state: State::Member(Box::new(GzDecoder::new(reader))),
        }
    }
}

/// Reads past zeros to the end, or fails if anything else follows.
fn padding(reader: &mut impl BufRead) -> io::Result<()> {
    loop {
        let data = match reader.fill_buf() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            data => data?,
        };
        if data.is_empty() {
            return Ok(());
        }
        if data.iter().any(|&b| b != 0) {
            return Err(trailing());
        }
        let length = data.len();
        reader.consume(length);
    }
}

fn trailing() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "trailing data after the gzip stream",
    )
}

impl<R: BufRead> Read for Members<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            let State::Member(member) = &mut self.state else {
                return Ok(0);
            };
            let read = member.read(out)?;
            if read > 0 || out.is_empty() {
                return Ok(read);
            }
            // The member has ended. See what follows it.
            let next = loop {
                match member.get_mut().fill_buf() {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    data => break data?.first().copied(),
                }
            };
            let State::Member(member) = std::mem::replace(&mut self.state, State::Done) else {
                return Ok(0);
            };
            let mut reader = member.into_inner();
            match next {
                None => {}
                Some(0) => padding(&mut reader)?,
                Some(0x1f) => self.state = State::Member(Box::new(GzDecoder::new(reader))),
                Some(_) => return Err(trailing()),
            }
        }
    }
}
