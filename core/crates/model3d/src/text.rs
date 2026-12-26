//! Numbers and words out of a file's bytes, never past their end: what is
//! missing is none. The text formats' reader too, line by line and without
//! making a String of each.

/// What a coordinate may be: a number, not past what single precision
/// multiplies without overflowing.
pub(crate) fn coordinate(value: f64) -> Option<f32> {
    (value.abs() < 1e15).then_some(value as f32)
}

pub(crate) fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    array(bytes, at).map(u16::from_le_bytes)
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_le_bytes)
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    array(bytes, at).map(u64::from_le_bytes)
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | 0x0B | 0x0C)
}

/// A word as a number, written as a program writes one: no `inf`, no `nan`.
pub(crate) fn number(word: &[u8]) -> Option<f64> {
    let digits = word.strip_prefix(b"-").or(word.strip_prefix(b"+")).unwrap_or(word);
    if !digits.first().is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.') {
        return None;
    }
    std::str::from_utf8(word).ok()?.parse().ok().filter(|value: &f64| value.is_finite())
}

pub(crate) fn integer(word: &[u8]) -> Option<i64> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

/// Whether `word` is `text`, letters in either case.
pub(crate) fn says(word: &[u8], text: &str) -> bool {
    word.eq_ignore_ascii_case(text.as_bytes())
}

/// A place in a text file.
#[derive(Clone)]
pub(crate) struct Text<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Text<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        // A byte order mark says nothing we don't know.
        let at = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
        Self { bytes, at }
    }

    pub fn is_at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn skip_while(&mut self, wanted: impl Fn(u8) -> bool) {
        let rest = &self.bytes[self.at..];
        self.at += rest.iter().position(|byte| !wanted(*byte)).unwrap_or(rest.len());
    }

    /// Past spaces and line ends.
    pub fn skip_whitespace(&mut self) {
        self.skip_while(|byte| is_blank(byte) || byte == b'\n');
    }

    pub fn skip_line(&mut self) {
        self.skip_while(|byte| byte != b'\n');
        self.at = (self.at + 1).min(self.bytes.len());
    }

    /// The next word on this line; none at its end.
    pub fn word(&mut self) -> Option<&'a [u8]> {
        self.skip_while(is_blank);
        let start = self.at;
        self.skip_while(|byte| byte != b'\n' && !is_blank(byte));
        (self.at > start).then(|| &self.bytes[start..self.at])
    }

    pub fn number(&mut self) -> Option<f64> {
        self.word().and_then(number)
    }

    /// Three words on this line as a place.
    pub fn point(&mut self) -> Option<[f32; 3]> {
        let mut point = [0.0; 3];
        for value in &mut point {
            *value = coordinate(self.number()?)?;
        }
        Some(point)
    }

    /// The rest of this line, trimmed. Its end stays.
    pub fn rest(&mut self) -> String {
        self.skip_while(is_blank);
        let start = self.at;
        self.skip_while(|byte| byte != b'\n');
        let line = self.bytes[start..self.at].trim_ascii_end();
        String::from_utf8_lossy(&line[..line.len().min(4096)]).into_owned()
    }

    /// The rest of this line, trimmed, and past it.
    pub fn line(&mut self) -> String {
        let line = self.rest();
        self.skip_line();
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_programs_write_them() {
        for (text, value) in
            [("1", 1.0), ("-0.5", -0.5), ("+1.5e-3", 0.0015), (".25", 0.25), ("3.", 3.0)]
        {
            assert_eq!(number(text.as_bytes()), Some(value), "{text}");
        }
        for text in ["", "-", "nan", "inf", "-inf", "1e999", "0x10", "1,5", "e5", "--1"] {
            assert_eq!(number(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn words_end_with_their_line() {
        let mut text = Text::new(b"\xEF\xBB\xBFv 1 2\r\nname of it  \n");
        assert_eq!(text.word(), Some(&b"v"[..]));
        assert_eq!((text.number(), text.number(), text.number()), (Some(1.0), Some(2.0), None));
        text.skip_line();
        assert_eq!(text.line(), "name of it");
        assert!(text.is_at_end());
        assert_eq!(text.word(), None);
    }
}
