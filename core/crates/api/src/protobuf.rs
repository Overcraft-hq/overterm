//! Protocol Buffers without generated code (Swift's `Protobuf`): the wire
//! format; the descriptors a server's reflection or `protoc
//! --descriptor_set_out` gives; and a message as JSON (proto3's JSON
//! mapping) to bytes and back, by its descriptor — what a gRPC request's
//! messages are, typed as JSON the way Bruno and grpcurl take them.

use std::collections::{BTreeMap, BTreeSet};

use crate::import::{Json, gn};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

fn fail<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure { message: message.into() })
}

// MARK: The wire

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Varint = 0,
    Fixed64 = 1,
    LengthDelimited = 2,
    StartGroup = 3,
    EndGroup = 4,
    Fixed32 = 5,
}

pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }

    pub fn at_end(&self) -> bool {
        self.at >= self.data.len()
    }

    pub fn varint(&mut self) -> Result<u64, Failure> {
        let mut value: u64 = 0;
        let mut shift: u32 = 0;
        while self.at < self.data.len() {
            let byte = self.data[self.at];
            self.at += 1;
            value |= u64::from(byte & 0x7F).checked_shl(shift).unwrap_or(0);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift > 63 {
                return fail("A varint longer than ten bytes.");
            }
        }
        fail("The message ends in the middle of a varint.")
    }

    pub fn fixed32(&mut self) -> Result<u32, Failure> {
        let Some(bytes) = self.data.get(self.at..self.at + 4) else {
            return fail("The message ends in the middle of a fixed32.");
        };
        self.at += 4;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn fixed64(&mut self) -> Result<u64, Failure> {
        let Some(bytes) = self.data.get(self.at..self.at + 8) else {
            return fail("The message ends in the middle of a fixed64.");
        };
        self.at += 8;
        let mut array = [0; 8];
        array.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(array))
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], Failure> {
        let length = self.varint()?;
        let end = usize::try_from(length).ok().and_then(|it| self.at.checked_add(it));
        let Some(end) = end.filter(|end| *end <= self.data.len()) else {
            return fail("A field claims more bytes than the message has.");
        };
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn text(&mut self) -> Result<String, Failure> {
        Ok(String::from_utf8_lossy(self.bytes()?).into_owned())
    }

    /// The next field's number and wire type; `None` at the end.
    pub fn tag(&mut self) -> Result<Option<(u64, Wire)>, Failure> {
        if self.at_end() {
            return Ok(None);
        }
        let key = self.varint()?;
        let wire = match key & 7 {
            0 => Wire::Varint,
            1 => Wire::Fixed64,
            2 => Wire::LengthDelimited,
            3 => Wire::StartGroup,
            4 => Wire::EndGroup,
            5 => Wire::Fixed32,
            other => return fail(format!("An unknown wire type {other}.")),
        };
        Ok(Some((key >> 3, wire)))
    }

    pub fn skip(&mut self, wire: Wire) -> Result<(), Failure> {
        match wire {
            Wire::Varint => self.varint().map(drop),
            Wire::Fixed64 => self.fixed64().map(drop),
            Wire::Fixed32 => self.fixed32().map(drop),
            Wire::LengthDelimited => self.bytes().map(drop),
            Wire::StartGroup | Wire::EndGroup => fail("Groups aren't read."),
        }
    }
}

#[derive(Default)]
pub struct Writer {
    pub data: Vec<u8>,
}

impl Writer {
    pub fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.data.push((value & 0x7F) as u8 | 0x80);
            value >>= 7;
        }
        self.data.push(value as u8);
    }

    pub fn tag(&mut self, number: u64, wire: Wire) {
        self.varint(number << 3 | wire as u64);
    }

    pub fn fixed32(&mut self, value: u32) {
        self.data.extend_from_slice(&value.to_le_bytes());
    }

    pub fn fixed64(&mut self, value: u64) {
        self.data.extend_from_slice(&value.to_le_bytes());
    }

    pub fn bytes(&mut self, value: &[u8]) {
        self.varint(value.len() as u64);
        self.data.extend_from_slice(value);
    }

    pub fn field(&mut self, number: u64, value: &[u8]) {
        self.tag(number, Wire::LengthDelimited);
        self.bytes(value);
    }
}

pub fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

pub fn unzigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

// MARK: Descriptors

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub json_name: String,
    pub number: u64,
    pub repeated: bool,
    pub kind: u64,
    /// A message's or an enum's full name, `.` first.
    pub type_name: String,
    pub oneof_index: Option<u64>,
    pub proto3_optional: bool,
}

impl Field {
    pub fn is_message(&self) -> bool {
        self.kind == 11
    }

    pub fn is_enum(&self) -> bool {
        self.kind == 14
    }

    /// Numbers packed in one length-delimited field when repeated (proto3's default).
    pub fn is_packable(&self) -> bool {
        ![9, 11, 12, 10].contains(&self.kind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub full_name: String,
    pub fields: Vec<Field>,
    pub is_map_entry: bool,
    pub oneofs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enum {
    pub full_name: String,
    pub values: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Method {
    pub name: String,
    pub input: String,
    pub output: String,
    pub client_streaming: bool,
    pub server_streaming: bool,
}

impl Method {
    /// Bruno's `methodType`.
    pub fn kind(&self) -> &'static str {
        match (self.client_streaming, self.server_streaming) {
            (false, false) => "unary",
            (true, false) => "client-streaming",
            (false, true) => "server-streaming",
            (true, true) => "bidi-streaming",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub full_name: String,
    pub methods: Vec<Method>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub package: String,
    pub dependencies: Vec<String>,
    pub messages: Vec<Message>,
    pub enums: Vec<Enum>,
    pub services: Vec<Service>,
}

/// A FileDescriptorProto's bytes, read.
pub fn file(data: &[u8]) -> Result<File, Failure> {
    let mut reader = Reader::new(data);
    let mut file = File::default();
    let (mut messages, mut enums, mut services) = (Vec::new(), Vec::new(), Vec::new());
    while let Some((number, wire)) = reader.tag()? {
        match (number, wire) {
            (1, Wire::LengthDelimited) => file.name = reader.text()?,
            (2, Wire::LengthDelimited) => file.package = reader.text()?,
            (3, Wire::LengthDelimited) => file.dependencies.push(reader.text()?),
            (4, Wire::LengthDelimited) => messages.push(reader.bytes()?),
            (5, Wire::LengthDelimited) => enums.push(reader.bytes()?),
            (6, Wire::LengthDelimited) => services.push(reader.bytes()?),
            _ => reader.skip(wire)?,
        }
    }
    let scope = if file.package.is_empty() { String::new() } else { format!(".{}", file.package) };
    for bytes in messages {
        message(bytes, &scope, &mut file)?;
    }
    for bytes in enums {
        let item = enumeration(bytes, &scope)?;
        file.enums.push(item);
    }
    for bytes in services {
        let item = service(bytes, &scope)?;
        file.services.push(item);
    }
    Ok(file)
}

/// A FileDescriptorSet's files — what `protoc --descriptor_set_out` writes.
pub fn file_set(data: &[u8]) -> Result<Vec<File>, Failure> {
    let mut reader = Reader::new(data);
    let mut files = Vec::new();
    while let Some((number, wire)) = reader.tag()? {
        if number == 1 && wire == Wire::LengthDelimited {
            files.push(file(reader.bytes()?)?);
        } else {
            reader.skip(wire)?;
        }
    }
    Ok(files)
}

fn message(data: &[u8], scope: &str, file: &mut File) -> Result<(), Failure> {
    let mut reader = Reader::new(data);
    let mut name = String::new();
    let (mut fields, mut nested, mut enums, mut oneofs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut is_map_entry = false;
    while let Some((number, wire)) = reader.tag()? {
        match (number, wire) {
            (1, Wire::LengthDelimited) => name = reader.text()?,
            (2, Wire::LengthDelimited) => fields.push(reader.bytes()?),
            (3, Wire::LengthDelimited) => nested.push(reader.bytes()?),
            (4, Wire::LengthDelimited) => enums.push(reader.bytes()?),
            (7, Wire::LengthDelimited) => {
                // MessageOptions: map_entry is its field 7.
                let mut options = Reader::new(reader.bytes()?);
                while let Some((option, wire)) = options.tag()? {
                    if option == 7 && wire == Wire::Varint {
                        is_map_entry = options.varint()? != 0;
                    } else {
                        options.skip(wire)?;
                    }
                }
            }
            (8, Wire::LengthDelimited) => {
                let mut oneof = Reader::new(reader.bytes()?);
                let mut oneof_name = String::new();
                while let Some((field, wire)) = oneof.tag()? {
                    if field == 1 && wire == Wire::LengthDelimited {
                        oneof_name = oneof.text()?;
                    } else {
                        oneof.skip(wire)?;
                    }
                }
                oneofs.push(oneof_name);
            }
            _ => reader.skip(wire)?,
        }
    }
    let full_name = format!("{scope}.{name}");
    let fields = fields.into_iter().map(field).collect::<Result<Vec<_>, _>>()?;
    file.messages.push(Message { full_name: full_name.clone(), fields, is_map_entry, oneofs });
    for bytes in nested {
        message(bytes, &full_name, file)?;
    }
    for bytes in enums {
        let item = enumeration(bytes, &full_name)?;
        file.enums.push(item);
    }
    Ok(())
}

fn field(data: &[u8]) -> Result<Field, Failure> {
    let mut reader = Reader::new(data);
    let mut field = Field::default();
    while let Some((number, wire)) = reader.tag()? {
        match (number, wire) {
            (1, Wire::LengthDelimited) => field.name = reader.text()?,
            (3, Wire::Varint) => field.number = reader.varint()?,
            (4, Wire::Varint) => field.repeated = reader.varint()? == 3,
            (5, Wire::Varint) => field.kind = reader.varint()?,
            (6, Wire::LengthDelimited) => field.type_name = reader.text()?,
            (9, Wire::Varint) => field.oneof_index = Some(reader.varint()?),
            (10, Wire::LengthDelimited) => field.json_name = reader.text()?,
            (17, Wire::Varint) => field.proto3_optional = reader.varint()? != 0,
            _ => reader.skip(wire)?,
        }
    }
    if field.json_name.is_empty() {
        field.json_name = camel_case(&field.name);
    }
    Ok(field)
}

/// protoc's json_name: `user_id` → `userId`.
pub fn camel_case(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '_' {
            upper = true;
        } else {
            if upper {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
            upper = false;
        }
    }
    out
}

fn enumeration(data: &[u8], scope: &str) -> Result<Enum, Failure> {
    let mut reader = Reader::new(data);
    let mut name = String::new();
    let mut values = Vec::new();
    while let Some((number, wire)) = reader.tag()? {
        match (number, wire) {
            (1, Wire::LengthDelimited) => name = reader.text()?,
            (2, Wire::LengthDelimited) => {
                let mut value = Reader::new(reader.bytes()?);
                let (mut value_name, mut value_number) = (String::new(), 0);
                while let Some((field, wire)) = value.tag()? {
                    match (field, wire) {
                        (1, Wire::LengthDelimited) => value_name = value.text()?,
                        (2, Wire::Varint) => value_number = i64::from(value.varint()? as i32),
                        _ => value.skip(wire)?,
                    }
                }
                values.push((value_name, value_number));
            }
            _ => reader.skip(wire)?,
        }
    }
    Ok(Enum { full_name: format!("{scope}.{name}"), values })
}

fn service(data: &[u8], scope: &str) -> Result<Service, Failure> {
    let mut reader = Reader::new(data);
    let mut name = String::new();
    let mut methods = Vec::new();
    while let Some((number, wire)) = reader.tag()? {
        match (number, wire) {
            (1, Wire::LengthDelimited) => name = reader.text()?,
            (2, Wire::LengthDelimited) => {
                let mut bytes = Reader::new(reader.bytes()?);
                let mut method = Method::default();
                while let Some((field, wire)) = bytes.tag()? {
                    match (field, wire) {
                        (1, Wire::LengthDelimited) => method.name = bytes.text()?,
                        (2, Wire::LengthDelimited) => method.input = bytes.text()?,
                        (3, Wire::LengthDelimited) => method.output = bytes.text()?,
                        (5, Wire::Varint) => method.client_streaming = bytes.varint()? != 0,
                        (6, Wire::Varint) => method.server_streaming = bytes.varint()? != 0,
                        _ => bytes.skip(wire)?,
                    }
                }
                methods.push(method);
            }
            _ => reader.skip(wire)?,
        }
    }
    let prefix = scope.strip_prefix('.').map(|it| format!("{it}.")).unwrap_or_default();
    Ok(Service { full_name: format!("{prefix}{name}"), methods })
}

// MARK: A registry

/// Every message, enum and service of a set of files, by full name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    pub messages: BTreeMap<String, Message>,
    pub enums: BTreeMap<String, Enum>,
    pub services: Vec<Service>,
    pub files: Vec<String>,
}

impl Registry {
    pub fn new(files: &[File]) -> Self {
        let mut registry = Registry::default();
        for file in files {
            registry.add(file);
        }
        registry
    }

    pub fn add(&mut self, file: &File) {
        if self.files.contains(&file.name) {
            return;
        }
        self.files.push(file.name.clone());
        for message in &file.messages {
            self.messages.insert(message.full_name.clone(), message.clone());
        }
        for item in &file.enums {
            self.enums.insert(item.full_name.clone(), item.clone());
        }
        for service in &file.services {
            if !self.services.iter().any(|it| it.full_name == service.full_name) {
                self.services.push(service.clone());
            }
        }
    }

    /// `/package.Service/Method`, as gRPC's path names it.
    pub fn method(&self, path: &str) -> Option<(&Service, &Method)> {
        let parts: Vec<&str> = path.split('/').filter(|it| !it.is_empty()).collect();
        let [service, method] = parts[..] else { return None };
        let service = self.services.iter().find(|it| it.full_name == service)?;
        let method = service.methods.iter().find(|it| it.name == method)?;
        Some((service, method))
    }

    /// Every method, as `/package.Service/Method`.
    pub fn paths(&self) -> Vec<String> {
        self.services
            .iter()
            .flat_map(|service| {
                service.methods.iter().map(move |it| format!("/{}/{}", service.full_name, it.name))
            })
            .collect()
    }
}

// MARK: JSON values

/// A JSON value as a message is typed: whole numbers apart from the rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    /// As Swift's `JSONValue` decodes JSON: a number that is a whole `Int` is one.
    pub fn from_json(json: &Json) -> Value {
        match json {
            Json::Null => Value::Null,
            Json::Bool(it) => Value::Bool(*it),
            Json::Integer(digits) => match digits.parse::<i64>() {
                Ok(it) => Value::Int(it),
                Err(_) => Value::Double(digits.parse().unwrap_or(f64::NAN)),
            },
            Json::Float(it) => {
                if it.fract() == 0.0
                    && *it >= -9.223_372_036_854_776e18
                    && *it < 9.223_372_036_854_776e18
                {
                    Value::Int(*it as i64)
                } else {
                    Value::Double(*it)
                }
            }
            Json::String(text) => Value::String(text.clone()),
            Json::Array(items) => Value::Array(items.iter().map(Value::from_json).collect()),
            Json::Object(entries) => {
                // A dictionary keeps a key once: its last value.
                let mut out: Vec<(String, Value)> = Vec::new();
                for (key, value) in entries {
                    let value = Value::from_json(value);
                    match out.iter_mut().find(|(it, _)| it == key) {
                        Some(slot) => slot.1 = value,
                        None => out.push((key.clone(), value)),
                    }
                }
                Value::Object(out)
            }
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// Indented, keys sorted, `"key" : value`: as Swift's `JSONEncoder` writes it.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write_pretty(&mut out, 0);
        out
    }

    fn write_pretty(&self, out: &mut String, indent: usize) {
        let pad = "  ".repeat(indent);
        let inner = "  ".repeat(indent + 1);
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(it) => out.push_str(if *it { "true" } else { "false" }),
            Value::Int(it) => out.push_str(&it.to_string()),
            Value::Double(it) => out.push_str(&it.to_string()),
            Value::String(text) => out.push_str(&Json::String(text.clone()).compact()),
            Value::Array(items) if items.is_empty() => out.push_str("[\n\n]"),
            Value::Array(items) => {
                out.push_str("[\n");
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&inner);
                    item.write_pretty(out, indent + 1);
                }
                out.push('\n');
                out.push_str(&pad);
                out.push(']');
            }
            Value::Object(entries) if entries.is_empty() => out.push_str("{\n\n}"),
            Value::Object(entries) => {
                let mut sorted: Vec<&(String, Value)> = entries.iter().collect();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                out.push_str("{\n");
                for (at, (key, item)) in sorted.into_iter().enumerate() {
                    if at > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&inner);
                    out.push_str(&Json::String(key.clone()).compact());
                    out.push_str(" : ");
                    item.write_pretty(out, indent + 1);
                }
                out.push('\n');
                out.push_str(&pad);
                out.push('}');
            }
        }
    }
}

// MARK: base64

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * at) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `Data(base64Encoded:)`: padded, whole quads, nothing else.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::new();
    for (index, quad) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let mut n: u32 = 0;
        let mut padding = 0;
        for (at, byte) in quad.iter().enumerate() {
            let value = if *byte == b'=' && last && at >= 2 {
                padding += 1;
                0
            } else if padding > 0 {
                return None;
            } else {
                ALPHABET.iter().position(|it| it == byte)? as u32
            };
            n = n << 6 | value;
        }
        let decoded = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&decoded[..3 - padding]);
    }
    Some(out)
}

// MARK: JSON → bytes

fn short(type_name: &str) -> &str {
    type_name.strip_prefix('.').unwrap_or(type_name)
}

/// A message as proto3's JSON writes it, in bytes; its fields in the
/// object's order.
pub fn encode(json: &Value, type_name: &str, registry: &Registry) -> Result<Vec<u8>, Failure> {
    if let Some(special) = well_known_encode(json, type_name)? {
        return Ok(special);
    }
    let Some(message) = registry.messages.get(type_name) else {
        return fail(format!("The schema has no message {}.", short(type_name)));
    };
    let Value::Object(object) = json else {
        return fail(format!(
            "{} is a message: an object, {{ … }}, not {}.",
            short(type_name),
            json.pretty()
        ));
    };
    let mut writer = Writer::default();
    for (key, value) in object {
        let Some(field) = message.fields.iter().find(|it| it.json_name == *key || it.name == *key)
        else {
            let names: Vec<&str> = message.fields.iter().map(|it| it.json_name.as_str()).collect();
            return fail(format!(
                "{} has no field “{key}” — it has {}.",
                short(type_name),
                names.join(", ")
            ));
        };
        if *value == Value::Null {
            continue;
        }
        encode_field(value, field, registry, &mut writer)?;
    }
    Ok(writer.data)
}

fn encode_field(
    value: &Value,
    field: &Field,
    registry: &Registry,
    writer: &mut Writer,
) -> Result<(), Failure> {
    if let Some(entry) = registry.messages.get(&field.type_name).filter(|it| it.is_map_entry) {
        let Value::Object(map) = value else {
            return fail(format!("{} is a map: an object.", field.json_name));
        };
        let key_field = entry.fields.iter().find(|it| it.number == 1);
        let value_field = entry.fields.iter().find(|it| it.number == 2);
        let (Some(key_field), Some(value_field)) = (key_field, value_field) else { return Ok(()) };
        let mut sorted: Vec<&(String, Value)> = map.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, item) in sorted {
            let mut pair = Writer::default();
            let key_value = if key_field.kind == 8 {
                Value::Bool(key == "true")
            } else {
                Value::String(key.clone())
            };
            encode_single(&key_value, key_field, registry, &mut pair)?;
            encode_single(item, value_field, registry, &mut pair)?;
            writer.field(field.number, &pair.data);
        }
        return Ok(());
    }
    if !field.repeated {
        return encode_single(value, field, registry, writer);
    }
    let Value::Array(items) = value else {
        return fail(format!("{} is repeated: a list, [ … ].", field.json_name));
    };
    if field.is_packable() {
        let mut packed = Writer::default();
        for item in items {
            scalar(item, field, registry, &mut packed)?;
        }
        writer.field(field.number, &packed.data);
    } else {
        for item in items {
            encode_single(item, field, registry, writer)?;
        }
    }
    Ok(())
}

fn encode_single(
    value: &Value,
    field: &Field,
    registry: &Registry,
    writer: &mut Writer,
) -> Result<(), Failure> {
    match field.kind {
        11 => {
            let bytes = encode(value, &field.type_name, registry)?;
            writer.field(field.number, &bytes);
        }
        9 => {
            let Some(text) = value.as_str() else {
                return fail(format!("{} is a string.", field.json_name));
            };
            writer.field(field.number, text.as_bytes());
        }
        12 => {
            let data = value.as_str().and_then(|text| {
                from_base64(text).or_else(|| from_base64(&text.replace('-', "+").replace('_', "/")))
            });
            let Some(data) = data else {
                return fail(format!("{} is bytes: base64 text.", field.json_name));
            };
            writer.field(field.number, &data);
        }
        1 | 6 | 16 => {
            writer.tag(field.number, Wire::Fixed64);
            scalar(value, field, registry, writer)?;
        }
        2 | 7 | 15 => {
            writer.tag(field.number, Wire::Fixed32);
            scalar(value, field, registry, writer)?;
        }
        _ => {
            writer.tag(field.number, Wire::Varint);
            scalar(value, field, registry, writer)?;
        }
    }
    Ok(())
}

/// A number, a bool or an enum's value, without its tag.
fn scalar(
    value: &Value,
    field: &Field,
    registry: &Registry,
    writer: &mut Writer,
) -> Result<(), Failure> {
    let name = &field.json_name;
    let number = || -> Result<f64, Failure> {
        match value {
            Value::Int(n) => Ok(*n as f64),
            Value::Double(n) => Ok(*n),
            Value::String(text) => match text.as_str() {
                "NaN" => Ok(f64::NAN),
                "Infinity" => Ok(f64::INFINITY),
                "-Infinity" => Ok(f64::NEG_INFINITY),
                _ => match text.parse::<f64>() {
                    Ok(n) if !text.trim().is_empty() && text.trim() == text => Ok(n),
                    _ => fail(format!("{name} is a number, not “{text}”.")),
                },
            },
            Value::Bool(flag) => Ok(if *flag { 1.0 } else { 0.0 }),
            _ => fail(format!("{name} is a number.")),
        }
    };
    let integer = || -> Result<i64, Failure> {
        if let Value::String(text) = value
            && let Ok(n) = text.parse::<i64>()
        {
            return Ok(n);
        }
        if let Value::Int(n) = value {
            return Ok(*n);
        }
        let n = number()?;
        if n != n.round() || n.abs() >= 9.3e18 {
            return fail(format!("{name} is a whole number."));
        }
        Ok(n as i64)
    };
    let unsigned = || -> Result<u64, Failure> {
        if let Value::String(text) = value
            && let Ok(n) = text.parse::<u64>()
        {
            return Ok(n);
        }
        Ok(integer()? as u64)
    };
    match field.kind {
        1 => writer.fixed64(number()?.to_bits()),
        2 => writer.fixed32((number()? as f32).to_bits()),
        3 | 5 => writer.varint(integer()? as u64),
        4 | 13 => writer.varint(unsigned()?),
        6 => writer.fixed64(unsigned()?),
        7 => writer.fixed32(unsigned()? as u32),
        8 => {
            let Value::Bool(flag) = value else { return fail(format!("{name} is true or false.")) };
            writer.varint(u64::from(*flag));
        }
        14 => {
            if let Value::String(text) = value {
                let values = registry
                    .enums
                    .get(&field.type_name)
                    .map(|it| it.values.as_slice())
                    .unwrap_or_default();
                let Some((_, number)) = values.iter().find(|(it, _)| it == text) else {
                    let names: Vec<&str> = values.iter().map(|(it, _)| it.as_str()).collect();
                    return fail(format!("{name} is one of {}, not “{text}”.", names.join(", ")));
                };
                writer.varint(*number as u64);
            } else {
                writer.varint(integer()? as u64);
            }
        }
        15 => writer.fixed32(integer()? as i32 as u32),
        16 => writer.fixed64(integer()? as u64),
        17 | 18 => writer.varint(zigzag(integer()?)),
        other => return fail(format!("{name}'s type ({other}) isn't written.")),
    }
    Ok(())
}

// MARK: bytes → JSON

/// A message's bytes as proto3's JSON: what is set, numbers of 64 bits as
/// strings, enums by name, bytes in base64.
pub fn decode(data: &[u8], type_name: &str, registry: &Registry) -> Result<Value, Failure> {
    if let Some(special) = well_known_decode(data, type_name, registry)? {
        return Ok(special);
    }
    let Some(message) = registry.messages.get(type_name) else {
        return fail(format!("The schema has no message {}.", short(type_name)));
    };
    let mut reader = Reader::new(data);
    let mut out: Vec<(String, Value)> = Vec::new();
    fn slot<'v>(out: &'v mut Vec<(String, Value)>, key: &str) -> &'v mut Value {
        let at = match out.iter().position(|(it, _)| it == key) {
            Some(at) => at,
            None => {
                out.push((key.to_owned(), Value::Null));
                out.len() - 1
            }
        };
        &mut out[at].1
    }
    while let Some((number, wire)) = reader.tag()? {
        let Some(field) = message.fields.iter().find(|it| it.number == number) else {
            reader.skip(wire)?;
            continue;
        };
        if let Some(entry) = registry.messages.get(&field.type_name).filter(|it| it.is_map_entry) {
            let (key, value) = decode_entry(reader.bytes()?, entry, registry)?;
            let target = slot(&mut out, &field.json_name);
            if !matches!(target, Value::Object(_)) {
                *target = Value::Object(Vec::new());
            }
            if let Value::Object(map) = target {
                match map.iter_mut().find(|(it, _)| *it == key) {
                    Some(existing) => existing.1 = value,
                    None => map.push((key, value)),
                }
            }
            continue;
        }
        if field.repeated && wire == Wire::LengthDelimited && field.is_packable() {
            let mut packed = Reader::new(reader.bytes()?);
            let mut items = Vec::new();
            while !packed.at_end() {
                items.push(value(&mut packed, field, packed_wire(field), registry)?);
            }
            let target = slot(&mut out, &field.json_name);
            match target {
                Value::Array(existing) => existing.extend(items),
                other => *other = Value::Array(items),
            }
            continue;
        }
        let item = value(&mut reader, field, wire, registry)?;
        let target = slot(&mut out, &field.json_name);
        if field.repeated {
            match target {
                Value::Array(existing) => existing.push(item),
                other => *other = Value::Array(vec![item]),
            }
        } else {
            *target = item;
        }
    }
    Ok(Value::Object(out))
}

fn packed_wire(field: &Field) -> Wire {
    match field.kind {
        1 | 6 | 16 => Wire::Fixed64,
        2 | 7 | 15 => Wire::Fixed32,
        _ => Wire::Varint,
    }
}

fn decode_entry(
    data: &[u8],
    entry: &Message,
    registry: &Registry,
) -> Result<(String, Value), Failure> {
    let mut reader = Reader::new(data);
    let mut key = String::new();
    let mut found = Value::Null;
    while let Some((number, wire)) = reader.tag()? {
        let Some(field) = entry.fields.iter().find(|it| it.number == number) else {
            reader.skip(wire)?;
            continue;
        };
        let item = value(&mut reader, field, wire, registry)?;
        if number == 1 {
            key = match item {
                Value::String(text) => text,
                Value::Int(n) => n.to_string(),
                Value::Bool(flag) => flag.to_string(),
                other => other.pretty(),
            };
        } else {
            found = item;
        }
    }
    Ok((key, found))
}

fn value(
    reader: &mut Reader<'_>,
    field: &Field,
    wire: Wire,
    registry: &Registry,
) -> Result<Value, Failure> {
    Ok(match field.kind {
        1 => double(f64::from_bits(reader.fixed64()?)),
        2 => double(f64::from(f32::from_bits(reader.fixed32()?))),
        3 => Value::String((reader.varint()? as i64).to_string()),
        4 => Value::String(reader.varint()?.to_string()),
        5 => Value::Int(i64::from(reader.varint()? as i32)),
        6 => Value::String(reader.fixed64()?.to_string()),
        7 => Value::Int(i64::from(reader.fixed32()?)),
        8 => Value::Bool(reader.varint()? != 0),
        9 => Value::String(reader.text()?),
        11 => decode(reader.bytes()?, &field.type_name, registry)?,
        12 => Value::String(base64(reader.bytes()?)),
        13 => Value::Int(i64::from(reader.varint()? as u32)),
        14 => {
            let number = i64::from(reader.varint()? as i32);
            let named = registry
                .enums
                .get(&field.type_name)
                .and_then(|it| it.values.iter().find(|(_, value)| *value == number));
            named.map_or(Value::Int(number), |(name, _)| Value::String(name.clone()))
        }
        15 => Value::Int(i64::from(reader.fixed32()? as i32)),
        16 => Value::String((reader.fixed64()? as i64).to_string()),
        17 => Value::Int(unzigzag(reader.varint()?)),
        18 => Value::String(unzigzag(reader.varint()?).to_string()),
        _ => {
            reader.skip(wire)?;
            Value::Null
        }
    })
}

fn double(value: f64) -> Value {
    if value.is_nan() {
        return Value::String("NaN".into());
    }
    if value.is_infinite() {
        return Value::String(if value > 0.0 { "Infinity" } else { "-Infinity" }.into());
    }
    if value == value.round() && value.abs() < 1e15 {
        Value::Int(value as i64)
    } else {
        Value::Double(value)
    }
}

// MARK: Well-known types

pub fn wrapper(type_name: &str) -> Option<u64> {
    Some(match type_name {
        ".google.protobuf.DoubleValue" => 1,
        ".google.protobuf.FloatValue" => 2,
        ".google.protobuf.Int64Value" => 3,
        ".google.protobuf.UInt64Value" => 4,
        ".google.protobuf.Int32Value" => 5,
        ".google.protobuf.UInt32Value" => 13,
        ".google.protobuf.BoolValue" => 8,
        ".google.protobuf.StringValue" => 9,
        ".google.protobuf.BytesValue" => 12,
        _ => return None,
    })
}

fn wrapper_field(kind: u64) -> Field {
    Field { name: "value".into(), json_name: "value".into(), number: 1, kind, ..Field::default() }
}

fn wrapper_default(kind: u64) -> Value {
    match kind {
        8 => Value::Bool(false),
        9 | 12 => Value::String(String::new()),
        _ => Value::Int(0),
    }
}

fn well_known_encode(json: &Value, type_name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let mut writer = Writer::default();
    match type_name {
        ".google.protobuf.Timestamp" => {
            let Some(time) = json.as_str().and_then(timestamp) else {
                return fail("A Timestamp is RFC 3339 text: \"2026-01-02T03:04:05Z\".");
            };
            let seconds = time.floor();
            if seconds != 0.0 {
                writer.tag(1, Wire::Varint);
                writer.varint(seconds as i64 as u64);
            }
            let nanos = ((time - seconds) * 1e9).round() as i64;
            if nanos != 0 {
                writer.tag(2, Wire::Varint);
                writer.varint(nanos as u64);
            }
        }
        ".google.protobuf.Duration" => {
            let value = json
                .as_str()
                .and_then(|it| it.strip_suffix('s'))
                .and_then(|it| it.parse::<f64>().ok());
            let Some(value) = value.filter(|it| it.is_finite()) else {
                return fail("A Duration is seconds with an s: \"1.5s\".");
            };
            let seconds = value.trunc();
            if seconds != 0.0 {
                writer.tag(1, Wire::Varint);
                writer.varint(seconds as i64 as u64);
            }
            let nanos = ((value - seconds) * 1e9).round() as i64;
            if nanos != 0 {
                writer.tag(2, Wire::Varint);
                writer.varint(nanos as u64);
            }
        }
        ".google.protobuf.Empty" => {}
        ".google.protobuf.Struct" => {
            let Value::Object(object) = json else { return fail("A Struct is an object.") };
            let mut sorted: Vec<&(String, Value)> = object.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            for (key, value) in sorted {
                let mut entry = Writer::default();
                entry.field(1, key.as_bytes());
                entry.field(2, &struct_value(value)?);
                writer.field(1, &entry.data);
            }
        }
        ".google.protobuf.Value" => return Ok(Some(struct_value(json)?)),
        ".google.protobuf.ListValue" => {
            let Value::Array(items) = json else { return fail("A ListValue is a list.") };
            for item in items {
                writer.field(1, &struct_value(item)?);
            }
        }
        _ => {
            let Some(kind) = wrapper(type_name) else { return Ok(None) };
            encode_single(json, &wrapper_field(kind), &Registry::default(), &mut writer)?;
        }
    }
    Ok(Some(writer.data))
}

fn struct_value(value: &Value) -> Result<Vec<u8>, Failure> {
    let mut writer = Writer::default();
    match value {
        Value::Null => {
            writer.tag(1, Wire::Varint);
            writer.varint(0);
        }
        Value::Int(n) => {
            writer.tag(2, Wire::Fixed64);
            writer.fixed64((*n as f64).to_bits());
        }
        Value::Double(n) => {
            writer.tag(2, Wire::Fixed64);
            writer.fixed64(n.to_bits());
        }
        Value::String(text) => writer.field(3, text.as_bytes()),
        Value::Bool(flag) => {
            writer.tag(4, Wire::Varint);
            writer.varint(u64::from(*flag));
        }
        Value::Object(_) => {
            let bytes = well_known_encode(value, ".google.protobuf.Struct")?.unwrap_or_default();
            writer.field(5, &bytes);
        }
        Value::Array(_) => {
            let bytes = well_known_encode(value, ".google.protobuf.ListValue")?.unwrap_or_default();
            writer.field(6, &bytes);
        }
    }
    Ok(writer.data)
}

fn well_known_decode(
    data: &[u8],
    type_name: &str,
    registry: &Registry,
) -> Result<Option<Value>, Failure> {
    let mut reader = Reader::new(data);
    Ok(Some(match type_name {
        ".google.protobuf.Timestamp" | ".google.protobuf.Duration" => {
            let (mut seconds, mut nanos) = (0_i64, 0_i64);
            while let Some((number, wire)) = reader.tag()? {
                match number {
                    1 => seconds = reader.varint()? as i64,
                    2 => nanos = i64::from(reader.varint()? as i32),
                    _ => reader.skip(wire)?,
                }
            }
            let total = seconds as f64 + nanos as f64 / 1e9;
            if type_name.ends_with("Duration") {
                let text =
                    if total == total.round() { (total as i64).to_string() } else { gn(total, 9) };
                Value::String(format!("{text}s"))
            } else {
                Value::String(internet_time(total, nanos != 0))
            }
        }
        ".google.protobuf.Empty" => Value::Object(Vec::new()),
        ".google.protobuf.Struct" => {
            let mut object: Vec<(String, Value)> = Vec::new();
            while let Some((number, wire)) = reader.tag()? {
                if number != 1 {
                    reader.skip(wire)?;
                    continue;
                }
                let mut entry = Reader::new(reader.bytes()?);
                let (mut key, mut value) = (String::new(), Value::Null);
                while let Some((field, wire)) = entry.tag()? {
                    match field {
                        1 => key = entry.text()?,
                        2 => value = struct_decode(entry.bytes()?)?,
                        _ => entry.skip(wire)?,
                    }
                }
                match object.iter_mut().find(|(it, _)| *it == key) {
                    Some(existing) => existing.1 = value,
                    None => object.push((key, value)),
                }
            }
            Value::Object(object)
        }
        ".google.protobuf.Value" => struct_decode(data)?,
        ".google.protobuf.ListValue" => {
            let mut items = Vec::new();
            while let Some((number, wire)) = reader.tag()? {
                if number == 1 {
                    items.push(struct_decode(reader.bytes()?)?);
                } else {
                    reader.skip(wire)?;
                }
            }
            Value::Array(items)
        }
        _ => {
            let Some(kind) = wrapper(type_name) else { return Ok(None) };
            let mut found = wrapper_default(kind);
            while let Some((number, wire)) = reader.tag()? {
                if number == 1 {
                    found = value(&mut reader, &wrapper_field(kind), wire, registry)?;
                } else {
                    reader.skip(wire)?;
                }
            }
            found
        }
    }))
}

fn struct_decode(data: &[u8]) -> Result<Value, Failure> {
    let mut reader = Reader::new(data);
    let mut found = Value::Null;
    let empty = Registry::default();
    while let Some((number, wire)) = reader.tag()? {
        match number {
            1 => {
                reader.varint()?;
                found = Value::Null;
            }
            2 => found = double(f64::from_bits(reader.fixed64()?)),
            3 => found = Value::String(reader.text()?),
            4 => found = Value::Bool(reader.varint()? != 0),
            5 => {
                found = well_known_decode(reader.bytes()?, ".google.protobuf.Struct", &empty)?
                    .unwrap_or(Value::Null)
            }
            6 => {
                found = well_known_decode(reader.bytes()?, ".google.protobuf.ListValue", &empty)?
                    .unwrap_or(Value::Null)
            }
            _ => reader.skip(wire)?,
        }
    }
    Ok(found)
}

/// RFC 3339 text as seconds since 1970, as `ISO8601DateFormatter` reads it.
pub fn timestamp(text: &str) -> Option<f64> {
    let time: jiff::Timestamp = text.parse().ok()?;
    if !text.contains('T') {
        return None;
    }
    Some(time.as_second() as f64 + f64::from(time.subsec_nanosecond()) / 1e9)
}

/// `ISO8601DateFormatter`'s internet date-time in UTC, milliseconds when asked.
fn internet_time(seconds: f64, fractional: bool) -> String {
    let millis = (seconds * 1000.0).floor() as i64;
    let Ok(time) = jiff::Timestamp::from_millisecond(millis) else { return String::new() };
    let format = if fractional { "%Y-%m-%dT%H:%M:%S%.3fZ" } else { "%Y-%m-%dT%H:%M:%SZ" };
    time.strftime(format).to_string()
}

// MARK: A message to start from

/// A message's fields with an empty value each, nested messages one level
/// deep — a body to fill in, as Bruno and grpcurl's describe show.
pub fn skeleton(type_name: &str, registry: &Registry) -> Value {
    skeleton_at(type_name, registry, 0)
}

fn skeleton_at(type_name: &str, registry: &Registry, depth: usize) -> Value {
    match type_name {
        ".google.protobuf.Timestamp" => {
            return Value::String(internet_time(jiff::Timestamp::now().as_second() as f64, false));
        }
        ".google.protobuf.Duration" => return Value::String("1s".into()),
        ".google.protobuf.Struct" => return Value::Object(Vec::new()),
        _ => {}
    }
    if let Some(kind) = wrapper(type_name) {
        return wrapper_default(kind);
    }
    let Some(message) = registry.messages.get(type_name) else { return Value::Object(Vec::new()) };
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut oneofs_seen = BTreeSet::new();
    for field in &message.fields {
        // A oneof: its first field only.
        if let Some(oneof) = field.oneof_index
            && !field.proto3_optional
            && !oneofs_seen.insert(oneof)
        {
            continue;
        }
        let value = if registry.messages.get(&field.type_name).is_some_and(|it| it.is_map_entry) {
            Value::Object(Vec::new())
        } else if field.repeated {
            Value::Array(Vec::new())
        } else if field.is_message() {
            if depth < 2 {
                skeleton_at(&field.type_name, registry, depth + 1)
            } else {
                Value::Object(Vec::new())
            }
        } else if field.is_enum() {
            let first = registry.enums.get(&field.type_name).and_then(|it| it.values.first());
            Value::String(first.map(|(name, _)| name.clone()).unwrap_or_default())
        } else {
            match field.kind {
                8 => Value::Bool(false),
                9 | 12 => Value::String(String::new()),
                3 | 4 | 6 | 16 | 18 => Value::String("0".into()),
                _ => Value::Int(0),
            }
        };
        match out.iter_mut().find(|(it, _)| *it == field.json_name) {
            Some(existing) => existing.1 = value,
            None => out.push((field.json_name.clone(), value)),
        }
    }
    Value::Object(out)
}
