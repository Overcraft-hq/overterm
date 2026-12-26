//! USD as text (`.usda`).

use super::value::{Data, Fields, Layer, Link, Links, Numbers, Prim, Value, Values, Variant};
use crate::error::{Error, Result};
use crate::limits::{Job, grouped};
use crate::text::number;

/// How deep a value's own nesting goes: dictionaries in dictionaries.
const DEPTH: usize = 32;

pub(super) fn read(bytes: &[u8], job: &Job) -> Result<Layer<'static>> {
    let mut parser = Parser { bytes, at: 0, job, prims: Vec::new(), fields: Vec::new() };
    let root = parser.prim();
    if parser.layer(root).is_none() {
        job.check()?;
        if parser.prims.len() > job.limits.vertices {
            return Err(too_many(job));
        }
        let line =
            bytes[..parser.at.min(bytes.len())].iter().filter(|byte| **byte == b'\n').count();
        return Err(Error::damaged(format!(
            "This USD file is damaged: line {} can't be read.",
            grouped(line + 1)
        )));
    }
    Ok(Layer { prims: parser.prims, data: Data::Text(parser.fields) })
}

fn too_many(job: &Job) -> Error {
    let most = grouped(job.limits.vertices);
    Error::too_large(format!("Too many objects to show here: more than {most}."))
}

/// What a `}` ends.
enum Open {
    Prim(usize),
    VariantSet { prim: usize, set: String },
}

struct Parser<'a, 'j> {
    bytes: &'a [u8],
    at: usize,
    job: &'j Job<'j>,
    prims: Vec<Prim>,
    fields: Vec<Fields>,
}

/// None is what isn't USD, at `at`.
impl<'a> Parser<'a, '_> {
    fn prim(&mut self) -> usize {
        let fields = self.fields.len();
        self.fields.push(Fields::new());
        self.prims.push(Prim { fields, ..Prim::default() });
        self.prims.len() - 1
    }

    fn property(&mut self, prim: usize, name: String) -> usize {
        let next = self.fields.len();
        let fields = *self.prims[prim].properties.entry(name).or_insert(next);
        if fields == next {
            self.fields.push(Fields::new());
        }
        fields
    }

    /// Nesting kept in a list, not in calls: a file may open braces without
    /// end.
    fn layer(&mut self, root: usize) -> Option<()> {
        self.skip();
        if self.takes(b'(') {
            self.metadata(0)?;
        }
        let mut open = vec![Open::Prim(root)];
        let mut steps = 0usize;
        while let Some(inner) = open.last() {
            self.job.every(steps).ok()?;
            steps += 1;
            self.skip();
            let prim = match inner {
                Open::VariantSet { prim, set } => {
                    let (prim, set) = (*prim, set.clone());
                    if self.takes(b'}') {
                        open.pop();
                        continue;
                    }
                    let name = self.string()?;
                    let made = self.body(&mut open)?;
                    self.prims[prim].variants.push(Variant { set, name, prim: made });
                    continue;
                }
                Open::Prim(prim) => *prim,
            };
            if self.at >= self.bytes.len() {
                return (open.len() == 1).then_some(());
            }
            if open.len() > 1 && self.takes(b'}') {
                open.pop();
                continue;
            }
            if self.prims.len() > self.job.limits.vertices {
                return None;
            }
            let start = self.at;
            match self.word()? {
                specifier @ (b"def" | b"over" | b"class") => {
                    self.skip();
                    let mut kind = String::new();
                    if !self.is_at_string() {
                        kind = self.name()?;
                        self.skip();
                    }
                    let name = self.string()?;
                    let made = self.body(&mut open)?;
                    let fields = &mut self.fields[self.prims[made].fields];
                    let specifier = String::from_utf8_lossy(specifier).into_owned();
                    fields.insert("specifier".into(), Value::Text(specifier));
                    if !kind.is_empty() {
                        fields.insert("typeName".into(), Value::Text(kind));
                    }
                    self.prims[prim].add_child(name, made);
                }
                b"variantSet" => {
                    self.skip();
                    let set = self.string()?;
                    self.skip();
                    self.takes(b'=').then_some(())?;
                    self.skip();
                    self.takes(b'{').then_some(())?;
                    open.push(Open::VariantSet { prim, set });
                }
                b"reorder" if self.is_list_of_names() => {}
                _ => {
                    self.at = start;
                    self.declaration(prim)?;
                }
            }
        }
        None
    }

    /// `reorder nameChildren = [..]`, but not `reorder rel a = ..`.
    fn is_list_of_names(&mut self) -> bool {
        let start = self.at;
        self.skip();
        let is = matches!(self.word(), Some(b"nameChildren" | b"properties" | b"rootPrims"));
        self.skip();
        if is && self.takes(b'=') {
            self.skip();
            if self.value(0).is_some() {
                return true;
            }
        }
        self.at = start;
        false
    }

    /// A prim's or a variant's `( metadata ) {`.
    fn body(&mut self, open: &mut Vec<Open>) -> Option<usize> {
        let prim = self.prim();
        self.skip();
        if self.takes(b'(') {
            self.metadata(self.prims[prim].fields)?;
            self.skip();
        }
        self.takes(b'{').then_some(())?;
        open.push(Open::Prim(prim));
        Some(prim)
    }

    /// An attribute or a relationship.
    fn declaration(&mut self, prim: usize) -> Option<()> {
        let mut edit = None;
        let kind = loop {
            self.skip();
            match self.word()? {
                b"custom" | b"uniform" | b"varying" | b"config" => {}
                word @ (b"prepend" | b"append" | b"add" | b"delete" | b"reorder") => {
                    edit = Some(word);
                }
                word => break word,
            }
        };
        self.skip();
        if self.takes(b'[') {
            self.skip();
            self.takes(b']').then_some(())?;
            self.skip();
        }
        let name = self.name()?;
        let (name, part) = match name.rsplit_once('.') {
            Some((name, part)) => (name.to_string(), part.to_string()),
            None => (name, String::new()),
        };
        let fields = self.property(prim, name);
        self.skip();
        if self.takes(b'=') {
            self.skip();
            let (key, value) = if part == "timeSamples" {
                ("timeSamples", self.samples()?)
            } else {
                let value = self.value(0)?;
                match (kind, &*part) {
                    (b"rel", _) => ("targetPaths", Value::Links(edited(edit, value))),
                    (_, "connect") => ("connectionPaths", Value::Links(edited(edit, value))),
                    (_, "" | "default") => ("default", value),
                    _ => ("", value),
                }
            };
            self.store(fields, key, value);
            self.skip();
        }
        if self.takes(b'(') {
            self.metadata(fields)?;
        }
        Some(())
    }

    fn store(&mut self, fields: usize, key: &str, value: Value) {
        if key.is_empty() || value == Value::Other {
            return;
        }
        let fields = &mut self.fields[fields];
        // "prepend" and "append" of one list come one after the other.
        if let (Some(Value::Links(known)), Value::Links(more)) = (fields.get_mut(key), &value) {
            if more.explicit.is_some() {
                known.explicit.clone_from(&more.explicit);
            }
            known.prepended.extend(more.prepended.iter().cloned());
            known.appended.extend(more.appended.iter().cloned());
            known.deleted.extend(more.deleted.iter().cloned());
            return;
        }
        fields.insert(key.into(), value);
    }

    /// What stands between brackets after a name, past its end.
    fn metadata(&mut self, fields: usize) -> Option<()> {
        loop {
            self.skip();
            if self.takes(b')') {
                return Some(());
            }
            if self.takes(b',') {
                continue;
            }
            if self.is_at_string() {
                self.string()?;
                continue;
            }
            let mut key = self.word()?;
            let mut edit = None;
            if let b"prepend" | b"append" | b"add" | b"delete" | b"reorder" = key {
                edit = Some(key);
                self.skip();
                key = self.word()?;
            }
            self.skip();
            self.takes(b'=').then_some(())?;
            self.skip();
            let value = self.value(0)?;
            match key {
                b"references" | b"payload" | b"specializes" | b"inherits" => {
                    let key = match key {
                        b"references" => "references",
                        b"payload" => "payload",
                        b"specializes" => "specializes",
                        _ => "inheritPaths",
                    };
                    self.store(fields, key, Value::Links(edited(edit, value)));
                }
                b"variants" => self.store(fields, "variantSelection", value),
                _ if edit.is_some() => {}
                _ => self.store(fields, &String::from_utf8_lossy(key), value),
            }
        }
    }

    /// `{ 0: value, 1: value }`: the earliest one's value.
    fn samples(&mut self) -> Option<Value> {
        self.takes(b'{').then_some(())?;
        let mut first: Option<(f64, Value)> = None;
        loop {
            self.skip();
            if self.takes(b'}') {
                return Some(first.map_or(Value::Other, |(_, value)| value));
            }
            if self.takes(b',') {
                continue;
            }
            let time = number(self.number_word()?)?;
            self.skip();
            self.takes(b':').then_some(())?;
            self.skip();
            let value = self.value(0)?;
            if value != Value::Blocked && first.as_ref().is_none_or(|(known, _)| time < *known) {
                first = Some((time, value));
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > DEPTH {
            return None;
        }
        match self.peek()? {
            b'[' => {
                self.at += 1;
                self.array(depth)
            }
            b'(' => {
                let start = self.at;
                let mut exact = Vec::new();
                if self.tuple(&mut |value| exact.push(value)).is_some() {
                    return Some(Value::Tuple(exact));
                }
                // One of strings, or of anything else.
                self.at = start + 1;
                self.group(b')', depth)?;
                Some(Value::Other)
            }
            b'{' => {
                self.at += 1;
                self.dictionary(depth)
            }
            b'"' | b'\'' => self.string().map(Value::Text),
            b'@' => {
                let asset = self.asset()?;
                self.skip();
                let path = if self.peek() == Some(b'<') { Some(self.path()?) } else { None };
                self.offset()?;
                Some(match path {
                    None => Value::Asset(asset),
                    Some(path) => Value::Links(one(Link { asset, path, from: 0 })),
                })
            }
            b'<' => {
                let path = self.path()?;
                self.offset()?;
                Some(Value::Links(one(Link { path, ..Link::default() })))
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => number(self.number_word()?).map(Value::Number),
            _ => Some(match self.word()? {
                b"None" => Value::Blocked,
                b"true" => Value::Bool(true),
                b"false" => Value::Bool(false),
                word => match number(word) {
                    Some(value) => Value::Number(value),
                    None => Value::Text(String::from_utf8_lossy(word).into_owned()),
                },
            }),
        }
    }

    /// `(offset = 10; scale = 2)` after a file or a prim. Times aren't read.
    fn offset(&mut self) -> Option<()> {
        let start = self.at;
        self.skip();
        if !self.takes(b'(') {
            self.at = start;
            return Some(());
        }
        // Kept nowhere.
        let nowhere = self.fields.len();
        self.fields.push(Fields::new());
        self.metadata(nowhere)?;
        self.fields.truncate(nowhere);
        Some(())
    }

    /// Past anything up to `end`.
    fn group(&mut self, end: u8, depth: usize) -> Option<()> {
        loop {
            self.skip();
            if self.takes(end) {
                return Some(());
            }
            if !self.takes(b',') {
                self.value(depth + 1)?;
            }
        }
    }

    /// Numbers between brackets, and brackets in them, in their order.
    fn tuple(&mut self, each: &mut impl FnMut(f64)) -> Option<()> {
        let mut depth = 0usize;
        loop {
            self.skip();
            match self.peek()? {
                b'(' => {
                    depth += 1;
                    self.at += 1;
                }
                b')' => {
                    self.at += 1;
                    depth -= 1;
                    if depth == 0 {
                        return Some(());
                    }
                }
                b',' => self.at += 1,
                _ => each(number(self.number_word()?)?),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Option<Value> {
        self.skip();
        match self.peek()? {
            b']' => {
                self.at += 1;
                Some(Value::Numbers(Numbers { width: 1, values: Values::Whole(Vec::new()) }))
            }
            b'(' | b'+' | b'-' | b'.' | b'0'..=b'9' | b'i' | b'n' => {
                let start = self.at;
                self.numbers().or_else(|| {
                    self.at = start;
                    self.mixed(depth)
                })
            }
            _ => self.mixed(depth),
        }
    }

    fn numbers(&mut self) -> Option<Value> {
        // Said by their count, this is what a mesh's largest array holds.
        let most = self.job.limits.vertices.saturating_mul(4);
        let mut values = Values::Whole(Vec::new());
        let mut width = 0;
        let mut steps = 0usize;
        loop {
            steps += 1;
            self.job.every(steps).ok()?;
            self.skip();
            match self.peek()? {
                b']' => {
                    self.at += 1;
                    return Some(Value::Numbers(Numbers { width, values }));
                }
                b',' => {
                    self.at += 1;
                    continue;
                }
                b'(' => {
                    let before = values.len();
                    self.tuple(&mut |value| values.push(value))?;
                    let this = values.len() - before;
                    if width == 0 {
                        width = this;
                    }
                    if this == 0 || this != width {
                        return None;
                    }
                }
                _ => {
                    if width > 1 {
                        return None;
                    }
                    width = 1;
                    values.push(number(self.number_word()?)?);
                }
            }
            if values.len() > most {
                return None;
            }
        }
    }

    /// Strings, files, prims.
    fn mixed(&mut self, depth: usize) -> Option<Value> {
        let mut words = Vec::new();
        let mut links = Vec::new();
        loop {
            self.skip();
            if self.takes(b']') {
                break;
            }
            if self.takes(b',') {
                continue;
            }
            match self.value(depth + 1)? {
                Value::Text(word) => words.push(word),
                Value::Asset(asset) => links.push(Link { asset, ..Link::default() }),
                Value::Links(more) => links.extend(more.explicit.unwrap_or_default()),
                _ => {}
            }
        }
        Some(if links.is_empty() {
            Value::Words(words)
        } else {
            Value::Links(Links { explicit: Some(links), ..Links::default() })
        })
    }

    /// `{ string a = "b" }`, past its end.
    fn dictionary(&mut self, depth: usize) -> Option<Value> {
        let mut out = Vec::new();
        loop {
            self.skip();
            if self.takes(b'}') {
                return Some(Value::Map(out));
            }
            if self.takes(b',') {
                continue;
            }
            // Its type.
            self.word()?;
            self.skip();
            if self.takes(b'[') {
                self.skip();
                self.takes(b']').then_some(())?;
                self.skip();
            }
            let name = if self.is_at_string() { self.string()? } else { self.name()? };
            self.skip();
            self.takes(b'=').then_some(())?;
            self.skip();
            out.push((name, self.value(depth + 1)?));
        }
    }

    // Words.

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn takes(&mut self, byte: u8) -> bool {
        let is = self.peek() == Some(byte);
        self.at += usize::from(is);
        is
    }

    /// Past spaces, line ends, semicolons and comments.
    fn skip(&mut self) {
        let bytes = self.bytes;
        let past = |at: usize, wanted: &dyn Fn(u8) -> bool| {
            bytes[at..]
                .iter()
                .position(|byte| wanted(*byte))
                .map_or(bytes.len(), |found| at + found)
        };
        loop {
            match bytes.get(self.at..).unwrap_or_default() {
                [b' ' | b'\t' | b'\r' | b'\n' | b';', ..] => self.at += 1,
                [b'#', ..] | [b'/', b'/', ..] => self.at = past(self.at, &|byte| byte == b'\n'),
                [b'/', b'*', ..] => {
                    let rest = &bytes[self.at + 2..];
                    let end = rest.windows(2).position(|pair| pair == b"*/");
                    self.at = end.map_or(bytes.len(), |end| self.at + end + 4);
                }
                _ => return,
            }
        }
    }

    fn while_in(&mut self, wanted: impl Fn(u8) -> bool) -> Option<&'a [u8]> {
        let rest = self.bytes.get(self.at..)?;
        let length = rest.iter().position(|byte| !wanted(*byte)).unwrap_or(rest.len());
        self.at += length;
        (length > 0).then(|| &rest[..length])
    }

    /// A type, a keyword, a property's name with its parts.
    fn word(&mut self) -> Option<&'a [u8]> {
        self.while_in(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'.') || byte >= 0x80
        })
    }

    fn name(&mut self) -> Option<String> {
        self.word().map(|word| String::from_utf8_lossy(word).into_owned())
    }

    fn number_word(&mut self) -> Option<&'a [u8]> {
        self.while_in(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    }

    fn is_at_string(&self) -> bool {
        matches!(self.peek(), Some(b'"' | b'\''))
    }

    fn string(&mut self) -> Option<String> {
        let quote = self.peek().filter(|_| self.is_at_string())?;
        let rest = &self.bytes[self.at..];
        let quotes = if rest.starts_with(&[quote; 3]) { 3 } else { 1 };
        let mut at = quotes;
        let mut out = Vec::new();
        loop {
            match rest.get(at)? {
                b'\\' => {
                    out.push(match rest.get(at + 1)? {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        other => *other,
                    });
                    at += 2;
                }
                b'\n' if quotes == 1 => return None,
                byte if *byte == quote && rest[at..].starts_with(&vec![quote; quotes]) => break,
                byte => {
                    out.push(*byte);
                    at += 1;
                }
            }
        }
        self.at += at + quotes;
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    /// `@a@`, or `@@@a@b@@@` for one with the sign in it.
    fn asset(&mut self) -> Option<String> {
        let rest = &self.bytes[self.at..];
        let sign: &[u8] = if rest.starts_with(b"@@@") { b"@@@" } else { b"@" };
        let inner = rest.get(sign.len()..)?;
        let end = inner.windows(sign.len()).position(|part| part == sign)?;
        self.at += end + sign.len() * 2;
        Some(String::from_utf8_lossy(&inner[..end]).into_owned())
    }

    /// `</a/prim.property>`.
    fn path(&mut self) -> Option<String> {
        self.at += 1;
        let rest = &self.bytes[self.at..];
        let end = rest.iter().position(|byte| matches!(byte, b'>' | b'\n'))?;
        self.at += end;
        self.takes(b'>').then(|| String::from_utf8_lossy(&rest[..end]).into_owned())
    }
}

fn one(link: Link) -> Links {
    Links { explicit: Some(vec![link]), ..Links::default() }
}

/// A list with the word before it: `prepend`, `delete`, or none.
fn edited(edit: Option<&[u8]>, value: Value) -> Links {
    let links = value.links().explicit.unwrap_or_default();
    match edit {
        None => Links { explicit: Some(links), ..Links::default() },
        Some(b"prepend") => Links { prepended: links, ..Links::default() },
        Some(b"append" | b"add") => Links { appended: links, ..Links::default() },
        Some(b"delete") => Links { deleted: links, ..Links::default() },
        Some(_) => Links::default(),
    }
}
