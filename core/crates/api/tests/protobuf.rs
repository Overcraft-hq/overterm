//! Protocol Buffers without generated code, against Swift's `Protobuf`
//! (`Tests/Answers/api`, `APIProtobufAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::import::parse_json;
use overterm_api::protobuf::{self, File, Registry, Value};
use serde_json::{Map, Value as Answer, json};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
        .collect()
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|it| format!("{it:02x}")).collect()
}

/// A double as Swift's `description` says it: shortest, `1e-05` and
/// `1e+16` past its range.
fn swift_double(value: f64) -> String {
    let magnitude = value.abs();
    if value != 0.0 && !(1e-4..1e16).contains(&magnitude) {
        let text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').expect("an exponent");
        let exponent: i32 = exponent.parse().expect("a number");
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    let text = value.to_string();
    if text.contains('.') { text } else { format!("{text}.0") }
}

fn plain(value: &Value) -> Answer {
    match value {
        Value::Null => Answer::Null,
        Value::Bool(it) => json!(it),
        Value::Int(it) => json!(it),
        Value::Double(it) => json!({ "double": swift_double(*it) }),
        Value::String(text) => json!(text),
        Value::Array(items) => items.iter().map(plain).collect(),
        Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), plain(value)))
            .collect::<Map<_, _>>()
            .into(),
    }
}

fn model(files: &[File]) -> Answer {
    files
        .iter()
        .map(|file| {
            json!({
                "name": file.name, "package": file.package, "dependencies": file.dependencies,
                "messages": file.messages.iter().map(|message| json!({
                    "fullName": message.full_name, "isMapEntry": message.is_map_entry, "oneofs": message.oneofs,
                    "fields": message.fields.iter().map(|f| json!({
                        "name": f.name, "jsonName": f.json_name, "number": f.number, "repeated": f.repeated, "type": f.kind,
                        "typeName": f.type_name, "oneofIndex": f.oneof_index, "proto3Optional": f.proto3_optional,
                        "isMessage": f.is_message(), "isEnum": f.is_enum(), "isPackable": f.is_packable(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "enums": file.enums.iter().map(|it| json!({
                    "fullName": it.full_name, "values": it.values.iter().map(|(name, number)| json!([name, number])).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "services": file.services.iter().map(|service| json!({
                    "fullName": service.full_name,
                    "methods": service.methods.iter().map(|it| json!({
                        "name": it.name, "input": it.input, "output": it.output, "kind": it.kind(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn registry() -> Registry {
    let sets = load("api", "protobuf-descriptors");
    let set = bytes(text(&sets.cases()[0].input, "hex"));
    Registry::new(&protobuf::file_set(&set).expect("the shop's descriptors"))
}

fn method(registry: &Registry, path: &str) -> Answer {
    registry
        .method(path)
        .map_or(Answer::Null, |(service, method)| json!([service.full_name, method.kind()]))
}

#[test]
fn descriptors_read() {
    load("api", "protobuf-descriptors").check(|input| match protobuf::file_set(&bytes(text(input, "hex"))) {
        Ok(files) => {
            let registry = Registry::new(&files);
            json!({
                "files": model(&files), "registryFiles": registry.files, "paths": registry.paths(),
                "messages": registry.messages.keys().collect::<Vec<_>>(), "enums": registry.enums.keys().collect::<Vec<_>>(),
                "methodChat": method(&registry, "/shop.Store/Chat"), "methodBad": method(&registry, "shop.Store/Nope"),
                "methodThree": method(&registry, "/a/b/c"),
            })
        }
        Err(failure) => json!({ "error": failure.message }),
    });
}

#[test]
fn messages_written_and_read_back() {
    let registry = registry();
    load("api", "protobuf-encode").check(|input| {
        let json = Value::from_json(&parse_json_fragment(text(input, "json")));
        match protobuf::encode(&json, text(input, "type"), &registry) {
            Ok(data) => {
                let back = match protobuf::decode(&data, text(input, "type"), &registry) {
                    Ok(value) => plain(&value),
                    Err(failure) => json!({ "error": failure.message }),
                };
                // Swift writes a message's fields in a dictionary's order:
                // its bytes are there only where every object has one key.
                let bytes = if ordered(&json) { json!(hex(&data)) } else { Answer::Null };
                json!({ "bytes": bytes, "back": back })
            }
            Err(failure) => json!({ "error": failure.message }),
        }
    });
}

fn ordered(value: &Value) -> bool {
    match value {
        Value::Object(entries) => entries.len() <= 1 && entries.iter().all(|(_, it)| ordered(it)),
        Value::Array(items) => items.iter().all(ordered),
        _ => true,
    }
}

/// JSON text that may be a fragment (`"1.5s"`, `7`), as `JSONDecoder` reads one.
fn parse_json_fragment(text: &str) -> overterm_api::import::Json {
    parse_json(&format!("[{text}]"))
        .and_then(|it| it.as_array().and_then(|items| items.first().cloned()))
        .expect("JSON")
}

#[test]
fn bytes_read_as_json() {
    let registry = registry();
    load("api", "protobuf-decode").check(|input| {
        match protobuf::decode(&bytes(text(input, "hex")), text(input, "type"), &registry) {
            Ok(value) => plain(&value),
            Err(failure) => json!({ "error": failure.message }),
        }
    });
}

fn without_now(value: Value) -> Value {
    match value {
        Value::Object(entries) => Value::Object(
            entries.into_iter().map(|(key, value)| (key, without_now(value))).collect(),
        ),
        Value::String(text) if protobuf::timestamp(&text).is_some() => {
            Value::String("<now>".into())
        }
        other => other,
    }
}

#[test]
fn skeletons_and_small_pieces() {
    let registry = registry();
    load("api", "protobuf-pieces").check(|input| {
        if let Some(name) = input["skeleton"].as_str() {
            plain(&without_now(protobuf::skeleton(name, &registry)))
        } else if let Some(value) = input["zigzag"].as_str() {
            json!(protobuf::zigzag(value.parse().expect("a number")).to_string())
        } else if let Some(value) = input["unzigzag"].as_str() {
            json!(protobuf::unzigzag(value.parse().expect("a number")).to_string())
        } else {
            json!(protobuf::camel_case(text(input, "camelCase")))
        }
    });
}
