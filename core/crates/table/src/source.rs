//! Where a table's bytes are: in a file, read again each time, or in a text
//! that somebody edits. Neither is copied.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::PathBuf;

use overterm_text::Rope;

#[derive(Debug, Clone)]
pub enum Source {
    File(PathBuf),
    Text(Rope),
}

impl Source {
    /// From `at` on, in pieces of so many bytes at the most.
    pub(crate) fn from(&self, at: u64, piece: usize) -> io::Result<Pieces<'_>> {
        let from = match self {
            // Opened for each reading: one that is held keeps Windows from
            // putting another in its place.
            Self::File(path) => From::File(File::open(path)?, vec![0; piece]),
            Self::Text(text) => From::Text(text),
        };
        let mut pieces = Pieces { from, at: 0 };
        pieces.go_to(at)?;
        Ok(pieces)
    }
}

pub(crate) struct Pieces<'a> {
    from: From<'a>,
    at: u64,
}

enum From<'a> {
    File(File, Vec<u8>),
    Text(&'a Rope),
}

impl Pieces<'_> {
    pub fn go_to(&mut self, at: u64) -> io::Result<()> {
        if let From::File(file, _) = &mut self.from
            && self.at != at
        {
            file.seek(SeekFrom::Start(at))?;
        }
        self.at = at;
        Ok(())
    }

    /// The next, and where it begins. Empty at the end.
    pub fn next(&mut self) -> io::Result<(u64, &[u8])> {
        let at = self.at;
        let piece = match &mut self.from {
            From::File(file, room) => {
                let count = loop {
                    match file.read(room) {
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        read => break read?,
                    }
                };
                &room[..count]
            }
            From::Text(text) => {
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                if at >= text.len() {
                    &[]
                } else {
                    let (chunk, start) = text.chunk(at);
                    &chunk.as_bytes()[at - start..]
                }
            }
        };
        self.at += piece.len() as u64;
        Ok((at, piece))
    }
}
