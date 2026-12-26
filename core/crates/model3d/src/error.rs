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

/// `text`, some of it out of a file, as it is safe to show: of one line, at
/// most `most` characters, and with nothing in it that turns the text around
/// it the other way.
pub(crate) fn plain(text: &str, most: usize) -> String {
    let shown =
        |letter: &char| !matches!(letter, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let mut letters = text.chars().filter(shown);
    let mut plain: String = letters
        .by_ref()
        .take(most)
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    if letters.next().is_some() {
        plain.pop();
        plain.push('…');
    }
    plain
}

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

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_own_words_are_made_plain() {
        assert_eq!(plain("a\nb\u{202E}c", 10), "a bc");
        assert_eq!(plain("abcd", 4), "abcd");
        assert_eq!(plain("abcde", 4), "abc…");
        assert_eq!(Error::damaged("é".repeat(5000)).sentence.chars().count(), SENTENCE);
    }
}
