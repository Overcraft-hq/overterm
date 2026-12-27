//! A stream's bytes as lines: a log followed, a watch's events.

/// The longest line kept whole; past it a line is handed over cut, and the
/// rest of it passed over, so a stream with no newline can't fill memory.
pub const LONGEST: usize = 1 << 20;

/// Splits chunks into lines, each without its `\n` (and a `\r` before it).
#[derive(Debug, Default)]
pub struct Lines {
    pending: Vec<u8>,
    /// The line being passed over, once it was cut.
    skipping: bool,
}

/// One line, and whether it was cut at [`LONGEST`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub cut: bool,
}

impl Lines {
    pub fn new() -> Lines {
        Lines::default()
    }

    /// The lines `chunk` ends.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Line> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while let Some(at) = rest.iter().position(|byte| *byte == b'\n') {
            if self.skipping {
                self.skipping = false;
            } else {
                self.pending.extend_from_slice(&rest[..at]);
                out.push(self.take(false));
            }
            rest = &rest[at + 1..];
        }
        if !self.skipping {
            self.pending.extend_from_slice(rest);
            if self.pending.len() > LONGEST {
                self.pending.truncate(LONGEST);
                out.push(self.take(true));
                self.skipping = true;
            }
        }
        out
    }

    /// What is left at the stream's end, if anything.
    pub fn finish(&mut self) -> Option<Line> {
        let skipped = std::mem::take(&mut self.skipping);
        (!self.pending.is_empty() && !skipped).then(|| self.take(false))
    }

    fn take(&mut self, cut: bool) -> Line {
        let mut bytes = std::mem::take(&mut self.pending);
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        Line { text: String::from_utf8_lossy(&bytes).into_owned(), cut }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: Vec<Line>) -> Vec<String> {
        lines.into_iter().map(|line| line.text).collect()
    }

    #[test]
    fn lines_across_chunks_and_their_ends() {
        let mut lines = Lines::new();
        assert_eq!(texts(lines.push(b"a\nb")), ["a"]);
        assert_eq!(texts(lines.push(b"c\r\n\nd")), ["bc", ""]);
        assert_eq!(lines.finish().map(|line| line.text), Some("d".to_owned()));
        assert_eq!(lines.finish(), None);
    }

    #[test]
    fn a_line_without_end_is_cut_and_the_rest_of_it_passed_over() {
        let mut lines = Lines::new();
        let long = vec![b'x'; LONGEST + 10];
        let first = lines.push(&long);
        assert_eq!(first.len(), 1);
        assert!(first[0].cut && first[0].text.len() == LONGEST);
        assert!(lines.push(&vec![b'y'; 1 << 20]).is_empty(), "still the same line");
        assert_eq!(texts(lines.push(b"\nnext\n")), ["next"]);
    }

    #[test]
    fn what_isnt_utf8_is_still_a_line() {
        let mut lines = Lines::new();
        assert_eq!(texts(lines.push(b"caf\xC3\n\xFFx\n")), ["caf\u{FFFD}", "\u{FFFD}x"]);
    }
}
