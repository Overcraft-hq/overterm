//! The YAML of properties and bases: YAML 1.2's core schema, as Obsidian
//! reads it, in the parts people write there.
//!
//! Mappings and lists, in blocks or in `{}` and `[]` (so JSON too), every
//! kind of string, comments, anchors with their aliases and `<<`; tags are
//! passed over. Of a text that isn't YAML nothing is read, rather than a
//! guess: Obsidian shows such properties as invalid. Not here: `? ` keys, and
//! a stream of several documents, of which only the first is read.

use std::collections::HashMap;
use std::fmt::{self, Write as _};

/// Deeper is no one's properties, and would end the stack.
const DEEPEST: usize = 64;
/// Aliases can multiply a small text into any size.
const MOST: usize = 200_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    /// In the text's order; of a key said twice, the last value.
    Map(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        let Self::Map(pairs) = self else { return None };
        pairs.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Integer(number) => Some(*number as f64),
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// A list's items, or a text's parts between commas: how tags and aliases
    /// may be written.
    pub fn strings(&self) -> Vec<String> {
        match self {
            Self::List(items) => items.iter().map(ToString::to_string).collect(),
            Self::Text(text) => {
                let parts = text.split(',').map(str::trim).filter(|part| !part.is_empty());
                parts.map(str::to_owned).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        if let Self::List(items) = self { Some(items) } else { None }
    }

    fn count(&self) -> usize {
        1 + match self {
            Self::List(items) => items.iter().map(Self::count).sum(),
            Self::Map(pairs) => pairs.iter().map(|(_, value)| value.count()).sum(),
            _ => 0,
        }
    }
}

/// As it is shown: nothing for null, a list's items after commas, a mapping
/// as JSON.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => Ok(()),
            Self::Text(text) => f.write_str(text),
            Self::List(items) => {
                for (at, item) in items.iter().enumerate() {
                    write!(f, "{}{item}", if at > 0 { ", " } else { "" })?;
                }
                Ok(())
            }
            other => other.json(f),
        }
    }
}

impl Value {
    pub(crate) fn to_json(&self) -> String {
        struct Json<'a>(&'a Value);
        impl fmt::Display for Json<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.json(f)
            }
        }
        Json(self).to_string()
    }

    fn json(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let quoted = |text: &str| serde_json::Value::from(text).to_string();
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Integer(number) => write!(f, "{number}"),
            Self::Number(number) => f.write_str(&number_text(*number)),
            Self::Text(text) => f.write_str(&quoted(text)),
            Self::List(items) => {
                f.write_char('[')?;
                for (at, item) in items.iter().enumerate() {
                    f.write_str(if at > 0 { ", " } else { "" })?;
                    item.json(f)?;
                }
                f.write_char(']')
            }
            Self::Map(pairs) => {
                f.write_char('{')?;
                for (at, (key, value)) in pairs.iter().enumerate() {
                    write!(f, "{}{}: ", if at > 0 { ", " } else { "" }, quoted(key))?;
                    value.json(f)?;
                }
                f.write_char('}')
            }
        }
    }
}

/// A number as people write it: `5`, not `5.0`.
pub(crate) fn number_text(number: f64) -> String {
    if number == number.round() && number.abs() < 1e15 {
        // Also makes -0 a 0.
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

/// The text isn't YAML, or not in the parts read here: the line, from 0,
/// where that showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid {
    pub line: usize,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {} isn't YAML", self.line + 1)
    }
}

impl std::error::Error for Invalid {}

type Read<T> = Result<T, Invalid>;

/// The first document of `text`; an empty one is null.
pub fn parse(text: &str) -> Read<Value> {
    let mut reader =
        Reader { text, bytes: text.as_bytes(), at: 0, anchors: HashMap::new(), depth: 0, count: 0 };
    reader.skip_to_content()?;
    if reader.is_marker(b"---") {
        reader.at += 3;
    }
    let value = reader.block(-1, Place::Start)?;
    reader.skip_to_content()?;
    if reader.at < text.len() && !reader.is_marker(b"---") && !reader.is_marker(b"...") {
        return Err(reader.invalid());
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    anchors: HashMap<&'a str, Value>,
    depth: usize,
    count: usize,
}

/// What a block's value stands after.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Start,
    /// `key:` — a list may stand at the key's own column, on the next line.
    Key,
    /// `- ` — a mapping or a list may begin on the same line.
    Dash,
}

fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

fn is_break(byte: u8) -> bool {
    byte == b'\n' || byte == b'\r'
}

impl<'a> Reader<'a> {
    fn invalid(&self) -> Invalid {
        let at = self.at.min(self.bytes.len());
        Invalid { line: self.bytes[..at].iter().filter(|byte| **byte == b'\n').count() }
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    /// A space, a line's end or the text's.
    fn ends_word(&self, ahead: usize) -> bool {
        self.peek(ahead).is_none_or(|byte| is_blank(byte) || is_break(byte))
    }

    fn line_start(&self) -> usize {
        self.bytes[..self.at].iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1)
    }

    fn column(&self) -> isize {
        (self.at - self.line_start()) as isize
    }

    /// `---` or `...` alone at a line's start.
    fn is_marker(&self, marker: &[u8]) -> bool {
        self.bytes[self.at..].starts_with(marker) && self.ends_word(3) && self.column() == 0
    }

    fn blanks(&mut self) {
        while self.peek(0).is_some_and(is_blank) {
            self.at += 1;
        }
    }

    fn skip_line(&mut self) {
        let rest = &self.bytes[self.at..];
        self.at += rest.iter().position(|byte| *byte == b'\n').unwrap_or(rest.len());
    }

    /// Whether only a comment is left of the line, or nothing: then to its end.
    fn ends_line(&mut self) -> bool {
        let from = self.at;
        self.blanks();
        match self.peek(0) {
            None | Some(b'\n' | b'\r') => {}
            Some(b'#') if self.at > from || self.column() == 0 => {}
            _ => return false,
        }
        self.skip_line();
        true
    }

    /// Past blank lines and comments, to the next thing said.
    fn skip_to_content(&mut self) -> Read<()> {
        loop {
            let at_start = self.column() == 0;
            let from = self.at;
            if self.ends_line() {
                if self.at == self.bytes.len() {
                    return Ok(());
                }
                self.at += 1;
                continue;
            }
            // A tab can't say how deep a line is.
            if at_start && self.bytes[from..self.at].contains(&b'\t') {
                return Err(self.invalid());
            }
            return Ok(());
        }
    }

    /// The value after `place`, whose own column is `parent`. Ends right
    /// after it.
    fn block(&mut self, parent: isize, place: Place) -> Read<Value> {
        self.depth += 1;
        self.count += 1;
        if self.depth > DEEPEST || self.count > MOST {
            return Err(self.invalid());
        }
        let value = self.block_inside(parent, place);
        self.depth -= 1;
        value
    }

    fn block_inside(&mut self, parent: isize, place: Place) -> Read<Value> {
        let mut anchor = None;
        let mut is_own_line = place == Place::Start && self.column() == 0;
        loop {
            self.blanks();
            if self.ends_line() {
                let before = self.at;
                self.skip_to_content()?;
                is_own_line = true;
                let column = self.column();
                let is_list = self.is_dash() && place == Place::Key && column == parent;
                if self.at == self.bytes.len()
                    || (column <= parent && !is_list)
                    || self.is_marker(b"---")
                    || self.is_marker(b"...")
                {
                    self.at = before;
                    return Ok(self.keep(anchor, Value::Null));
                }
            }
            match self.peek(0) {
                Some(b'&') if anchor.is_none() => {
                    // `&a key: value` is the key's anchor, not the mapping's:
                    // rare, and read here as the mapping's.
                    self.at += 1;
                    anchor = Some(self.word());
                }
                Some(b'!') => {
                    self.word();
                }
                _ => break,
            }
        }
        let column = self.column();
        let may_nest = is_own_line || place == Place::Dash;
        let value = if self.is_dash() {
            if !may_nest {
                return Err(self.invalid());
            }
            self.list(column)?
        } else if matches!(self.peek(0), Some(b'|' | b'>')) {
            return self.block_text(parent).map(|text| self.keep(anchor, Value::Text(text)));
        } else if may_nest && let Some(key) = self.key()? {
            self.mapping(column, key)?
        } else {
            let value = self.scalar(Some(parent))?;
            if !self.ends_line() {
                return Err(self.invalid());
            }
            value
        };
        Ok(self.keep(anchor, value))
    }

    fn keep(&mut self, anchor: Option<&'a str>, value: Value) -> Value {
        if let Some(anchor) = anchor {
            self.anchors.insert(anchor, value.clone());
        }
        value
    }

    fn is_dash(&self) -> bool {
        self.peek(0) == Some(b'-') && self.ends_word(1)
    }

    /// To the next blank or line's end; in flows, to their signs too.
    fn word(&mut self) -> &'a str {
        let from = self.at;
        while self.peek(0).is_some_and(|byte| {
            !is_blank(byte) && !is_break(byte) && !matches!(byte, b',' | b']' | b'}')
        }) {
            self.at += 1;
        }
        &self.text[from..self.at]
    }

    fn list(&mut self, column: isize) -> Read<Value> {
        let mut items = Vec::new();
        loop {
            self.at += 1;
            items.push(self.block(column, Place::Dash)?);
            if !self.next_at(column)? {
                return Ok(Value::List(items));
            }
            if !self.is_dash() {
                // A list under a key at the key's column ends at the next key.
                return Ok(Value::List(items));
            }
        }
    }

    /// Goes to the next line said, when it is at `column`; false, going
    /// nowhere, when it is before it.
    fn next_at(&mut self, column: isize) -> Read<bool> {
        let before = self.at;
        self.skip_to_content()?;
        if self.at == self.bytes.len() || self.is_marker(b"---") || self.is_marker(b"...") {
            self.at = before;
            return Ok(false);
        }
        match self.column().cmp(&column) {
            std::cmp::Ordering::Equal => Ok(true),
            std::cmp::Ordering::Less => {
                self.at = before;
                Ok(false)
            }
            std::cmp::Ordering::Greater => Err(self.invalid()),
        }
    }

    fn mapping(&mut self, column: isize, first: String) -> Read<Value> {
        let mut pairs = Pairs::default();
        let mut key = first;
        loop {
            let value = self.block(column, Place::Key)?;
            pairs.add(key, value);
            if !self.next_at(column)? {
                return Ok(pairs.done());
            }
            if self.is_dash() {
                return Err(self.invalid());
            }
            key = self.key()?.ok_or_else(|| self.invalid())?;
        }
    }

    /// A key with its `:`, on one line; else None, going nowhere.
    fn key(&mut self) -> Read<Option<String>> {
        let from = self.at;
        let key = match self.peek(0) {
            Some(b'"' | b'\'') => {
                let key = self.quoted()?;
                if self.bytes[from..self.at].contains(&b'\n') {
                    self.at = from;
                    return Ok(None);
                }
                self.blanks();
                key
            }
            Some(b'[' | b'{') => {
                // `{{date}}: x`, in a template: what is in braces is a value.
                let (anchors, count) = (self.anchors.clone(), self.count);
                let Ok(key) = self.flow() else {
                    (self.at, self.anchors, self.count) = (from, anchors, count);
                    return Ok(None);
                };
                self.blanks();
                key.to_string()
            }
            Some(b'?') if self.ends_word(1) => return Err(self.invalid()),
            None => return Ok(None),
            Some(_) => {
                while let Some(byte) = self.peek(0) {
                    let is_comment =
                        byte == b'#' && self.at > from && is_blank(self.bytes[self.at - 1]);
                    if is_break(byte) || is_comment || (byte == b':' && self.ends_word(1)) {
                        break;
                    }
                    self.at += 1;
                }
                let key = self.text[from..self.at].trim_end_matches([' ', '\t']);
                match key.strip_prefix('*') {
                    Some(alias) => self.alias(alias)?.to_string(),
                    None => key.to_owned(),
                }
            }
        };
        if self.peek(0) == Some(b':') && self.ends_word(1) {
            self.at += 1;
            Ok(Some(key))
        } else {
            self.at = from;
            Ok(None)
        }
    }

    fn alias(&mut self, name: &str) -> Read<Value> {
        let value = self.anchors.get(name).cloned().unwrap_or(Value::Null);
        self.count += value.count();
        if self.count > MOST { Err(self.invalid()) } else { Ok(value) }
    }

    /// Anything but a block's own forms. `parent` is the column its next
    /// lines have to be past; None in a flow, where any will do.
    fn scalar(&mut self, parent: Option<isize>) -> Read<Value> {
        match self.peek(0) {
            Some(b'"' | b'\'') => self.quoted().map(Value::Text),
            Some(b'[' | b'{') => self.flow(),
            Some(b'*') => {
                self.at += 1;
                let name = self.word();
                self.alias(name)
            }
            _ => self.plain(parent),
        }
    }

    fn plain(&mut self, parent: Option<isize>) -> Read<Value> {
        let is_flow = parent.is_none();
        match self.peek(0) {
            Some(b',' | b']' | b'}' | b'#' | b'&' | b'!' | b'|' | b'>' | b'%' | b'@' | b'`') => {
                return Err(self.invalid());
            }
            Some(b'-' | b'?' | b':') if self.ends_word(1) => return Err(self.invalid()),
            _ => {}
        }
        let mut text = String::new();
        let mut lines = 0;
        loop {
            let from = self.at;
            while let Some(byte) = self.peek(0) {
                let ends = match byte {
                    b'\n' | b'\r' => true,
                    b':' => self.ends_word(1) || (is_flow && self.is_flow_sign(1)),
                    b'#' => self.at > from && is_blank(self.bytes[self.at - 1]),
                    b',' | b'[' | b']' | b'{' | b'}' => is_flow,
                    _ => false,
                };
                if ends {
                    break;
                }
                self.at += 1;
            }
            let line = &self.text[from..self.at];
            // The spaces before a comment or a line's end aren't the value's.
            let end = from + line.trim_end_matches([' ', '\t']).len();
            text.push_str(&self.text[from..end]);
            lines += 1;
            let stopped = self.peek(0);
            self.at = end;
            if !matches!(stopped, Some(b'\n' | b'\r')) {
                break;
            }
            // The next line goes on with it, when it is deeper.
            let mut blank = 0;
            loop {
                self.skip_line();
                if self.at == self.bytes.len() {
                    break;
                }
                self.at += 1;
                self.blanks();
                if !self.peek(0).is_some_and(is_break) {
                    break;
                }
                blank += 1;
            }
            let goes_on = self.at < self.bytes.len()
                && self.peek(0) != Some(b'#')
                && parent.is_none_or(|parent| self.column() > parent)
                && !(is_flow && self.is_flow_sign(0))
                && !self.is_marker(b"---")
                && !self.is_marker(b"...");
            if !goes_on {
                self.at = end;
                break;
            }
            if blank == 0 {
                text.push(' ');
            } else {
                text.extend(std::iter::repeat_n('\n', blank));
            }
        }
        Ok(if lines == 1 { core(&text) } else { Value::Text(text) })
    }

    fn is_flow_sign(&self, ahead: usize) -> bool {
        matches!(self.peek(ahead), None | Some(b',' | b'[' | b']' | b'{' | b'}'))
    }

    fn quoted(&mut self) -> Read<String> {
        let quote = self.bytes[self.at];
        self.at += 1;
        let mut out = String::new();
        loop {
            let from = self.at;
            while self.peek(0).is_some_and(|byte| {
                byte != quote && !is_break(byte) && (byte != b'\\' || quote == b'\'')
            }) {
                self.at += 1;
            }
            out.push_str(&self.text[from..self.at]);
            match self.peek(0) {
                None => return Err(self.invalid()),
                Some(b'\'') if quote == b'\'' && self.peek(1) == Some(b'\'') => {
                    out.push('\'');
                    self.at += 2;
                }
                Some(byte) if byte == quote => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    self.escape(&mut out)?;
                }
                // A line's end is a space, and an empty line is one.
                Some(_) => {
                    out.truncate(out.trim_end_matches([' ', '\t']).len());
                    let mut ends = 0;
                    while self.peek(0).is_some_and(|byte| is_break(byte) || is_blank(byte)) {
                        ends += usize::from(self.peek(0) == Some(b'\n'));
                        self.at += 1;
                    }
                    if ends < 2 {
                        out.push(' ');
                    } else {
                        out.extend(std::iter::repeat_n('\n', ends - 1));
                    }
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Read<()> {
        let rest = &self.text[self.at..];
        let Some(char) = rest.chars().next() else { return Err(self.invalid()) };
        self.at += char.len_utf8();
        out.push(match char {
            'n' => '\n',
            't' | '\t' => '\t',
            'r' => '\r',
            '0' => '\0',
            'a' => '\x07',
            'b' => '\x08',
            'e' => '\x1b',
            'f' => '\x0c',
            'v' => '\x0b',
            'N' => '\u{85}',
            '_' => '\u{a0}',
            'L' => '\u{2028}',
            'P' => '\u{2029}',
            'x' | 'u' | 'U' => {
                let digits = match char {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let mut code = self.hex(digits)?;
                // JSON says a character past the first 65,536 in two halves.
                if (0xD800..0xDC00).contains(&code) && self.text[self.at..].starts_with("\\u") {
                    self.at += 2;
                    let low = self.hex(4)?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.invalid());
                    }
                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                }
                char::from_u32(code).ok_or_else(|| self.invalid())?
            }
            '\r' | '\n' => {
                // The line goes on, with nothing between.
                while self.peek(0).is_some_and(|byte| is_blank(byte) || byte == b'\n') {
                    self.at += 1;
                }
                return Ok(());
            }
            other => other,
        });
        Ok(())
    }

    fn hex(&mut self, digits: usize) -> Read<u32> {
        let code = self.text.get(self.at..self.at + digits);
        let code = code.filter(|code| code.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let code = code.and_then(|code| u32::from_str_radix(code, 16).ok());
        self.at += if code.is_some() { digits } else { 0 };
        code.ok_or_else(|| self.invalid())
    }

    /// `|` keeps the line ends, `>` makes them spaces; `-` leaves the last
    /// one out, `+` keeps all there are.
    fn block_text(&mut self, parent: isize) -> Read<String> {
        let is_folded = self.bytes[self.at] == b'>';
        self.at += 1;
        let (mut chomp, mut depth) = (None, None);
        while let Some(byte @ (b'-' | b'+' | b'1'..=b'9')) = self.peek(0) {
            match byte {
                b'-' | b'+' => chomp = Some(byte),
                digit => depth = Some((parent.max(0)) as usize + usize::from(digit - b'0')),
            }
            self.at += 1;
        }
        if !self.ends_line() {
            return Err(self.invalid());
        }
        let mut lines: Vec<&str> = Vec::new();
        let mut end = self.at;
        while self.at < self.bytes.len() {
            let from = self.at + 1;
            let rest = &self.text[from.min(self.text.len())..];
            let line = rest.split('\n').next().unwrap_or_default();
            let is_last = from + line.len() >= self.text.len();
            let line_end = from + line.len();
            let line = line.trim_end_matches('\r');
            let spaces = line.len() - line.trim_start_matches(' ').len();
            if spaces == line.len() {
                if is_last && line.is_empty() {
                    break;
                }
                lines.push(&line[depth.unwrap_or(spaces).min(spaces)..]);
            } else {
                let depth = *depth.get_or_insert(spaces);
                if spaces < depth || (depth as isize) <= parent {
                    break;
                }
                lines.push(&line[depth..]);
                end = line_end;
            }
            self.at = line_end;
        }
        // The blank lines after it belong to it only as far as they count.
        let said = lines.iter().rposition(|line| !line.is_empty()).map_or(0, |last| last + 1);
        let blank = lines.len() - said;
        self.at = if chomp == Some(b'+') { self.at } else { end };
        let lines = &lines[..said];
        let mut out = String::new();
        if is_folded {
            let mut ends = 0;
            let mut was_deeper = true;
            for line in lines {
                if line.is_empty() {
                    ends += 1;
                    continue;
                }
                let is_deeper = line.starts_with([' ', '\t']);
                if !out.is_empty() && (is_deeper || was_deeper) {
                    ends += 1;
                }
                match ends {
                    0 if !out.is_empty() => out.push(' '),
                    ends => out.extend(std::iter::repeat_n('\n', ends)),
                }
                out.push_str(line);
                (ends, was_deeper) = (0, is_deeper);
            }
        } else {
            out = lines.join("\n");
        }
        // The text's last line may have no end to keep.
        let ends = usize::from(said > 0 && end < self.text.len());
        match chomp {
            Some(b'-') => {}
            Some(_) => out.extend(std::iter::repeat_n('\n', blank + ends)),
            None => out.extend(std::iter::repeat_n('\n', ends)),
        }
        Ok(out)
    }

    fn flow(&mut self) -> Read<Value> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(self.invalid());
        }
        let is_map = self.bytes[self.at] == b'{';
        let close = if is_map { b'}' } else { b']' };
        self.at += 1;
        let (mut items, mut pairs) = (Vec::new(), Pairs::default());
        loop {
            self.flow_blanks();
            if self.peek(0) == Some(close) {
                break;
            }
            self.count += 1;
            if self.count > MOST {
                return Err(self.invalid());
            }
            let (first, is_json) = self.flow_value()?;
            self.flow_blanks();
            // `"a":1`, as JSON has it, needs no space.
            let has_value = self.peek(0) == Some(b':')
                && (is_json || self.ends_word(1) || self.is_flow_sign(1));
            // `{{date}}` is a template's, not a mapping in a mapping's name.
            if (has_value || is_map) && matches!(first, Value::List(_) | Value::Map(_)) {
                return Err(self.invalid());
            }
            if has_value {
                self.at += 1;
                self.flow_blanks();
                let value = if self.is_flow_sign(0) && !matches!(self.peek(0), Some(b'[' | b'{')) {
                    Value::Null
                } else {
                    self.flow_value()?.0
                };
                if is_map {
                    pairs.add(first.to_string(), value);
                } else {
                    items.push(Value::Map(vec![(first.to_string(), value)]));
                }
            } else if is_map {
                pairs.add(first.to_string(), Value::Null);
            } else {
                items.push(first);
            }
            self.flow_blanks();
            match self.peek(0) {
                Some(b',') => self.at += 1,
                Some(byte) if byte == close => break,
                _ => return Err(self.invalid()),
            }
        }
        self.at += 1;
        self.depth -= 1;
        Ok(if is_map { pairs.done() } else { Value::List(items) })
    }

    /// And whether it is quoted, or in brackets.
    fn flow_value(&mut self) -> Read<(Value, bool)> {
        let mut anchor = None;
        loop {
            match self.peek(0) {
                Some(b'&') => {
                    self.at += 1;
                    anchor = Some(self.word());
                }
                Some(b'!') => {
                    self.word();
                }
                _ => break,
            }
            self.flow_blanks();
        }
        let is_json = matches!(self.peek(0), Some(b'"' | b'\'' | b'[' | b'{'));
        let value = self.scalar(None)?;
        Ok((self.keep(anchor, value), is_json))
    }

    fn flow_blanks(&mut self) {
        while let Some(byte) = self.peek(0) {
            if is_blank(byte) || is_break(byte) {
                self.at += 1;
            } else if byte == b'#' && self.at > 0 && self.bytes[self.at - 1].is_ascii_whitespace() {
                self.skip_line();
            } else {
                return;
            }
        }
    }
}

/// A mapping being read.
#[derive(Default)]
struct Pairs {
    pairs: Vec<(String, Value)>,
    at: HashMap<String, usize>,
    merged: Vec<Value>,
}

impl Pairs {
    fn add(&mut self, key: String, value: Value) {
        match value {
            Value::Map(_) if key == "<<" => self.merged.push(value),
            Value::List(items)
                if key == "<<" && items.iter().all(|item| matches!(item, Value::Map(_))) =>
            {
                self.merged.extend(items);
            }
            value => self.put(key, value),
        }
    }

    fn put(&mut self, key: String, value: Value) {
        if let Some(at) = self.at.get(&key) {
            self.pairs[*at].1 = value;
        } else {
            self.at.insert(key.clone(), self.pairs.len());
            self.pairs.push((key, value));
        }
    }

    /// With what `<<` brings in, the mapping's own keys winning.
    fn done(mut self) -> Value {
        for merged in std::mem::take(&mut self.merged) {
            let Value::Map(pairs) = merged else { continue };
            for (key, value) in pairs {
                if !self.at.contains_key(&key) {
                    self.put(key, value);
                }
            }
        }
        Value::Map(self.pairs)
    }
}

/// What a plain word is: YAML 1.2's core schema, in which `yes` is a word.
fn core(text: &str) -> Value {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return Value::Number(f64::INFINITY);
        }
        "-.inf" | "-.Inf" | "-.INF" => return Value::Number(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Value::Number(f64::NAN),
        _ => {}
    }
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if !digits.starts_with(|char: char| char.is_ascii_digit() || char == '.') {
        return Value::Text(text.to_owned());
    }
    let whole = if let Some(hex) = text.strip_prefix("0x") {
        i64::from_str_radix(hex, 16).ok().filter(|_| !hex.starts_with(['+', '-']))
    } else if let Some(octal) = text.strip_prefix("0o") {
        i64::from_str_radix(octal, 8).ok().filter(|_| !octal.starts_with(['+', '-']))
    } else {
        text.parse().ok()
    };
    if let Some(whole) = whole {
        return Value::Integer(whole);
    }
    let is_number = digits.contains(|char: char| char.is_ascii_digit())
        && digits.bytes().all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte));
    // More digits than a whole number holds stay the text they are.
    let is_whole = digits.bytes().all(|byte| byte.is_ascii_digit());
    match text.parse::<f64>() {
        Ok(number) if is_number && !is_whole => Value::Number(number),
        _ => Value::Text(text.to_owned()),
    }
}
