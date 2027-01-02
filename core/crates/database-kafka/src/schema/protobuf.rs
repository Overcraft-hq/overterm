//! Protobuf, as Confluent's serializer writes it after the five-byte header
//! (Swift's `KafkaProtobuf`): the message indexes — which message of the
//! schema's file — then the message's wire bytes. The schema is the `.proto`
//! text the registry holds, read here for what decoding needs: messages,
//! nested ones, enums, fields, oneofs and maps; options, services and
//! extensions skipped. When it can't be read, the bytes are decoded by field
//! numbers alone, and said so. Pure.
//!
//! Not `overterm_api::protobuf`: that one reads compiled descriptors (protoc's
//! or a server's reflection) and maps to proto3's JSON; the registry gives
//! `.proto` text, and the Swift app shows a value its own way — 64-bit
//! numbers as numbers, unknown fields by number, a nested message guessed.

use std::collections::HashMap;

use super::json::{DEPTH, Failure, ITEMS, Json, SCHEMA_PARTS, SCHEMA_TEXT, fail};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldType {
    /// A scalar's name (`int32`, `string`…) or a type's name as written.
    pub name: String,
    /// The message the field is declared in: where its name resolves from.
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub number: i64,
    pub field_type: FieldType,
    pub repeated: bool,
    /// A map's key and value types: written as a repeated entry message.
    pub map: Option<(FieldType, FieldType)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub name: String,
    pub fields: HashMap<i64, Field>,
    /// Nested messages, in the order they are declared: the message indexes
    /// count them.
    pub nested: Vec<String>,
}

/// Every type the schema and its references declare, by full name
/// (`.pkg.Outer.Inner`); the schema's own top-level messages in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pool {
    pub messages: HashMap<String, Message>,
    pub enums: HashMap<String, HashMap<i64, String>>,
    pub top_level: Vec<String>,
}

/// The schema's `.proto` text; `references`, the files it imports (the
/// registry's references), read first.
pub fn parse(text: &str, references: &[String]) -> Result<Pool, Failure> {
    let mut pool = Pool::default();
    for reference in references {
        read(reference, &mut pool)?;
    }
    pool.top_level = read(text, &mut pool)?;
    Ok(pool)
}

fn read(text: &str, pool: &mut Pool) -> Result<Vec<String>, Failure> {
    if text.len() > SCHEMA_TEXT {
        return fail("the schema is over 1 MB");
    }
    let mut parser = Parser { tokens: tokens(text)?, at: 0, depth: 0, parts: 0 };
    parser.file(pool)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}

fn tokens(text: &str) -> Result<Vec<String>, Failure> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == '"' || c == '\'' {
            let mut j = i + 1;
            let mut word = String::from("\"");
            while j < chars.len() && chars[j] != c {
                if chars[j] == '\\' && j + 1 < chars.len() {
                    j += 1;
                }
                word.push(chars[j]);
                j += 1;
            }
            out.push(word);
            i = j + 1;
        } else if is_word(c) || c == '-' || c == '+' {
            let mut j = i + 1;
            while j < chars.len() && is_word(chars[j]) {
                j += 1;
            }
            out.push(chars[i..j].iter().collect());
            i = j;
        } else {
            out.push(c.to_string());
            i += 1;
        }
        if out.len() > SCHEMA_PARTS * 8 {
            return fail("the .proto has too many parts");
        }
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<String>,
    at: usize,
    depth: usize,
    parts: usize,
}

impl Parser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn next(&mut self) -> Result<String, Failure> {
        let Some(token) = self.tokens.get(self.at) else {
            return fail("the .proto ends early");
        };
        self.at += 1;
        Ok(token.clone())
    }

    fn expect(&mut self, token: &str) -> Result<(), Failure> {
        let got = self.next()?;
        if got != token {
            return fail(format!("the .proto has “{got}” where “{token}” goes"));
        }
        Ok(())
    }

    /// Past the next `;` — or a `{…}` block, whichever ends it.
    fn skip_statement(&mut self) -> Result<(), Failure> {
        while let Some(token) = self.peek() {
            let token = token.to_string();
            self.at += 1;
            if token == ";" {
                return Ok(());
            }
            if token == "{" {
                return self.skip_block();
            }
        }
        Ok(())
    }

    /// Past the `}` that closes a `{` just read.
    fn skip_block(&mut self) -> Result<(), Failure> {
        let mut open = 1;
        while open > 0 {
            let token = self.next()?;
            if token == "{" {
                open += 1;
            }
            if token == "}" {
                open -= 1;
            }
        }
        Ok(())
    }

    fn count(&mut self) -> Result<(), Failure> {
        self.parts += 1;
        if self.parts > SCHEMA_PARTS {
            return fail("the .proto has too many parts");
        }
        Ok(())
    }

    fn file(&mut self, pool: &mut Pool) -> Result<Vec<String>, Failure> {
        let mut package = String::new();
        let mut top = Vec::new();
        while let Some(token) = self.peek() {
            match token {
                "package" => {
                    self.at += 1;
                    package = format!(".{}", self.next()?);
                    self.expect(";")?;
                }
                "message" => {
                    self.at += 1;
                    let full = format!("{package}.{}", self.next()?);
                    self.message(&full, pool)?;
                    top.push(full);
                }
                "enum" => {
                    self.at += 1;
                    let full = format!("{package}.{}", self.next()?);
                    self.enumeration(&full, pool)?;
                }
                ";" => self.at += 1,
                // syntax, edition, import, option, service, extend
                _ => self.skip_statement()?,
            }
        }
        Ok(top)
    }

    fn enumeration(&mut self, full: &str, pool: &mut Pool) -> Result<(), Failure> {
        self.expect("{")?;
        let mut values: HashMap<i64, String> = HashMap::new();
        while let Some(token) = self.peek() {
            if token == "}" {
                break;
            }
            if matches!(token, "option" | "reserved" | ";") {
                self.skip_statement()?;
                continue;
            }
            let name = self.next()?;
            self.expect("=")?;
            let Ok(value) = self.next()?.parse::<i64>() else {
                return fail(format!("enum value {name} isn't a number"));
            };
            values.entry(value).or_insert(name);
            self.count()?;
            // Its options, then ;
            self.skip_statement()?;
        }
        self.expect("}")?;
        pool.enums.insert(full.to_string(), values);
        Ok(())
    }

    fn message(&mut self, full: &str, pool: &mut Pool) -> Result<(), Failure> {
        self.depth += 1;
        let made = self.message_body(full, pool);
        self.depth -= 1;
        made
    }

    fn message_body(&mut self, full: &str, pool: &mut Pool) -> Result<(), Failure> {
        if self.depth >= DEPTH {
            return fail("the .proto nests too deep");
        }
        self.expect("{")?;
        let mut made = Message { name: full.to_string(), ..Message::default() };
        self.body(&mut made, pool)?;
        self.expect("}")?;
        pool.messages.insert(full.to_string(), made);
        Ok(())
    }

    /// A message's body, or a oneof's (whose fields are the message's), until its `}`.
    fn body(&mut self, made: &mut Message, pool: &mut Pool) -> Result<(), Failure> {
        while let Some(token) = self.peek() {
            match token {
                "}" => break,
                "message" => {
                    self.at += 1;
                    let nested = format!("{}.{}", made.name, self.next()?);
                    self.message(&nested, pool)?;
                    made.nested.push(nested);
                }
                "enum" => {
                    self.at += 1;
                    let full = format!("{}.{}", made.name, self.next()?);
                    self.enumeration(&full, pool)?;
                }
                "oneof" => {
                    self.at += 1;
                    self.next()?;
                    self.expect("{")?;
                    self.body(made, pool)?;
                    self.expect("}")?;
                }
                "option" | "reserved" | "extensions" | "extend" | ";" => self.skip_statement()?,
                "map" => {
                    self.at += 1;
                    self.expect("<")?;
                    let key = self.next()?;
                    self.expect(",")?;
                    let value = self.next()?;
                    self.expect(">")?;
                    let scope = made.name.clone();
                    let map = (
                        FieldType { name: key, scope: scope.clone() },
                        FieldType { name: value, scope },
                    );
                    self.field(made, "map", true, Some(map))?;
                }
                _ => {
                    let mut repeated = false;
                    let mut kind = self.next()?;
                    if matches!(kind.as_str(), "optional" | "required" | "repeated") {
                        repeated = kind == "repeated";
                        kind = self.next()?;
                    }
                    if kind == "group" {
                        // proto2's groups: skipped, their fields shown by number.
                        self.skip_statement()?;
                        continue;
                    }
                    self.field(made, &kind, repeated, None)?;
                }
            }
        }
        Ok(())
    }

    fn field(
        &mut self,
        made: &mut Message,
        kind: &str,
        repeated: bool,
        map: Option<(FieldType, FieldType)>,
    ) -> Result<(), Failure> {
        let name = self.next()?;
        self.expect("=")?;
        let Some(number) = self.next()?.parse::<i64>().ok().filter(|it| *it > 0) else {
            return fail(format!("field {name}'s number isn't one"));
        };
        self.count()?;
        let field_type = FieldType { name: kind.to_string(), scope: made.name.clone() };
        made.fields.insert(number, Field { name, number, field_type, repeated, map });
        if self.peek() == Some("[") {
            while self.peek().is_some_and(|it| it != "]") {
                self.at += 1;
            }
            self.expect("]")?;
        }
        self.expect(";")
    }
}

// MARK: The message indexes

fn zigzag(raw: u64) -> i64 {
    ((raw >> 1) ^ 0u64.wrapping_sub(raw & 1)).cast_signed()
}

/// Confluent's message indexes after the schema id: a zigzag count, then
/// that many zigzag indexes — a lone 0 is the first message. The message's
/// full name and where its bytes start.
pub fn message_name(bytes: &[u8], pool: &Pool) -> Result<(String, usize), Failure> {
    let mut reader = Wire::new(bytes);
    let count = zigzag(reader.varint()?);
    if !(0..=64).contains(&count) {
        return fail(format!("the message indexes claim {count}"));
    }
    let mut path = Vec::new();
    for _ in 0..count {
        path.push(zigzag(reader.varint()?));
    }
    if path.is_empty() {
        path.push(0);
    }
    let mut candidates = pool.top_level.clone();
    let mut name = String::new();
    for index in path {
        let Some(found) = usize::try_from(index).ok().and_then(|it| candidates.get(it)) else {
            return fail(format!("the schema has no message at index {index}"));
        };
        name = found.clone();
        candidates = pool.messages.get(&name).map(|it| it.nested.clone()).unwrap_or_default();
    }
    Ok((name, reader.at))
}

/// Only the message indexes' length: for bytes decoded without a schema.
pub fn skip_indexes(bytes: &[u8]) -> Result<usize, Failure> {
    let mut reader = Wire::new(bytes);
    let count = zigzag(reader.varint()?);
    if !(0..=64).contains(&count) {
        return fail(format!("the message indexes claim {count}"));
    }
    for _ in 0..count {
        reader.varint()?;
    }
    Ok(reader.at)
}

// MARK: The bytes

struct Wire<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Wire<'a> {
    fn new(bytes: &'a [u8]) -> Wire<'a> {
        Wire { bytes, at: 0 }
    }

    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn varint(&mut self) -> Result<u64, Failure> {
        let mut value: u64 = 0;
        let mut shift = 0u32;
        loop {
            let Some(&b) = self.bytes.get(self.at) else {
                return fail("the message ends early");
            };
            self.at += 1;
            if shift >= 64 {
                return fail("a varint is longer than 10 bytes");
            }
            value |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn take(&mut self, count: u64) -> Result<&'a [u8], Failure> {
        let left = self.bytes.len() - self.at;
        let Some(count) = usize::try_from(count).ok().filter(|it| *it <= left) else {
            return fail("the message ends early");
        };
        let taken = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(taken)
    }

    fn fixed(&mut self, size: u64) -> Result<u64, Failure> {
        Ok(self.take(size)?.iter().rev().fold(0u64, |n, b| n << 8 | u64::from(*b)))
    }
}

/// One field as read off the wire: its raw value.
#[derive(Clone, Copy)]
enum Raw<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u64),
    Bytes(&'a [u8]),
}

fn is_packable(kind: &str) -> bool {
    matches!(
        kind,
        "int32"
            | "int64"
            | "uint32"
            | "uint64"
            | "sint32"
            | "sint64"
            | "bool"
            | "fixed32"
            | "sfixed32"
            | "float"
            | "fixed64"
            | "sfixed64"
            | "double"
    )
}

fn wire_size(kind: &str) -> u64 {
    match kind {
        "fixed64" | "sfixed64" | "double" => 8,
        "fixed32" | "sfixed32" | "float" => 4,
        _ => 0,
    }
}

/// Whether bytes read as text a person would write: UTF-8, no control
/// character but a newline or a tab.
fn reads_as_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .is_ok_and(|text| !text.chars().any(|c| (c as u32) < 0x20 && c != '\n' && c != '\t'))
}

struct Decoder<'p> {
    pool: Option<&'p Pool>,
    items: usize,
}

impl Decoder<'_> {
    fn count(&mut self) -> Result<(), Failure> {
        self.items += 1;
        if self.items > ITEMS {
            return fail(format!("the message has over {ITEMS} fields"));
        }
        Ok(())
    }

    /// The fields in wire order, groups skipped.
    fn fields<'b>(&mut self, bytes: &'b [u8]) -> Result<Vec<(i64, Raw<'b>)>, Failure> {
        let mut wire = Wire::new(bytes);
        let mut out = Vec::new();
        while !wire.done() {
            self.count()?;
            let tag = wire.varint()?;
            let number = (tag >> 3).cast_signed();
            if !(1..1 << 29).contains(&number) {
                return fail(format!("a field number is {number}"));
            }
            match tag & 7 {
                0 => out.push((number, Raw::Varint(wire.varint()?))),
                1 => out.push((number, Raw::Fixed64(wire.fixed(8)?))),
                2 => {
                    let size = wire.varint()?;
                    out.push((number, Raw::Bytes(wire.take(size)?)));
                }
                5 => out.push((number, Raw::Fixed32(wire.fixed(4)?))),
                3 => self.skip_group(&mut wire, number)?,
                other => return fail(format!("wire type {other} isn't protobuf's")),
            }
        }
        Ok(out)
    }

    fn skip_group(&mut self, wire: &mut Wire<'_>, number: i64) -> Result<(), Failure> {
        let mut open = vec![number];
        while let Some(&top) = open.last() {
            self.count()?;
            let tag = wire.varint()?;
            let n = (tag >> 3).cast_signed();
            match tag & 7 {
                0 => {
                    wire.varint()?;
                }
                1 => {
                    wire.take(8)?;
                }
                2 => {
                    let size = wire.varint()?;
                    wire.take(size)?;
                }
                5 => {
                    wire.take(4)?;
                }
                3 => {
                    if open.len() >= DEPTH {
                        return fail("groups nest too deep");
                    }
                    open.push(n);
                }
                4 => {
                    if n != top {
                        return fail("a group ends that didn't start");
                    }
                    open.pop();
                }
                other => return fail(format!("wire type {other} isn't protobuf's")),
            }
        }
        Ok(())
    }

    /// A message against its descriptor.
    fn message(&mut self, bytes: &[u8], name: &str, depth: usize) -> Result<Json, Failure> {
        if depth >= DEPTH {
            return fail("the message nests too deep");
        }
        let Some(descriptor) = self.pool.and_then(|pool| pool.messages.get(name)) else {
            return self.unknown(bytes, depth);
        };
        let mut order: Vec<String> = Vec::new();
        let mut values: HashMap<String, Json> = HashMap::new();
        let mut lists: HashMap<String, Vec<Json>> = HashMap::new();
        let mut maps: HashMap<String, Vec<(String, Json)>> = HashMap::new();
        for (number, raw) in self.fields(bytes)? {
            let Some(field) = descriptor.fields.get(&number) else {
                let key = number.to_string();
                if !values.contains_key(&key) && !lists.contains_key(&key) {
                    order.push(key.clone());
                }
                let guessed = self.guess(raw, depth + 1)?;
                lists.entry(key).or_default().push(guessed);
                continue;
            };
            let key = &field.name;
            if !values.contains_key(key) && !lists.contains_key(key) && !maps.contains_key(key) {
                order.push(key.clone());
            }
            if let Some((key_type, value_type)) = &field.map {
                let Raw::Bytes(entry) = raw else {
                    return fail(format!("map {} isn't length-delimited", field.name));
                };
                let mut entry_key = Json::String(String::new());
                let mut entry_value = Json::Null;
                for (n, part) in self.fields(entry)? {
                    if n == 1 {
                        entry_key = self.scalar(part, key_type, depth + 1)?;
                    }
                    if n == 2 {
                        entry_value = self.scalar(part, value_type, depth + 1)?;
                    }
                }
                let text = match &entry_key {
                    Json::String(s) | Json::Number(s) => s.clone(),
                    Json::Bool(b) => if *b { "true" } else { "false" }.to_string(),
                    other => other.text(),
                };
                maps.entry(key.clone()).or_default().push((text, entry_value));
            } else if field.repeated {
                if let Raw::Bytes(packed) = raw
                    && is_packable(&field.field_type.name)
                {
                    let mut wire = Wire::new(packed);
                    while !wire.done() {
                        self.count()?;
                        let element = match wire_size(&field.field_type.name) {
                            8 => Raw::Fixed64(wire.fixed(8)?),
                            4 => Raw::Fixed32(wire.fixed(4)?),
                            _ => Raw::Varint(wire.varint()?),
                        };
                        let read = self.scalar(element, &field.field_type, depth + 1)?;
                        lists.entry(key.clone()).or_default().push(read);
                    }
                } else {
                    let read = self.scalar(raw, &field.field_type, depth + 1)?;
                    lists.entry(key.clone()).or_default().push(read);
                }
            } else {
                let read = self.scalar(raw, &field.field_type, depth + 1)?;
                values.insert(key.clone(), read);
            }
        }
        Ok(Json::Object(
            order
                .into_iter()
                .map(|key| {
                    if let Some(map) = maps.remove(&key) {
                        return (key, Json::Object(map));
                    }
                    if let Some(mut list) = lists.remove(&key) {
                        let one = key.parse::<i64>().is_ok() && list.len() == 1;
                        let value = if one { list.remove(0) } else { Json::Array(list) };
                        return (key, value);
                    }
                    let value = values.remove(&key).unwrap_or(Json::Null);
                    (key, value)
                })
                .collect(),
        ))
    }

    /// A type's name resolved as protoc does: from the innermost scope out.
    fn resolve<'p>(
        pool: Option<&'p Pool>,
        kind: &FieldType,
    ) -> (Option<String>, Option<&'p HashMap<i64, String>>) {
        let Some(pool) = pool else { return (None, None) };
        if kind.name.starts_with('.') {
            let message = pool.messages.contains_key(&kind.name).then(|| kind.name.clone());
            return (message, pool.enums.get(&kind.name));
        }
        let mut scope = kind.scope.clone();
        loop {
            let candidate = format!("{scope}.{}", kind.name);
            if pool.messages.contains_key(&candidate) {
                return (Some(candidate), None);
            }
            if let Some(values) = pool.enums.get(&candidate) {
                return (None, Some(values));
            }
            let Some(dot) = scope.rfind('.') else { break };
            scope.truncate(dot);
        }
        (None, None)
    }

    #[allow(clippy::cast_possible_truncation)]
    fn scalar(&mut self, raw: Raw<'_>, kind: &FieldType, depth: usize) -> Result<Json, Failure> {
        let number = |n: String| Ok(Json::Number(n));
        match (kind.name.as_str(), raw) {
            ("int32", Raw::Varint(v)) => return number((v as i32).to_string()),
            ("int64", Raw::Varint(v)) => return number(v.cast_signed().to_string()),
            ("uint32", Raw::Varint(v)) => return number((v as u32).to_string()),
            ("uint64", Raw::Varint(v)) => return number(v.to_string()),
            ("sint32" | "sint64", Raw::Varint(v)) => return number(zigzag(v).to_string()),
            ("bool", Raw::Varint(v)) => return Ok(Json::Bool(v != 0)),
            ("fixed32", Raw::Fixed32(v)) => return number(v.to_string()),
            ("sfixed32", Raw::Fixed32(v)) => return number((v as u32).cast_signed().to_string()),
            ("float", Raw::Fixed32(v)) => {
                return Ok(Json::float(f64::from(f32::from_bits(v as u32))));
            }
            ("fixed64", Raw::Fixed64(v)) => return number(v.to_string()),
            ("sfixed64", Raw::Fixed64(v)) => return number(v.cast_signed().to_string()),
            ("double", Raw::Fixed64(v)) => return Ok(Json::float(f64::from_bits(v))),
            ("string", Raw::Bytes(b)) => {
                return Ok(match std::str::from_utf8(b) {
                    Ok(text) => Json::String(text.to_string()),
                    Err(_) => Json::bytes(b),
                });
            }
            ("bytes", Raw::Bytes(b)) => return Ok(Json::bytes(b)),
            _ => {}
        }
        let (message, enumeration) = Self::resolve(self.pool, kind);
        if let (Some(message), Raw::Bytes(b)) = (&message, raw) {
            return self.message(b, message, depth);
        }
        if let (Some(values), Raw::Varint(v)) = (enumeration, raw) {
            let n = i64::from(v as i32);
            return Ok(values
                .get(&n)
                .map_or_else(|| Json::Number(n.to_string()), |it| Json::String(it.clone())));
        }
        // A type from an import the registry didn't give, or a wire type the
        // field's isn't: shown as it is.
        self.guess(raw, depth)
    }

    /// A field with no descriptor: a number as it is, length-delimited bytes
    /// as a message when they read as one, else text, else base64.
    fn guess(&mut self, raw: Raw<'_>, depth: usize) -> Result<Json, Failure> {
        match raw {
            Raw::Varint(v) | Raw::Fixed64(v) | Raw::Fixed32(v) => Ok(Json::Number(v.to_string())),
            Raw::Bytes(b) => {
                if !b.is_empty() && depth + 1 < DEPTH {
                    let mut trial = Decoder { pool: None, items: self.items };
                    if let Ok(nested @ Json::Object(_)) = trial.unknown(b, depth + 1)
                        && matches!(&nested, Json::Object(pairs) if !pairs.is_empty())
                        && !reads_as_text(b)
                    {
                        self.items = trial.items;
                        return Ok(nested);
                    }
                }
                Ok(match std::str::from_utf8(b) {
                    Ok(text) => Json::String(text.to_string()),
                    Err(_) => Json::bytes(b),
                })
            }
        }
    }

    /// A message with no descriptor: by field number.
    fn unknown(&mut self, bytes: &[u8], depth: usize) -> Result<Json, Failure> {
        if depth >= DEPTH {
            return fail("the message nests too deep");
        }
        let mut order: Vec<String> = Vec::new();
        let mut lists: HashMap<String, Vec<Json>> = HashMap::new();
        for (number, raw) in self.fields(bytes)? {
            let key = number.to_string();
            if !lists.contains_key(&key) {
                order.push(key.clone());
            }
            let guessed = self.guess(raw, depth + 1)?;
            lists.entry(key).or_default().push(guessed);
        }
        Ok(Json::Object(
            order
                .into_iter()
                .map(|key| {
                    let mut list = lists.remove(&key).unwrap_or_default();
                    let value = if list.len() == 1 { list.remove(0) } else { Json::Array(list) };
                    (key, value)
                })
                .collect(),
        ))
    }
}

/// The message `name` of the pool, from its wire bytes.
pub fn decode(bytes: &[u8], name: &str, pool: &Pool) -> Result<Json, Failure> {
    Decoder { pool: Some(pool), items: 0 }.message(bytes, name, 0)
}

/// Wire bytes with no schema: fields by their numbers.
pub fn decode_by_numbers(bytes: &[u8]) -> Result<Json, Failure> {
    Decoder { pool: None, items: 0 }.unknown(bytes, 0)
}
