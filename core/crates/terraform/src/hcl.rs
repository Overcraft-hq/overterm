//! Terraform's language as far as its structure goes: blocks, their labels, and
//! the attributes whose value is written out. An expression is passed over, never
//! worked out. What isn't understood is passed over too, a line at a time: the
//! files are somebody's, half typed or worse.

use std::borrow::Cow;
use std::ops::Range;

use crate::json::Json;

/// How deep blocks and objects are followed. A deeper one is passed over.
const DEEPEST: usize = 32;

/// What stands between two braces, or in a file. No `Debug`: a password may.
#[derive(Default)]
pub(crate) struct Body<'t> {
    pub(crate) attributes: Vec<(Cow<'t, str>, Expression<'t>)>,
    pub(crate) blocks: Vec<Block<'t>>,
    /// At which byte of the file each of the attributes begins, in their order. None of them
    /// where it was JSON.
    pub(crate) places: Vec<usize>,
    /// Of a file: something in it wasn't understood, and may be a block to Terraform.
    pub(crate) is_cut: bool,
}

pub(crate) struct Block<'t> {
    pub(crate) kind: Cow<'t, str>,
    pub(crate) labels: Vec<Cow<'t, str>>,
    pub(crate) body: Body<'t>,
    /// From its first letter to past its last brace; empty where it was JSON.
    pub(crate) place: Range<usize>,
}

pub(crate) enum Expression<'t> {
    Text(Cow<'t, str>),
    Bool(bool),
    Object(Vec<(Cow<'t, str>, Expression<'t>)>),
    /// `aws.eu`: something by its name, and nothing else.
    Name(&'t str),
    /// A number, a list, or something that has to be worked out.
    Other,
}

impl<'t> Expression<'t> {
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub(crate) fn fields(&self) -> &[(Cow<'t, str>, Self)] {
        match self {
            Self::Object(fields) => fields,
            _ => &[],
        }
    }

    pub(crate) fn from_json(json: Json<'t>) -> Self {
        match json {
            Json::Bool(is_so) => Self::Bool(is_so),
            Json::Text(text) if !text.contains("${") && !text.contains("%{") => Self::Text(text),
            Json::Object(fields) => {
                let read =
                    |(name, value): (crate::json::Key<'t>, _)| (name.0, Self::from_json(value));
                Self::Object(fields.into_iter().map(read).collect())
            }
            _ => Self::Other,
        }
    }
}

impl<'t> Body<'t> {
    pub(crate) fn read(text: &'t str) -> Self {
        // Terraform takes the mark some editors begin a file with, too.
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut reader = Reader { text, at: 0, is_cut: false };
        let mut body = reader.body(None);
        body.is_cut = reader.is_cut;
        body
    }

    /// The same from the other way to write it, `.tf.json`. Which names are
    /// blocks, and with how many labels, is known only from Terraform's schema:
    /// here it is said for those that are read.
    pub(crate) fn from_json(json: Json<'t>) -> Self {
        let mut body = Self::default();
        let Json::Object(fields) = json else { return body };
        for (name, value) in fields {
            let is_block = matches!(value, Json::Object(_) | Json::List(_));
            match labels_of(&name.0).filter(|_| is_block) {
                Some(labels) => body.take_blocks(&name.0, value, labels, &[]),
                None => body.attributes.push((name.0, Expression::from_json(value))),
            }
        }
        body
    }

    fn take_blocks(&mut self, kind: &str, json: Json<'t>, left: usize, labels: &[Cow<'t, str>]) {
        match json {
            Json::List(items) => {
                items.into_iter().for_each(|item| self.take_blocks(kind, item, left, labels));
            }
            Json::Object(fields) if left > 0 => {
                for (label, value) in fields {
                    let labels: Vec<_> = labels.iter().cloned().chain([label.0]).collect();
                    self.take_blocks(kind, value, left - 1, &labels);
                }
            }
            Json::Object(_) => self.blocks.push(Block {
                kind: kind.to_owned().into(),
                labels: labels.to_vec(),
                body: Self::from_json(json),
                place: 0..0,
            }),
            _ => {}
        }
    }

    pub(crate) fn attribute(&self, name: &str) -> Option<&Expression<'t>> {
        self.attributes.iter().find(|attribute| attribute.0 == name).map(|attribute| &attribute.1)
    }

    pub(crate) fn blocks<'b>(&'b self, kind: &'b str) -> impl Iterator<Item = &'b Block<'t>> {
        self.blocks.iter().filter(move |block| block.kind == kind)
    }
}

fn labels_of(kind: &str) -> Option<usize> {
    Some(match kind {
        "terraform" | "cloud" | "workspaces" | "required_providers" | "assume_role" => 0,
        "backend" | "state_store" | "provider" | "module" | "provisioner" => 1,
        "resource" | "data" | "ephemeral" | "action" | "list" => 2,
        _ => return None,
    })
}

struct Reader<'t> {
    text: &'t str,
    at: usize,
    is_cut: bool,
}

/// What is open where something is passed over.
enum Open<'t> {
    /// `{`, `[`, `(`, or a template's `${`.
    Bracket,
    Quote,
    /// Up to the line that has only this word.
    Heredoc(&'t str),
}

/// `Some` where an object can still go one level down, `None` where a body is the
/// file's own.
type Left = Option<usize>;

impl<'t> Reader<'t> {
    fn peek(&self) -> Option<u8> {
        self.byte(0)
    }

    fn byte(&self, after: usize) -> Option<u8> {
        self.text.as_bytes().get(self.at + after).copied()
    }

    /// Statements up to the brace that closes them, or to the end. `left` is
    /// `None` for a file: a brace too many closes nothing there.
    fn body(&mut self, left: Left) -> Body<'t> {
        let mut body = Body::default();
        loop {
            self.blank();
            match self.peek() {
                None => {
                    self.is_cut |= left.is_some();
                    return body;
                }
                Some(b'}') => {
                    self.at += 1;
                    if left.is_some() {
                        return body;
                    }
                    self.is_cut = true;
                }
                Some(b',' | b')' | b']') => {
                    self.at += 1;
                    self.is_cut = true;
                }
                Some(byte) if begins_word(byte) => {
                    let from = self.at;
                    let name = self.word();
                    self.statement((from, name), left.unwrap_or(DEEPEST), &mut body);
                }
                Some(_) => self.not_understood(),
            }
        }
    }

    fn statement(&mut self, (from, name): (usize, &'t str), left: usize, body: &mut Body<'t>) {
        self.spaces();
        if self.is_assignment() {
            self.at += 1;
            let value = self.expression(left);
            body.attributes.push((name.into(), value));
            body.places.push(from);
            return;
        }
        let mut labels = Vec::new();
        let mut is_plain = true;
        loop {
            self.spaces();
            match self.peek() {
                Some(b'{') => break,
                Some(b'"') => match self.string() {
                    Some(label) => labels.push(label),
                    None => is_plain = false,
                },
                Some(byte) if begins_word(byte) => labels.push(self.word().into()),
                // Half typed, or nothing of Terraform's.
                _ => return self.not_understood(),
            }
        }
        self.at += 1;
        if left == 0 {
            self.is_cut = true;
            return self.pass(Open::Bracket);
        }
        let inner = self.body(Some(left - 1));
        match is_plain {
            true => {
                let place = from..self.at;
                body.blocks.push(Block { kind: name.into(), labels, body: inner, place });
            }
            false => self.is_cut = true,
        }
    }

    fn not_understood(&mut self) {
        self.is_cut = true;
        self.pass_line();
    }

    fn is_assignment(&self) -> bool {
        self.peek() == Some(b'=') && !matches!(self.byte(1), Some(b'=' | b'>'))
    }

    /// The value after an `=`, and all that belongs to it.
    fn expression(&mut self, left: usize) -> Expression<'t> {
        self.spaces();
        let value = match self.peek() {
            Some(b'"') => self.string().map_or(Expression::Other, Expression::Text),
            Some(b'{') if left > 0 => self.object(left - 1),
            Some(byte) if begins_word(byte) => match self.name() {
                "true" => Expression::Bool(true),
                "false" => Expression::Bool(false),
                name => Expression::Name(name),
            },
            _ => Expression::Other,
        };
        self.spaces();
        let is_all = match self.peek() {
            None | Some(b'\n' | b'}' | b']' | b')' | b',' | b'#') => true,
            Some(b'/') => self.byte(1) == Some(b'/'),
            Some(_) => false,
        };
        if is_all {
            return value;
        }
        self.pass_line();
        Expression::Other
    }

    fn object(&mut self, left: usize) -> Expression<'t> {
        self.at += 1;
        let mut fields = Vec::new();
        // `{ for k, v in x : k => v }` is one too, but not written out.
        let mut is_plain = true;
        loop {
            self.blank();
            let name = match self.peek() {
                None => return Expression::Other,
                Some(b'}') => {
                    self.at += 1;
                    return if is_plain { Expression::Object(fields) } else { Expression::Other };
                }
                Some(b',' | b')' | b']') => {
                    self.at += 1;
                    continue;
                }
                Some(b'"') => self.string(),
                Some(b'(') => {
                    self.at += 1;
                    self.pass(Open::Bracket);
                    None
                }
                Some(byte) if begins_word(byte) => Some(self.word().into()),
                Some(_) => {
                    is_plain = false;
                    self.pass_line();
                    continue;
                }
            };
            self.spaces();
            if self.is_assignment() || self.peek() == Some(b':') {
                self.at += 1;
                let value = self.expression(left);
                fields.extend(name.map(|name| (name, value)));
            } else {
                is_plain = false;
                self.pass_line();
            }
        }
    }

    /// The text from one quote to the other, where nothing in it has to be worked
    /// out. Whatever it is, it is behind us then.
    fn string(&mut self) -> Option<Cow<'t, str>> {
        self.at += 1;
        let mut from = self.at;
        let mut before = String::new();
        loop {
            let so_far = &self.text[from..self.at];
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Some(match before.is_empty() {
                        true => so_far.into(),
                        false => (before + so_far).into(),
                    });
                }
                // A quote ends on its line, whether it is closed or not.
                None | Some(b'\n') => return None,
                Some(b'\\') => {
                    before.push_str(so_far);
                    let Some(letter) = self.escape() else {
                        self.pass(Open::Quote);
                        return None;
                    };
                    before.push(letter);
                    from = self.at;
                }
                Some(b'$' | b'%') if self.is_escaped_template() => {
                    before.push_str(so_far);
                    before.push(char::from(self.text.as_bytes()[self.at]));
                    before.push('{');
                    self.at += 3;
                    from = self.at;
                }
                Some(b'$' | b'%') if self.byte(1) == Some(b'{') => {
                    self.pass(Open::Quote);
                    return None;
                }
                Some(_) => self.letter(),
            }
        }
    }

    /// `\n`, `\"`, `\u00e9`; stays where it is when it is none.
    fn escape(&mut self) -> Option<char> {
        let digits = match self.byte(1)? {
            b'n' => return self.escaped('\n'),
            b'r' => return self.escaped('\r'),
            b't' => return self.escaped('\t'),
            b'"' => return self.escaped('"'),
            b'\\' => return self.escaped('\\'),
            b'u' => 4,
            b'U' => 8,
            _ => return None,
        };
        let number = self.text.get(self.at + 2..self.at + 2 + digits)?;
        let is_number = number.bytes().all(|byte| byte.is_ascii_hexdigit());
        let letter = u32::from_str_radix(number, 16).ok().filter(|_| is_number);
        let letter = letter.and_then(char::from_u32)?;
        self.at += 2 + digits;
        Some(letter)
    }

    fn escaped(&mut self, letter: char) -> Option<char> {
        self.at += 2;
        Some(letter)
    }

    /// Past the whole of it, however many bytes it has: `at` is never inside one.
    fn letter(&mut self) {
        self.at += 1;
        while !self.text.is_char_boundary(self.at) {
            self.at += 1;
        }
    }

    /// `$${` and `%%{` stand for `${` and `%{`.
    fn is_escaped_template(&self) -> bool {
        self.byte(1) == self.peek() && self.byte(2) == Some(b'{')
    }

    fn word(&mut self) -> &'t str {
        let from = self.at;
        while self
            .peek()
            .is_some_and(|byte| begins_word(byte) || matches!(byte, b'0'..=b'9' | b'-'))
        {
            self.at += 1;
        }
        &self.text[from..self.at]
    }

    /// Words with a dot between them.
    fn name(&mut self) -> &'t str {
        let from = self.at;
        self.word();
        while self.peek() == Some(b'.') && self.byte(1).is_some_and(begins_word) {
            self.at += 1;
            self.word();
        }
        &self.text[from..self.at]
    }

    /// Past spaces and comments on the line.
    fn spaces(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r') => self.at += 1,
                Some(b'/') if self.byte(1) == Some(b'*') => self.comment(),
                _ => return,
            }
        }
    }

    /// Past spaces, comments and lines.
    fn blank(&mut self) {
        loop {
            self.spaces();
            match self.peek() {
                Some(b'\n') => self.at += 1,
                Some(b'#') => self.line_end(),
                Some(b'/') if self.byte(1) == Some(b'/') => self.line_end(),
                _ => return,
            }
        }
    }

    fn comment(&mut self) {
        let from = self.at + 2;
        self.at = self.text[from..].find("*/").map_or(self.text.len(), |end| from + end + 2);
    }

    fn line_end(&mut self) {
        self.at = self.text[self.at..].find('\n').map_or(self.text.len(), |end| self.at + end);
    }

    /// Past the rest of the statement: to the line's end, or to what closes the
    /// thing it is in.
    fn pass_line(&mut self) {
        loop {
            match self.peek() {
                None | Some(b'\n' | b'}' | b']' | b')' | b',') => return,
                Some(_) => {
                    if let Some(open) = self.one() {
                        self.pass(open);
                    }
                }
            }
        }
    }

    /// Past one thing outside a text, or what it opens.
    fn one(&mut self) -> Option<Open<'t>> {
        match self.peek()? {
            b'{' | b'[' | b'(' => {
                self.at += 1;
                Some(Open::Bracket)
            }
            b'"' => {
                self.at += 1;
                Some(Open::Quote)
            }
            b'<' if self.byte(1) == Some(b'<') => {
                let heredoc = self.heredoc();
                if heredoc.is_none() {
                    self.at += 2;
                }
                heredoc.map(Open::Heredoc)
            }
            b'#' => {
                self.line_end();
                None
            }
            b'/' if self.byte(1) == Some(b'/') => {
                self.line_end();
                None
            }
            b'/' if self.byte(1) == Some(b'*') => {
                self.comment();
                None
            }
            _ => {
                self.letter();
                None
            }
        }
    }

    /// The word after `<<` or `<<-`, where it is all there is on the line.
    fn heredoc(&mut self) -> Option<&'t str> {
        let from = self.at;
        self.at += if self.byte(2) == Some(b'-') { 3 } else { 2 };
        let word = self.word();
        let rest = self.text[self.at..].trim_start_matches([' ', '\t', '\r']);
        if word.is_empty() || !rest.starts_with('\n') {
            self.at = from;
            return None;
        }
        self.at = self.text.len() - rest.len() + 1;
        Some(word)
    }

    /// Past what is open and everything that is opened in it. A list, not calls
    /// within calls: a file may open as many as it has bytes.
    fn pass(&mut self, first: Open<'t>) {
        let mut all = vec![first];
        while let Some(open) = all.last() {
            let Some(byte) = self.peek() else { return };
            let opened = match open {
                Open::Bracket if matches!(byte, b'}' | b']' | b')') => {
                    self.at += 1;
                    all.pop();
                    None
                }
                Open::Bracket => self.one(),
                Open::Quote => match byte {
                    b'"' => {
                        self.at += 1;
                        all.pop();
                        None
                    }
                    b'\n' => {
                        all.pop();
                        None
                    }
                    b'\\' => {
                        self.at += 1;
                        // Not into the middle of a letter, nor past the line.
                        if matches!(self.peek(), Some(b'"' | b'\\')) {
                            self.at += 1;
                        }
                        None
                    }
                    _ => self.template(),
                },
                Open::Heredoc(word) => {
                    match self.whole_line().filter(|line| line.trim() == *word) {
                        Some(line) => {
                            self.at += line.len();
                            all.pop();
                            None
                        }
                        None => self.template(),
                    }
                }
            };
            all.extend(opened);
        }
    }

    /// The line that begins here, where one does.
    fn whole_line(&self) -> Option<&'t str> {
        let is_one = self.at == 0 || self.text.as_bytes()[self.at - 1] == b'\n';
        is_one.then(|| {
            let rest = &self.text[self.at..];
            &rest[..rest.find('\n').unwrap_or(rest.len())]
        })
    }

    /// Past one letter of a text, or into the template that begins there.
    fn template(&mut self) -> Option<Open<'t>> {
        let is_sign = matches!(self.peek(), Some(b'$' | b'%'));
        if is_sign && self.is_escaped_template() {
            self.at += 3;
        } else if is_sign && self.byte(1) == Some(b'{') {
            self.at += 2;
            return Some(Open::Bracket);
        } else {
            self.letter();
        }
        None
    }
}

/// A letter that isn't ASCII begins one as well.
fn begins_word(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || !byte.is_ascii()
}
