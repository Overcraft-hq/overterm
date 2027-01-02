//! STEP's text (ISO 10303-21): entities by number, each parsed when asked
//! for. A file of a million of them is indexed in one pass.

use std::collections::HashMap;

use crate::error::{Error, Result};
use crate::limits::Job;

/// One thing an entity says. Its text is as the file has it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value<'a> {
    Entity(u64),
    Number(f64),
    Text(&'a [u8]),
    /// `.T.`, `.UNSPECIFIED.`, without its dots.
    Word(&'a [u8]),
    List(Vec<Value<'a>>),
    /// `LENGTH_MEASURE(2.5)`.
    Typed(&'a [u8], Vec<Value<'a>>),
    /// `$` and `*`.
    Nothing,
}

impl<'a> Value<'a> {
    pub fn entity(&self) -> Option<u64> {
        if let Self::Entity(id) = self { Some(*id) } else { None }
    }

    /// A number, one with its measure's name too.
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Typed(_, inner) => inner.first()?.number(),
            _ => None,
        }
    }

    pub fn list(&self) -> Option<&[Value<'a>]> {
        match self {
            Self::List(list) => Some(list),
            Self::Typed(_, inner) => inner.first()?.list(),
            _ => None,
        }
    }

    pub fn is_true(&self) -> bool {
        matches!(self, Self::Word(b"T"))
    }

    /// Entities of a list, or the one named alone.
    pub fn entities(&self) -> Vec<u64> {
        match self {
            Self::Entity(id) => vec![*id],
            Self::List(list) => list.iter().filter_map(Self::entity).collect(),
            _ => Vec::new(),
        }
    }

    pub fn text(&self) -> Option<String> {
        if let Self::Text(raw) = self { Some(decoded(raw)) } else { None }
    }
}

/// An entity: a name and what it says, or several of them, each a part.
#[derive(Debug, Clone, Default)]
pub(super) struct Record<'a> {
    parts: Vec<(&'a [u8], Vec<Value<'a>>)>,
}

impl<'a> Record<'a> {
    pub fn name(&self) -> &'a [u8] {
        if let [(name, _)] = &*self.parts { name } else { b"" }
    }

    pub fn part(&self, name: &str) -> Option<&[Value<'a>]> {
        let part = self.parts.iter().find(|(own, _)| *own == name.as_bytes())?;
        Some(&part.1)
    }

    pub fn has(&self, name: &str) -> bool {
        self.part(name).is_some()
    }

    /// What a plain entity says at `at`.
    pub fn at(&self, at: usize) -> &Value<'a> {
        match &*self.parts {
            [(_, values)] => values.get(at).unwrap_or(&Value::Nothing),
            _ => &Value::Nothing,
        }
    }

    pub fn entity(&self, at: usize) -> Option<u64> {
        self.at(at).entity()
    }

    pub fn number(&self, at: usize) -> Option<f64> {
        self.at(at).number()
    }
}

pub(super) struct File<'a> {
    bytes: &'a [u8],
    places: HashMap<u64, u32>,
    /// Entities by name, in the file's order.
    named: HashMap<&'a [u8], Vec<u64>>,
    depth: usize,
}

impl<'a> File<'a> {
    pub fn new(bytes: &'a [u8], job: &Job) -> Result<Self> {
        let mut file = Self {
            bytes,
            places: HashMap::with_capacity(bytes.len() / 60),
            named: HashMap::new(),
            depth: job.limits.depth,
        };
        let mut at = 0;
        let mut steps = 0usize;
        while at < bytes.len() {
            job.every(steps)?;
            steps += 1;
            let mut words = Words { bytes, at };
            words.skip_blank();
            let start = words.at;
            if let Some(Word::Entity(id)) = words.next()
                && words.takes(b'=')
            {
                let body = words.at;
                match words.next() {
                    Some(Word::Name(name)) => file.named.entry(name).or_default().push(id),
                    Some(Word::Mark(b'(')) => {
                        // Every part's name, each followed by its own list.
                        let mut deep = 1;
                        while deep > 0 {
                            match words.next() {
                                Some(Word::Mark(b'(')) => deep += 1,
                                Some(Word::Mark(b')')) => deep -= 1,
                                Some(Word::Name(name)) if deep == 1 => {
                                    file.named.entry(name).or_default().push(id);
                                }
                                Some(Word::Mark(b';')) | None => break,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                file.places.insert(id, body as u32);
            }
            // On to the next statement, from where this one starts or is.
            words.at = words.at.max(start);
            loop {
                match words.next() {
                    Some(Word::Mark(b';')) | None => break,
                    _ => steps += 1,
                }
            }
            at = words.at.max(start + 1);
        }
        if file.places.is_empty() {
            return Err(Error::damaged("This STEP file is damaged: it has no data."));
        }
        Ok(file)
    }

    pub fn of_name(&self, name: &str) -> &[u64] {
        self.named.get(name.as_bytes()).map_or(&[], Vec::as_slice)
    }

    pub fn record(&self, id: u64) -> Option<Record<'a>> {
        let mut words = Words { bytes: self.bytes, at: *self.places.get(&id)? as usize };
        match words.next()? {
            Word::Name(name) => {
                let values = if words.takes(b'(') { self.list(&mut words, 0)? } else { Vec::new() };
                Some(Record { parts: vec![(name, values)] })
            }
            Word::Mark(b'(') => {
                let mut parts = Vec::new();
                while let Word::Name(name) = words.next()? {
                    let values =
                        if words.takes(b'(') { self.list(&mut words, 0)? } else { Vec::new() };
                    parts.push((name, values));
                }
                Some(Record { parts })
            }
            _ => None,
        }
    }

    /// Values up to the bracket that closes them.
    fn list(&self, words: &mut Words<'a>, depth: usize) -> Option<Vec<Value<'a>>> {
        if depth > self.depth {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let value = match words.next()? {
                Word::Mark(b')') => return Some(out),
                Word::Mark(b',') => continue,
                Word::Mark(b'(') => Value::List(self.list(words, depth + 1)?),
                Word::Mark(b'$' | b'*') => Value::Nothing,
                Word::Mark(_) => return None,
                Word::Entity(id) => Value::Entity(id),
                Word::Number(number) => Value::Number(number),
                Word::Text(text) => Value::Text(text),
                Word::Enumerated(word) => Value::Word(word),
                Word::Name(name) => {
                    if !words.takes(b'(') {
                        return None;
                    }
                    Value::Typed(name, self.list(words, depth + 1)?)
                }
            };
            out.push(value);
        }
    }
}

enum Word<'a> {
    Entity(u64),
    Number(f64),
    Text(&'a [u8]),
    Enumerated(&'a [u8]),
    Name(&'a [u8]),
    Mark(u8),
}

struct Words<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Words<'a> {
    fn skip_blank(&mut self) {
        while let Some(byte) = self.bytes.get(self.at) {
            if byte.is_ascii_whitespace() || *byte == 0 {
                self.at += 1;
            } else if self.bytes[self.at..].starts_with(b"/*") {
                let rest = &self.bytes[self.at + 2..];
                let end = rest.windows(2).position(|pair| pair == b"*/");
                self.at += end.map_or(rest.len() + 2, |end| end + 4);
            } else {
                break;
            }
        }
    }

    fn takes(&mut self, mark: u8) -> bool {
        self.skip_blank();
        let is = self.bytes.get(self.at) == Some(&mark);
        self.at += usize::from(is);
        is
    }

    fn run(&mut self, is_in: impl Fn(&u8) -> bool) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        let end = rest.iter().position(|byte| !is_in(byte)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    fn next(&mut self) -> Option<Word<'a>> {
        self.skip_blank();
        let first = *self.bytes.get(self.at)?;
        Some(match first {
            b'#' => {
                self.at += 1;
                let digits = self.run(u8::is_ascii_digit);
                let id = std::str::from_utf8(digits).ok()?.parse().unwrap_or(u64::MAX);
                Word::Entity(id)
            }
            b'\'' => {
                self.at += 1;
                let start = self.at;
                // A quote inside is said twice.
                loop {
                    self.run(|byte| *byte != b'\'');
                    let end = self.at.min(self.bytes.len());
                    self.at = (end + 1).min(self.bytes.len());
                    if self.bytes.get(self.at) != Some(&b'\'') {
                        return Some(Word::Text(&self.bytes[start..end]));
                    }
                    self.at += 1;
                }
            }
            b'"' => {
                self.at += 1;
                let text = self.run(|byte| *byte != b'"');
                self.at = (self.at + 1).min(self.bytes.len());
                Word::Text(text)
            }
            b'.' if self.bytes.get(self.at + 1).is_some_and(u8::is_ascii_alphabetic) => {
                self.at += 1;
                let word = self.run(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
                if self.bytes.get(self.at) == Some(&b'.') {
                    self.at += 1;
                }
                Word::Enumerated(word)
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let word =
                    self.run(|byte| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'E' | b'e'));
                Word::Number(crate::text::number(word).unwrap_or(f64::NAN))
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'!' | b'_' => {
                self.at += 1;
                let start = self.at - 1;
                self.run(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-');
                Word::Name(&self.bytes[start..self.at])
            }
            mark => {
                self.at += 1;
                Word::Mark(mark)
            }
        })
    }
}

/// A string's own marks undone: `''`, `\S\`, `\X\`, `\X2\`…`\X0\`, `\X4\`.
/// One with none of them that is UTF-8 is taken as that.
fn decoded(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut rest = raw;
    let hex = |digits: &[u8]| {
        std::str::from_utf8(digits).ok().and_then(|digits| u32::from_str_radix(digits, 16).ok())
    };
    while let Some(&first) = rest.first() {
        if let Some(after) = rest.strip_prefix(b"''") {
            out.push('\'');
            rest = after;
        } else if let Some(after) = rest.strip_prefix(b"\\\\") {
            out.push('\\');
            rest = after;
        } else if let Some(after) = rest.strip_prefix(b"\\S\\")
            && let Some((byte, after)) = after.split_first()
        {
            out.push(char::from(byte.wrapping_add(128)));
            rest = after;
        } else if let Some(after) = rest.strip_prefix(b"\\X\\")
            && let Some(code) = after.get(..2).and_then(hex)
        {
            out.extend(char::from_u32(code));
            rest = &after[2..];
        } else if rest.starts_with(b"\\X2\\") || rest.starts_with(b"\\X4\\") {
            let wide = if rest[2] == b'2' { 4 } else { 8 };
            let inner = &rest[4..];
            let end = inner.windows(4).position(|part| part == b"\\X0\\").unwrap_or(inner.len());
            let codes: Vec<u32> = inner[..end].chunks(wide).filter_map(hex).collect();
            if wide == 4 {
                let units = codes.iter().map(|code| *code as u16);
                out.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')));
            } else {
                out.extend(codes.iter().filter_map(|code| char::from_u32(*code)));
            }
            rest = &inner[(end + 4).min(inner.len())..];
        } else {
            let plain = rest[1..].iter().position(|byte| matches!(byte, b'\'' | b'\\'));
            let end = if matches!(first, b'\'' | b'\\') {
                1
            } else {
                plain.map_or(rest.len(), |at| at + 1)
            };
            out.push_str(&String::from_utf8_lossy(&rest[..end]));
            rest = &rest[end..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_reader::Cancel;

    use crate::limits::Limits;
    use crate::siblings::NoSiblings;

    fn with<T>(text: &str, then: impl FnOnce(&File) -> T) -> T {
        let (limits, cancel) = (Limits::default(), Cancel::new());
        let job = Job { limits: &limits, siblings: &NoSiblings, cancel: &cancel };
        then(&File::new(text.as_bytes(), &job).expect("a file"))
    }

    #[test]
    fn entities_are_found_whatever_their_layout() {
        let text = "ISO-10303-21;HEADER;FILE_NAME('a;#9=X(1)','');ENDSEC;DATA;
            #1 = CARTESIAN_POINT ( 'it''s; #7=Y()', ( 1., -2.5E1 , .5 ) ) ; /* #8=Z(); */
            #2=(A(1)B((#1,#3),.T.,$)LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1));
            ENDSEC;END-ISO-10303-21;";
        with(text, |file| {
            let point = file.record(1).expect("the first");
            assert_eq!(point.name(), b"CARTESIAN_POINT");
            assert_eq!(point.at(0).text().as_deref(), Some("it's; #7=Y()"));
            let numbers: Vec<_> = point.at(1).list().unwrap().iter().map(Value::number).collect();
            assert_eq!(numbers, [Some(1.0), Some(-25.0), Some(0.5)]);
            let complex = file.record(2).expect("the second");
            assert_eq!(complex.part("B").unwrap()[0].entities(), [1, 3]);
            assert!(complex.part("B").unwrap()[1].is_true());
            assert_eq!(complex.part("LENGTH_MEASURE_WITH_UNIT").unwrap()[0].number(), Some(25.4));
            assert_eq!(file.of_name("B"), [2]);
            for missing in [7, 8, 9] {
                assert!(file.record(missing).is_none());
            }
        });
    }

    #[test]
    fn names_are_read_in_any_script() {
        for (raw, text) in [
            (&b"Ba\\X\\DFe"[..], "Baße"),
            (b"\\X2\\0131015F\\X0\\k", "ışk"),
            (b"\\X4\\0001F600\\X0\\", "😀"),
            (b"\\S\\d", "ä"),
            ("dişli".as_bytes(), "dişli"),
            (b"a\\b", "a\\b"),
            (b"\\X2\\01", "\u{1}"),
        ] {
            assert_eq!(decoded(raw), text);
        }
    }
}
