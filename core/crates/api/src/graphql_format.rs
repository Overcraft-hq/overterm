//! A GraphQL document laid out as GraphiQL's Prettify lays one out (Swift's
//! `GraphQLFormat`, API-G12): a field a line, two spaces a level, arguments
//! on the field's line ", " apart, a blank line between definitions; strings
//! and block strings as written, a comment ending its line. Only the space
//! between tokens changes — commas, which GraphQL ignores, put back where
//! they read — so a query that doesn't parse yet is laid out too.
//!
//! Read by characters, as Swift reads it: `\r\n` is one, which ends neither
//! a comment nor a one-line string.

use unicode_segmentation::UnicodeSegmentation;

/// A piece of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Name(String),
    /// A number, a string or a block string, as written.
    Value(String),
    Punctuator(String),
    Comment(String),
}

fn single(character: &str) -> Option<char> {
    let mut chars = character.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

fn is_name_start(character: &str) -> bool {
    single(character).is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
}

fn is_digit(character: &str) -> bool {
    single(character).is_some_and(|c| c.is_ascii_digit())
}

/// Swift's `Character.isWhitespace`: by its first scalar.
fn is_whitespace(character: &str) -> bool {
    character.chars().next().is_some_and(char::is_whitespace)
}

/// The document's tokens; whitespace and a byte order mark between them dropped.
pub fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<&str> = text.graphemes(true).collect();
    let piece = |from: usize, to: usize| chars[from..to].concat();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if is_whitespace(c) || c == "\u{FEFF}" {
            index += 1;
        } else if c == "#" {
            let mut end = index;
            while end < chars.len() && chars[end] != "\n" && chars[end] != "\r" {
                end += 1;
            }
            tokens.push(Token::Comment(piece(index, end)));
            index = end;
        } else if c == "\"" {
            let quotes = |at: usize| {
                at + 2 < chars.len()
                    && chars[at] == "\""
                    && chars[at + 1] == "\""
                    && chars[at + 2] == "\""
            };
            let mut end;
            if quotes(index) {
                // A block string, to the next """ not escaped.
                end = index + 3;
                while end < chars.len() {
                    if chars[end] == "\\" && end + 3 < chars.len() && quotes(end + 1) {
                        end += 4;
                    } else if quotes(end) {
                        end += 3;
                        break;
                    } else {
                        end += 1;
                    }
                }
            } else {
                end = index + 1;
                while end < chars.len() && chars[end] != "\"" && chars[end] != "\n" {
                    end += if chars[end] == "\\" { 2 } else { 1 };
                }
                end += 1;
            }
            end = end.min(chars.len());
            tokens.push(Token::Value(piece(index, end)));
            index = end;
        } else if c == "-" || is_digit(c) {
            let mut end = index + 1;
            while end < chars.len() {
                let d = chars[end];
                let sign =
                    (d == "+" || d == "-") && (chars[end - 1] == "e" || chars[end - 1] == "E");
                if !(is_digit(d) || d == "." || d == "e" || d == "E" || sign) {
                    break;
                }
                end += 1;
            }
            tokens.push(Token::Value(piece(index, end)));
            index = end;
        } else if is_name_start(c) {
            let mut end = index + 1;
            while end < chars.len() && (is_name_start(chars[end]) || is_digit(chars[end])) {
                end += 1;
            }
            tokens.push(Token::Name(piece(index, end)));
            index = end;
        } else if c == "."
            && index + 2 < chars.len()
            && chars[index + 1] == "."
            && chars[index + 2] == "."
        {
            tokens.push(Token::Punctuator("...".to_owned()));
            index += 3;
        } else {
            tokens.push(Token::Punctuator(c.to_owned()));
            index += 1;
        }
    }
    tokens
}

/// What an open brace, parenthesis or bracket is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Selection,
    Arguments,
    Object,
    List,
}

/// The text being laid out, and where it is.
struct Out {
    text: String,
    frames: Vec<Frame>,
    line_start: bool,
}

impl Out {
    /// Its last character, as Swift's `String.last`.
    fn last(&self) -> Option<&str> {
        self.text.graphemes(true).next_back()
    }

    fn pop(&mut self) {
        if let Some(last) = self.last() {
            let length = last.len();
            self.text.truncate(self.text.len() - length);
        }
    }

    fn depth(&self) -> usize {
        self.frames.iter().filter(|it| **it == Frame::Selection).count()
    }

    fn trim_spaces(&mut self) {
        while self.last() == Some(" ") {
            self.pop();
        }
    }

    fn newline(&mut self) {
        self.trim_spaces();
        if !self.text.is_empty() && self.last() != Some("\n") {
            self.text.push('\n');
        }
        self.line_start = true;
    }

    fn emit(&mut self, text: &str) {
        if self.line_start {
            self.text.push_str(&"  ".repeat(self.depth()));
            self.line_start = false;
        }
        self.text.push_str(text);
    }

    /// One space before what comes next, unless the line just began or an
    /// opening bracket or a space is already there.
    fn pad(&mut self) {
        if self.line_start {
            return;
        }
        match self.last() {
            None | Some(" " | "(" | "[" | "{") => {}
            Some(_) => self.text.push(' '),
        }
    }

    /// `, ` in place of the spaces before it.
    fn comma(&mut self) {
        self.trim_spaces();
        self.text.push_str(", ");
    }
}

/// A token after which a name begins a new item.
fn ends_item(token: Option<&Token>) -> bool {
    match token {
        Some(Token::Name(_) | Token::Value(_)) => true,
        Some(Token::Punctuator(p)) => matches!(p.as_str(), ")" | "]" | "}" | "!"),
        _ => false,
    }
}

fn is_punctuator(token: Option<&Token>, text: &str) -> bool {
    matches!(token, Some(Token::Punctuator(p)) if p == text)
}

/// `text` laid out.
pub fn format(text: &str) -> String {
    let tokens = tokens(text);
    let mut out = Out { text: String::new(), frames: Vec::new(), line_start: true };
    let mut previous: Option<&Token> = None;
    let mut before_previous: Option<&Token> = None;
    for (index, token) in tokens.iter().enumerate() {
        let next = tokens.get(index + 1);
        match token {
            Token::Comment(text) => {
                out.pad();
                out.emit(text);
                out.newline();
            }
            Token::Name(word) | Token::Value(word) => {
                let glued = is_punctuator(previous, "$") || is_punctuator(previous, "@");
                match out.frames.last() {
                    None => {
                        // A definition after the one before: a blank line between.
                        if is_punctuator(previous, "}") {
                            out.newline();
                            out.text.push('\n');
                        }
                        if !glued {
                            out.pad();
                        }
                    }
                    Some(Frame::Selection) => {
                        let after_on = matches!(previous, Some(Token::Name(it)) if it == "on")
                            && is_punctuator(before_previous, "...");
                        if ends_item(previous) && !after_on {
                            out.newline();
                        } else if is_punctuator(previous, "...") {
                            // `... on Type`, but `...Fragment`.
                            if word == "on" {
                                out.pad();
                            }
                        } else if !glued {
                            out.pad();
                        }
                    }
                    Some(Frame::Arguments | Frame::Object) => {
                        if ends_item(previous) && is_punctuator(next, ":") {
                            out.comma();
                        } else if !glued {
                            out.pad();
                        }
                    }
                    Some(Frame::List) => {
                        if ends_item(previous) {
                            out.comma();
                        }
                    }
                }
                out.emit(word);
            }
            Token::Punctuator(p) => match p.as_str() {
                "{" => {
                    if matches!(out.frames.last(), None | Some(Frame::Selection)) {
                        if out.frames.is_empty() && is_punctuator(previous, "}") {
                            out.newline();
                            out.text.push('\n');
                        }
                        out.pad();
                        out.emit("{");
                        out.frames.push(Frame::Selection);
                        out.newline();
                    } else {
                        if out.frames.last() == Some(&Frame::List) && ends_item(previous) {
                            out.comma();
                        }
                        out.emit("{");
                        out.frames.push(Frame::Object);
                    }
                }
                "}" => {
                    if out.frames.last() == Some(&Frame::Selection) {
                        out.newline();
                        out.frames.pop();
                        out.emit("}");
                        out.newline();
                    } else {
                        if out.frames.last() == Some(&Frame::Object) {
                            out.frames.pop();
                        }
                        out.emit("}");
                    }
                }
                "(" => {
                    out.trim_spaces();
                    out.emit("(");
                    out.frames.push(Frame::Arguments);
                }
                ")" => {
                    if out.frames.last() == Some(&Frame::Arguments) {
                        out.frames.pop();
                    }
                    out.emit(")");
                }
                "[" => {
                    if out.frames.last() == Some(&Frame::List) && ends_item(previous) {
                        out.comma();
                    }
                    out.emit("[");
                    out.frames.push(Frame::List);
                }
                "]" => {
                    if out.frames.last() == Some(&Frame::List) {
                        out.frames.pop();
                    }
                    out.emit("]");
                }
                ":" => {
                    out.trim_spaces();
                    out.emit(": ");
                }
                "=" => {
                    out.pad();
                    out.emit("= ");
                }
                "!" => out.emit("!"),
                "..." => {
                    if out.frames.last() == Some(&Frame::Selection) && ends_item(previous) {
                        out.newline();
                    }
                    out.emit("...");
                }
                "@" => {
                    out.pad();
                    out.emit("@");
                }
                "$" => {
                    if out.frames.last() == Some(&Frame::Arguments) && ends_item(previous) {
                        out.comma();
                    } else {
                        out.pad();
                    }
                    out.emit("$");
                }
                // Ignored by GraphQL: put back where it reads, by the rules above.
                "," => continue,
                "|" | "&" => {
                    out.pad();
                    out.emit(&format!("{p} "));
                }
                _ => {
                    out.pad();
                    out.emit(p);
                }
            },
        }
        before_previous = previous;
        previous = Some(token);
    }
    while matches!(out.last(), Some(" " | "\n")) {
        out.pop();
    }
    out.text
}
