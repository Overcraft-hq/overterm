//! A kubeconfig's credentials overwritten in the bytes they were read into,
//! before anything reads YAML out of them.
//!
//! Each letter of one becomes an `x`, so the text keeps its lines, columns and
//! quotes: it is the same document with another token in it, and still says that
//! there is one. A comment goes the same way, since people keep old tokens in
//! them.
//!
//! This finds keys as YAML writes them, in lines, in brackets and in quotes. The
//! tests hold it to the parser that reads the text after it: what that takes for
//! a credential's value was overwritten here.

/// The keys whose whole value goes, a list or more keys below it too.
const SECRET: &[&str] = &[
    "client-key-data",
    "token",
    "password",
    // An `auth-provider`'s: its tokens and its client's secret.
    "config",
    "id-token",
    "refresh-token",
    "access-token",
    "client-secret",
    // An `exec`'s variable: `AWS_SECRET_ACCESS_KEY` may be one.
    "value",
    // It may name a user and a password.
    "proxy-url",
];

/// Overwrites every credential in `text`, a kubeconfig in YAML or JSON.
pub(super) fn credentials(text: &mut [u8]) {
    // Three bytes say that it is UTF-8. The parser passes over them too.
    let start = if text.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let mut scanner = Scanner {
        text,
        at: start,
        line: start,
        brackets: 0,
        parent: None,
        entry: None,
        follows_option: false,
        is_hidden: false,
    };
    while scanner.byte().is_some() {
        scanner.step();
    }
}

struct Scanner<'a> {
    text: &'a mut [u8],
    at: usize,
    /// Where the line begins that `at` is in.
    line: usize,
    /// How many brackets are open: in them, lines and columns mean nothing.
    brackets: usize,
    /// The column of the key or dash that what comes next belongs to. A text goes
    /// on in the lines that are further in than this.
    parent: Option<usize>,
    /// Where an entry begins whose key has an anchor or a tag before it.
    entry: Option<usize>,
    /// Whether the text before was `--name`, whose value may come next.
    follows_option: bool,
    /// Whether all that is passed over goes, as part of a credential.
    is_hidden: bool,
}

impl Scanner<'_> {
    fn byte(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn column(&self) -> usize {
        self.at - self.line
    }

    fn advance(&mut self) {
        if matches!(self.byte(), Some(b'\n' | b'\r')) {
            self.line = self.at + 1;
        }
        self.at += 1;
    }

    fn overwrite(&mut self, from: usize, to: usize) {
        for byte in &mut self.text[from..to] {
            if !matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                *byte = b'x';
            }
        }
    }

    /// Whether the sign at `at` stands alone, as a dash before an item does.
    fn is_alone(&self, at: usize) -> bool {
        match self.text.get(at + 1) {
            None | Some(b' ' | b'\t' | b'\n' | b'\r') => true,
            Some(next) => self.brackets > 0 && is_bracket_or_comma(*next),
        }
    }

    /// Whether a line at `at` begins or ends a document: `---`, `...`.
    fn is_marker(&self, at: usize) -> bool {
        matches!(self.text.get(at..at + 3), Some(b"---" | b"..."))
            && self.text.get(at + 3).is_none_or(u8::is_ascii_whitespace)
    }

    /// One token, whatever it is.
    fn step(&mut self) {
        let Some(byte) = self.byte() else { return };
        if self.at == self.line && self.is_marker(self.at) {
            (0..3).for_each(|_| self.advance());
            return;
        }
        match byte {
            b'\n' | b'\r' => {
                self.entry = None;
                self.advance();
            }
            b' ' | b'\t' => self.advance(),
            b'#' => self.comment(),
            b'{' | b'[' => {
                self.brackets += 1;
                self.advance();
            }
            b'}' | b']' => {
                self.brackets = self.brackets.saturating_sub(1);
                self.advance();
            }
            b',' if self.brackets > 0 => self.advance(),
            b'-' if self.is_alone(self.at) => {
                (self.parent, self.entry) = (Some(self.column()), None);
                self.advance();
            }
            // An entry written `? key` and `: value`. Nobody's kubeconfig has
            // one, and its key may be anything: all of it goes.
            b'?' | b':' if self.is_alone(self.at) => {
                let column = self.column();
                self.parent = Some(column);
                self.advance();
                // Not in one another: a file may be nothing but these.
                if !self.is_hidden {
                    self.hide(column);
                }
            }
            b'&' | b'*' | b'!' => {
                self.entry.get_or_insert(self.at - self.line);
                while let Some(byte) = self.byte() {
                    let is_over = matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
                        || self.brackets > 0 && is_bracket_or_comma(byte);
                    if is_over {
                        break;
                    }
                    self.advance();
                }
            }
            b'|' | b'>' if self.brackets == 0 => self.block(),
            _ => self.scalar(),
        }
    }

    /// To the end of the line. Only where a `#` begins one: in a plain text it is
    /// a letter like any other.
    fn comment(&mut self) {
        let from = self.at + 1;
        self.pass_line();
        self.overwrite(from, self.at);
    }

    fn pass_line(&mut self) {
        while self.byte().is_some_and(|byte| !matches!(byte, b'\n' | b'\r')) {
            self.advance();
        }
    }

    /// A text after `|` or `>`: every line that is further in than its key.
    fn block(&mut self) {
        // A tag before it was the text's own: what comes after begins elsewhere.
        self.entry = None;
        self.pass_line();
        while self.byte().is_some() {
            self.advance();
            let from = self.at;
            let mut end = from;
            while self.text.get(end) == Some(&b' ') {
                end += 1;
            }
            let is_empty = matches!(self.text.get(end), None | Some(b'\n' | b'\r'));
            let is_over = match self.parent {
                Some(parent) => !is_empty && end - from <= parent,
                None => self.is_marker(from),
            };
            if is_over {
                break;
            }
            self.pass_line();
            if self.is_hidden {
                // `|4` may say that this line isn't part of it: then it is a comment,
                // and has to stay one.
                let is_comment = self.text.get(end) == Some(&b'#');
                self.overwrite(if is_comment { end + 1 } else { from }, self.at);
            }
        }
    }

    /// A text, in quotes or without. When it is a key, and one of a credential,
    /// its value goes.
    fn scalar(&mut self) {
        let (from, column) = (self.at, self.column());
        let quote = self.byte().filter(|byte| matches!(byte, b'"' | b'\''));
        match quote {
            Some(quote) => self.quoted(quote),
            None => self.plain(),
        }
        let mut word = from..self.at;
        if let Some(quote) = quote {
            word.start += 1;
            word.end -= usize::from(word.end > word.start && self.text[word.end - 1] == quote);
        }
        let said = self.text[word.clone()].trim_ascii_end();
        // What an escape says isn't read here, so such a key may be any.
        let is_secret = SECRET.iter().any(|key| key.as_bytes().eq_ignore_ascii_case(said))
            || quote == Some(b'"') && said.contains(&b'\\');
        // `--oidc-client-secret=…`, or the same with its value as the next one: of
        // a program's arguments only the profile is of use.
        let is_option = said.starts_with(b"--") && !said.starts_with(b"--profile");
        let equals = said.iter().position(|byte| *byte == b'=').filter(|_| is_option);
        // `token: null` says that there is none, and has to go on saying it.
        let is_null = quote.is_none() && super::is_null(said);
        let follows = std::mem::replace(&mut self.follows_option, is_option && equals.is_none());
        let entry = self.entry.take().unwrap_or(column);
        let is_key = self.goes_to_colon(quote.is_some());
        if (self.is_hidden || follows && !is_key) && !is_null {
            self.overwrite(word.start, word.end);
        } else if let Some(equals) = equals {
            self.overwrite(word.start + equals + 1, word.end);
        }
        if !is_key {
            return;
        }
        self.parent = Some(entry);
        self.advance();
        if is_secret && !self.is_hidden {
            self.hide(entry);
        }
    }

    /// Goes to the colon that makes the text before it a key, if there is one.
    fn goes_to_colon(&mut self, is_quoted: bool) -> bool {
        let mut at = self.at;
        while let Some(byte) = self.text.get(at) {
            match byte {
                b' ' | b'\t' => at += 1,
                b'\n' | b'\r' if self.brackets > 0 => at += 1,
                _ => break,
            }
        }
        if self.text.get(at) != Some(&b':') || !(is_quoted || self.is_alone(at)) {
            return false;
        }
        while self.at < at {
            self.advance();
        }
        true
    }

    fn quoted(&mut self, quote: u8) {
        self.advance();
        while let Some(byte) = self.byte() {
            self.advance();
            match byte {
                b'\\' if quote == b'"' => self.advance_if_any(),
                // Two of them are one, in the text.
                b'\'' if quote == b'\'' && self.byte() == Some(b'\'') => self.advance(),
                _ if byte == quote => return,
                _ => {}
            }
        }
    }

    fn advance_if_any(&mut self) {
        if self.byte().is_some() {
            self.advance();
        }
    }

    /// A text without quotes, with the lines it goes on in.
    fn plain(&mut self) {
        loop {
            while let Some(byte) = self.byte() {
                let is_over = match byte {
                    b'\n' | b'\r' => true,
                    b':' => self.is_alone(self.at),
                    b'#' => matches!(self.text[self.at - 1], b' ' | b'\t'),
                    _ => self.brackets > 0 && is_bracket_or_comma(byte),
                };
                if is_over {
                    break;
                }
                self.advance();
            }
            if !matches!(self.byte(), Some(b'\n' | b'\r')) {
                return;
            }
            let (mut at, mut line) = (self.at, self.line);
            while let Some(byte @ (b' ' | b'\t' | b'\n' | b'\r')) = self.text.get(at) {
                at += 1;
                if matches!(byte, b'\n' | b'\r') {
                    line = at;
                }
            }
            let goes_on = match self.text.get(at) {
                None | Some(b'#') => false,
                Some(b':') if self.is_alone(at) => false,
                Some(byte) if self.brackets > 0 => !is_bracket_or_comma(*byte),
                Some(_) => {
                    !(at == line && self.is_marker(at))
                        && self.parent.is_none_or(|parent| at - line > parent)
                }
            };
            if !goes_on {
                return;
            }
            (self.at, self.line) = (at, line);
        }
    }

    /// Overwrites the value of the entry that begins at `column`, whatever it is
    /// made of.
    fn hide(&mut self, column: usize) {
        let was = std::mem::replace(&mut self.is_hidden, true);
        let brackets = self.brackets;
        while let Some(byte) = self.byte() {
            let is_over = if brackets > 0 {
                self.brackets == brackets && matches!(byte, b',' | b']' | b'}')
            } else {
                // The first that isn't further in. A list may stand right below
                // its key, and a comment anywhere.
                let is_item = byte == b'-' && self.is_alone(self.at) && self.column() == column;
                self.brackets == 0
                    && !byte.is_ascii_whitespace()
                    && byte != b'#'
                    && self.column() <= column
                    && !is_item
            };
            if is_over {
                break;
            }
            self.step();
        }
        self.is_hidden = was;
    }
}

fn is_bracket_or_comma(byte: u8) -> bool {
    matches!(byte, b',' | b'[' | b']' | b'{' | b'}')
}

#[cfg(test)]
mod tests;
