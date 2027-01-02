//! A settings file read as JSON5, as Foundation reads it with
//! `.json5Allowed`: comments, trailing commas, unquoted and single-quoted
//! names and strings, hexadecimal numbers. A name given twice keeps its first
//! value. An empty file, or one of only comments, holds nothing.

use std::ops::Range;

use serde_json::{Map, Number, Value};

/// Why a file couldn't be read, in words for the person who wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadError {
    pub message: String,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ReadError {}

/// settings.json's one object; an empty file is an empty one.
pub fn object(text: &str) -> Result<Map<String, Value>, ReadError> {
    match value(text)? {
        None => Ok(Map::new()),
        Some(Value::Object(object)) => Ok(object),
        Some(_) => Err(error("settings.json must hold one object: { … }")),
    }
}

/// keybindings.json's one list; an empty file is an empty one.
pub fn array(text: &str) -> Result<Vec<Value>, ReadError> {
    match value(text)? {
        None => Ok(Vec::new()),
        Some(Value::Array(array)) => Ok(array),
        Some(_) => Err(error("keybindings.json must hold one list: [ … ]")),
    }
}

/// The file's one value, none for a file of only space and comments.
pub fn value(text: &str) -> Result<Option<Value>, ReadError> {
    let mut parser = Parser { chars: text.chars().collect(), at: 0 };
    parser.skip()?;
    if parser.at == parser.chars.len() {
        return Ok(None);
    }
    let value = parser.value(0)?;
    parser.skip()?;
    if parser.at < parser.chars.len() {
        return Err(parser.error("more after the value"));
    }
    Ok(Some(value))
}

/// A member of a file's object: its name, where the name starts, and where its value is.
/// In bytes, as the rest.
pub(crate) struct Member {
    pub name: String,
    pub start: usize,
    pub value: Range<usize>,
    /// Where the comma after it is, if it has one.
    pub comma: Option<usize>,
}

/// Where a file's object opens, and its members in order, each as often as it is written.
/// `None` for a text that has none or doesn't parse.
pub(crate) fn members(text: &str) -> Option<(usize, Vec<Member>)> {
    let places: Vec<usize> = text.char_indices().map(|it| it.0).chain([text.len()]).collect();
    let mut parser = Parser { chars: text.chars().collect(), at: 0 };
    parser.skip().ok()?;
    let open = parser.at;
    if parser.peek()? != '{' {
        return None;
    }
    parser.at += 1;
    let mut members = Vec::new();
    loop {
        parser.skip().ok()?;
        let start = parser.at;
        let name = match parser.peek()? {
            '}' => return Some((places[open], members)),
            quote @ ('"' | '\'') => parser.string(quote).ok()?,
            c if is_name_start(c) => parser.name(),
            _ => return None,
        };
        parser.skip().ok()?;
        if parser.peek()? != ':' {
            return None;
        }
        parser.at += 1;
        parser.skip().ok()?;
        let from = parser.at;
        parser.value(1).ok()?;
        let value = places[from]..places[parser.at];
        parser.skip().ok()?;
        let comma = (parser.peek()? == ',').then_some(places[parser.at]);
        members.push(Member { name, start: places[start], value, comma });
        match comma {
            Some(_) => parser.at += 1,
            None if parser.peek()? == '}' => {}
            None => return None,
        }
    }
}

fn error(message: &str) -> ReadError {
    ReadError { message: message.to_owned() }
}

/// Deeper than this is no settings file: a bound on the recursion.
const DEEPEST: usize = 512;

struct Parser {
    chars: Vec<char>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn error(&self, what: &str) -> ReadError {
        let line =
            1 + self.chars[..self.at.min(self.chars.len())].iter().filter(|c| **c == '\n').count();
        ReadError { message: format!("{what} on line {line}") }
    }

    /// Past space and comments.
    fn skip(&mut self) -> Result<(), ReadError> {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() || c == '\u{FEFF}' => self.at += 1,
                Some('/') if self.peek_at(1) == Some('/') => {
                    while let Some(c) = self.peek() {
                        if c == '\n' || c == '\r' || c == '\u{2028}' || c == '\u{2029}' {
                            break;
                        }
                        self.at += 1;
                    }
                }
                Some('/') if self.peek_at(1) == Some('*') => {
                    let start = self.at;
                    self.at += 2;
                    loop {
                        match self.peek() {
                            None => {
                                self.at = start;
                                return Err(self.error("a comment never closed"));
                            }
                            Some('*') if self.peek_at(1) == Some('/') => {
                                self.at += 2;
                                break;
                            }
                            Some(_) => self.at += 1,
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, ReadError> {
        if depth > DEEPEST {
            return Err(self.error("nested too deep"));
        }
        match self.peek() {
            Some('{') => self.object(depth),
            Some('[') => self.array(depth),
            Some(quote @ ('"' | '\'')) => self.string(quote).map(Value::String),
            Some(c) if c == '-' || c == '+' || c == '.' || c.is_ascii_digit() => self.number(),
            Some(c) if is_name_start(c) => match self.name().as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                "null" => Ok(Value::Null),
                _ => Err(self.error("not a value")),
            },
            Some(_) => Err(self.error("not a value")),
            None => Err(self.error("the file ends before its value")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, ReadError> {
        self.at += 1;
        let mut object = Map::new();
        loop {
            self.skip()?;
            match self.peek() {
                Some('}') => {
                    self.at += 1;
                    return Ok(Value::Object(object));
                }
                Some(quote @ ('"' | '\'')) => {
                    let key = self.string(quote)?;
                    self.member(key, &mut object, depth)?;
                }
                Some(c) if is_name_start(c) => {
                    let key = self.name();
                    self.member(key, &mut object, depth)?;
                }
                Some(_) => return Err(self.error("not a name")),
                None => return Err(self.error("an object never closed")),
            }
            self.skip()?;
            match self.peek() {
                Some(',') => self.at += 1,
                Some('}') => {
                    self.at += 1;
                    return Ok(Value::Object(object));
                }
                Some(_) => return Err(self.error("no comma between two entries")),
                None => return Err(self.error("an object never closed")),
            }
        }
    }

    /// `: value` after a name; the first of a name given twice stays.
    fn member(
        &mut self,
        key: String,
        object: &mut Map<String, Value>,
        depth: usize,
    ) -> Result<(), ReadError> {
        self.skip()?;
        if self.peek() != Some(':') {
            return Err(self.error("no colon after a name"));
        }
        self.at += 1;
        self.skip()?;
        let value = self.value(depth + 1)?;
        object.entry(key).or_insert(value);
        Ok(())
    }

    fn array(&mut self, depth: usize) -> Result<Value, ReadError> {
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip()?;
            match self.peek() {
                Some(']') => {
                    self.at += 1;
                    return Ok(Value::Array(items));
                }
                None => return Err(self.error("a list never closed")),
                Some(_) => items.push(self.value(depth + 1)?),
            }
            self.skip()?;
            match self.peek() {
                Some(',') => self.at += 1,
                Some(']') => {
                    self.at += 1;
                    return Ok(Value::Array(items));
                }
                Some(_) => return Err(self.error("no comma between two items")),
                None => return Err(self.error("a list never closed")),
            }
        }
    }

    /// An unquoted name: letters, digits, `_` and `$`, not starting with a digit.
    fn name(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(|c| is_name_start(c) || c.is_ascii_digit()) {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    fn string(&mut self, quote: char) -> Result<String, ReadError> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else { return Err(self.error("a string never closed")) };
            self.at += 1;
            match c {
                c if c == quote => return Ok(out),
                '\n' | '\r' => return Err(self.error("a line ends inside a string")),
                '\\' => {
                    let Some(escaped) = self.peek() else {
                        return Err(self.error("a string never closed"));
                    };
                    self.at += 1;
                    match escaped {
                        'b' => out.push('\u{08}'),
                        'f' => out.push('\u{0C}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'v' => out.push('\u{0B}'),
                        '0' if !self.peek().is_some_and(|c| c.is_ascii_digit()) => out.push('\0'),
                        'x' => {
                            let code = self.hex(2)?;
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        'u' => {
                            let code = self.hex(4)?;
                            out.push(self.unicode(code)?);
                        }
                        // A line continued: the escape and its end of line stand for nothing.
                        '\n' | '\u{2028}' | '\u{2029}' => {}
                        '\r' => {
                            if self.peek() == Some('\n') {
                                self.at += 1;
                            }
                        }
                        c if c.is_ascii_digit() => return Err(self.error("a digit escaped")),
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn hex(&mut self, digits: usize) -> Result<u32, ReadError> {
        let mut code = 0;
        for _ in 0..digits {
            let Some(digit) = self.peek().and_then(|c| c.to_digit(16)) else {
                return Err(self.error("not a hexadecimal digit"));
            };
            code = code * 16 + digit;
            self.at += 1;
        }
        Ok(code)
    }

    /// A `\u` escape's character, a surrogate pair's two escapes as one.
    fn unicode(&mut self, code: u32) -> Result<char, ReadError> {
        if (0xD800..0xDC00).contains(&code)
            && self.peek() == Some('\\')
            && self.peek_at(1) == Some('u')
        {
            let back = self.at;
            self.at += 2;
            let low = self.hex(4)?;
            if (0xDC00..0xE000).contains(&low) {
                let joined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                return Ok(char::from_u32(joined).unwrap_or('\u{FFFD}'));
            }
            self.at = back;
        }
        Ok(char::from_u32(code).unwrap_or('\u{FFFD}'))
    }

    fn number(&mut self) -> Result<Value, ReadError> {
        let start = self.at;
        let negative = match self.peek() {
            Some('-') => {
                self.at += 1;
                true
            }
            Some('+') => {
                self.at += 1;
                false
            }
            _ => false,
        };
        if self.peek() == Some('0') && matches!(self.peek_at(1), Some('x' | 'X')) {
            self.at += 2;
            let digits_start = self.at;
            while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                self.at += 1;
            }
            let digits: String = self.chars[digits_start..self.at].iter().collect();
            let Ok(magnitude) = i64::from_str_radix(&digits, 16) else {
                return Err(self.error("not a number"));
            };
            return Ok(Value::Number(Number::from(if negative { -magnitude } else { magnitude })));
        }
        let mut digits = 0;
        let mut whole = true;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
            digits += 1;
        }
        if self.peek() == Some('.') {
            whole = false;
            self.at += 1;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return Err(self.error("not a number"));
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            whole = false;
            self.at += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.at += 1;
            }
            let exponent_start = self.at;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
            }
            if self.at == exponent_start {
                return Err(self.error("not a number"));
            }
        }
        let text: String = self.chars[start..self.at].iter().filter(|c| **c != '+').collect();
        if whole && let Ok(integer) = text.parse::<i64>() {
            return Ok(Value::Number(Number::from(integer)));
        }
        let text = if text.ends_with('.') { format!("{text}0") } else { text };
        let text = text.replacen("-.", "-0.", 1);
        let text = if text.starts_with('.') { format!("0{text}") } else { text };
        match text.parse::<f64>().ok().and_then(Number::from_f64) {
            Some(number) => Ok(Value::Number(number)),
            None => Err(self.error("not a number")),
        }
    }
}

fn is_name_start(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphabetic()
}

#[cfg(test)]
mod tests;
