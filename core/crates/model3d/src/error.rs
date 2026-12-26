use std::fmt;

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

/// What stops a file being read, as the sentence the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub sentence: String,
}

impl Error {
    pub fn new(kind: Kind, sentence: impl Into<String>) -> Self {
        Self { kind, sentence: sentence.into() }
    }

    pub(crate) fn damaged(sentence: impl Into<String>) -> Self {
        Self::new(Kind::Damaged, sentence)
    }

    pub(crate) fn unsupported(sentence: impl Into<String>) -> Self {
        Self::new(Kind::Unsupported, sentence)
    }

    pub(crate) fn too_large(sentence: impl Into<String>) -> Self {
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

pub type Result<T, E = Error> = std::result::Result<T, E>;
