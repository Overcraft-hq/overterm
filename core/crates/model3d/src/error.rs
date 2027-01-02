use std::fmt;

use overterm_reader::plain;
use overterm_reader::wire::Damaged;

/// Why there is no model, sorted by what a person can do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The bytes don't say what the format says they should.
    Damaged,
    /// A file of something else, or a kind of this one we don't read.
    Unsupported,
    /// Past one of the [`crate::Limits`].
    TooLarge,
    /// Whole, and with nothing to draw in it.
    Nothing,
    /// The caller's [`crate::Cancel`].
    Stopped,
    /// The reader itself: it could not be started, or it was ended.
    Reader,
}

impl Kind {
    const ALL: [Self; 6] = [
        Self::Damaged,
        Self::Unsupported,
        Self::TooLarge,
        Self::Nothing,
        Self::Stopped,
        Self::Reader,
    ];

    /// For the way from the process that reads.
    pub(crate) fn number(self) -> u32 {
        self as u32
    }

    pub(crate) fn of_number(number: u32) -> Self {
        Self::ALL.get(number as usize).copied().unwrap_or(Self::Reader)
    }
}

/// The longest a sentence is, in characters.
pub(crate) const SENTENCE: usize = 400;
/// The longest a part's name is.
pub(crate) const NAME: usize = 200;

/// What stops a file being read, as the sentence the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub sentence: String,
}

impl Error {
    pub fn new(kind: Kind, sentence: impl AsRef<str>) -> Self {
        Self { kind, sentence: plain(sentence.as_ref(), SENTENCE) }
    }

    pub(crate) fn damaged(sentence: impl AsRef<str>) -> Self {
        Self::new(Kind::Damaged, sentence)
    }

    pub(crate) fn unsupported(sentence: impl AsRef<str>) -> Self {
        Self::new(Kind::Unsupported, sentence)
    }

    pub(crate) fn too_large(sentence: impl AsRef<str>) -> Self {
        Self::new(Kind::TooLarge, sentence)
    }

    pub(crate) fn stopped() -> Self {
        Self::new(Kind::Stopped, "Reading this file was stopped.")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence)
    }
}

impl std::error::Error for Error {}

/// By the process that reads, if by anybody.
impl From<Damaged> for Error {
    fn from(_: Damaged) -> Self {
        Self::new(Kind::Reader, "The 3D reader's answer couldn't be read.")
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_has_an_end() {
        assert_eq!(Error::damaged("é".repeat(5000)).sentence.chars().count(), SENTENCE);
    }
}
