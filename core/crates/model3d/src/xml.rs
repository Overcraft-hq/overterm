//! XML's tags and their attributes, one at a time, straight off the bytes: a
//! 3MF's million triangles are a million elements. No document type at all
//! (3MF forbids one, and it is where outside files and entities that grow
//! without end come from) and no element deeper than the cap.

use std::borrow::Cow;
use std::ops::Range;

use crate::error::{Error, Result};
use crate::text::{integer, number, says};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    Open,
    Close,
    End,
}

pub(crate) struct Xml<'a> {
    bytes: &'a [u8],
    at: usize,
    most: usize,
    pub depth: usize,
    /// The element's name without its prefix.
    pub name: &'a [u8],
    /// Its attributes' places: each name's and value's.
    attributes: Vec<(Range<usize>, Range<usize>)>,
    /// `<a/>`: its close comes next.
    closes: bool,
}

/// The document as UTF-8, which it nearly always is already.
pub(crate) fn utf8(bytes: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    let wide = |read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> =
            bytes[2..].as_chunks::<2>().0.iter().map(|pair| read(*pair)).collect();
        Cow::Owned(String::from_utf16_lossy(&units).into_bytes())
    };
    match &*bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => bytes,
    }
}

fn damaged() -> Error {
    Error::damaged("This 3MF file is damaged: its model isn't well-formed XML.")
}

impl<'a> Xml<'a> {
    pub fn new(bytes: &'a [u8], most: usize) -> Self {
        Self { bytes, at: 0, most, depth: 0, name: &[], attributes: Vec::new(), closes: false }
    }

    pub fn next(&mut self) -> Result<Event> {
        if std::mem::take(&mut self.closes) {
            self.depth -= 1;
            return Ok(Event::Close);
        }
        loop {
            let rest = &self.bytes[self.at..];
            self.at += rest.iter().position(|byte| *byte == b'<').unwrap_or(rest.len());
            let Some(mark) = self.bytes.get(self.at + 1) else {
                return if self.depth == 0 { Ok(Event::End) } else { Err(damaged()) };
            };
            match mark {
                b'?' => self.past(2, b"?>")?,
                b'!' if self.bytes[self.at..].starts_with(b"<!--") => self.past(4, b"-->")?,
                b'!' if self.bytes[self.at..].starts_with(b"<![CDATA[") => self.past(9, b"]]>")?,
                b'!' => {
                    return Err(Error::unsupported(
                        "This 3MF file declares a document type, which 3MF forbids. It wasn't read.",
                    ));
                }
                b'/' => {
                    self.at += 2;
                    self.name = &self.bytes[self.name_here()?];
                    self.skip_space();
                    if self.bytes.get(self.at) != Some(&b'>') || self.depth == 0 {
                        return Err(damaged());
                    }
                    self.at += 1;
                    self.depth -= 1;
                    return Ok(Event::Close);
                }
                _ => {
                    self.at += 1;
                    self.name = &self.bytes[self.name_here()?];
                    self.read_attributes()?;
                    self.depth += 1;
                    if self.depth > self.most {
                        return Err(Error::too_large(format!(
                            "This 3MF file nests its elements too deep to read (more than {}).",
                            self.most
                        )));
                    }
                    return Ok(Event::Open);
                }
            }
        }
    }

    pub fn is(&self, name: &str) -> bool {
        says(self.name, name)
    }

    pub fn string(&self, attribute: &str) -> Option<String> {
        let text = String::from_utf8_lossy(self.raw(attribute)?);
        if !text.contains('&') {
            return Some(text.into_owned());
        }
        let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
        Some(text.replace("&apos;", "'").replace("&amp;", "&"))
    }

    pub fn integer(&self, attribute: &str) -> Option<i64> {
        self.raw(attribute).and_then(integer)
    }

    pub fn number(&self, attribute: &str) -> Option<f64> {
        self.raw(attribute).and_then(number)
    }

    fn raw(&self, attribute: &str) -> Option<&'a [u8]> {
        self.attributes
            .iter()
            .find(|(name, _)| says(&self.bytes[name.clone()], attribute))
            .map(|(_, value)| &self.bytes[value.clone()])
    }

    /// Past what `opening` bytes from here began and `end` ends.
    fn past(&mut self, opening: usize, end: &[u8]) -> Result<()> {
        let from = (self.at + opening).min(self.bytes.len());
        let found = self.bytes[from..].windows(end.len()).position(|window| window == end);
        self.at = from + found.ok_or_else(damaged)? + end.len();
        Ok(())
    }

    fn skip_space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    /// A name, past its prefix (`p:path`, `path`).
    fn name_here(&mut self) -> Result<Range<usize>> {
        let mut start = self.at;
        while let Some(byte) = self.bytes.get(self.at) {
            match byte {
                0..=0x20 | b'=' | b'>' | b'/' | b'"' | b'\'' | b'<' => break,
                b':' => start = self.at + 1,
                _ => {}
            }
            self.at += 1;
        }
        if self.at > start { Ok(start..self.at) } else { Err(damaged()) }
    }

    fn read_attributes(&mut self) -> Result<()> {
        self.attributes.clear();
        loop {
            self.skip_space();
            match self.bytes[self.at..] {
                [b'>', ..] => {
                    self.at += 1;
                    return Ok(());
                }
                [b'/', b'>', ..] => {
                    self.at += 2;
                    self.closes = true;
                    return Ok(());
                }
                _ => {}
            }
            let name = self.name_here()?;
            self.skip_space();
            if self.bytes.get(self.at) != Some(&b'=') {
                return Err(damaged());
            }
            self.at += 1;
            self.skip_space();
            let quote = *self
                .bytes
                .get(self.at)
                .filter(|byte| matches!(byte, b'"' | b'\''))
                .ok_or_else(damaged)?;
            let start = self.at + 1;
            let length =
                self.bytes[start..].iter().position(|byte| *byte == quote).ok_or_else(damaged)?;
            if self.attributes.len() >= 256 {
                return Err(damaged());
            }
            self.attributes.push((name, start..start + length));
            self.at = start + length + 1;
        }
    }
}
