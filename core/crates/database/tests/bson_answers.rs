//! `overterm_database::bson` against what Swift's BSON answered
//! (`Tests/Answers/database`, `DatabaseBSONAnswerTests`).

use overterm_answers::text;
use overterm_database::bson::{Decimal128, Document, ObjectId, Value};
use serde_json::{Value as Json, json};

fn value(name: &str) -> Value {
    match name {
        "double" => Value::Double(1.5),
        "whole" => Value::Double(3.0),
        "tiny" => Value::Double(1e-7),
        "huge" => Value::Double(1e20),
        "nan" => Value::Double(f64::NAN),
        "inf" => Value::Double(f64::NEG_INFINITY),
        "string" => Value::String("it's \"q\" \\ \n\t\u{1} é😀".into()),
        "empty-doc" => Value::Document(Document::default()),
        "doc" => Value::Document(Document::new(vec![
            ("b".into(), Value::Int32(1)),
            ("a".into(), Value::Array(vec![Value::Null, Value::Bool(true)])),
        ])),
        "array" => Value::Array(vec![Value::Int64(-5), Value::String("x".into())]),
        "binary" => Value::Binary(0, vec![0, 1, 255]),
        "uuid" => Value::Binary(4, (0..16).map(|it: u8| it * 17).collect()),
        "uuid-short" => Value::Binary(4, vec![1, 2]),
        "undefined" => Value::Undefined,
        "objectId" => {
            Value::ObjectId(ObjectId::from_hex("507f1f77bcf86cd799439011").expect("an id"))
        }
        "false" => Value::Bool(false),
        "date" => Value::Date(1_700_000_000_123),
        "old-date" => Value::Date(-86_400_001),
        "null" => Value::Null,
        "regex" => Value::Regex { pattern: "a/b.*".into(), options: "xmi".into() },
        "code" => Value::Javascript("function() { return 1 }".into()),
        "symbol" => Value::Symbol("sym".into()),
        "int" => Value::Int32(-42),
        "timestamp" => Value::Timestamp(0x0000_0010_0000_0003),
        "long" => Value::Int64(i64::MAX),
        "decimal" => Value::Decimal128(Decimal128::parse("1.50").expect("a decimal")),
        "min" => Value::MinKey,
        "max" => Value::MaxKey,
        _ => Value::String("x".into()),
    }
}

#[test]
fn values() {
    overterm_answers::load("database", "bson-values").check(|input| {
        let name = text(input, "value");
        let value = value(name);
        let key = if name == "key-nul" { "a\0b" } else { name };
        let bytes = Document::new(vec![(key.into(), value.clone())]).encoded();
        let back = Document::decode(&bytes).ok();
        json!({
            "bytes": bytes,
            "shell": value.shell(),
            "cell": value.cell(),
            "type": value.type_name(),
            "int": value.int(),
            "bool": value.bool(),
            "back": back.map(|it| it.fields.iter().map(|(k, v)| json!([k, v.shell()])).collect::<Vec<_>>()),
        })
    });
}

#[test]
fn decimals() {
    let answers = overterm_answers::load("database", "bson-decimals");
    answers.check(|input| match Decimal128::parse(text(input, "text")) {
        Some(it) => {
            json!({"high": it.high.to_string(), "low": it.low.to_string(), "text": it.text()})
        }
        None => Json::Null,
    });
    answers.survives("text", 64, Decimal128::parse);
    overterm_answers::load("database", "bson-decimal-text").check(|input| {
        let number = |field: &str| text(input, field).parse::<u64>().unwrap_or(0);
        json!(Decimal128 { high: number("high"), low: number("low") }.text())
    });
    overterm_answers::load("database", "bson-object-ids")
        .check(|input| json!(ObjectId::from_hex(text(input, "hex")).map(|it| it.hex())));
}

#[test]
fn bytes_that_arent_bson() {
    overterm_answers::load("database", "bson-decode").check(|input| {
        let bytes: Vec<u8> = input["bytes"].as_array().map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect()).unwrap_or_default();
        match Document::decode(&bytes) {
            Ok(document) => json!({"fields": document.fields.iter().map(|(k, v)| json!([k, v.shell()])).collect::<Vec<_>>()}),
            Err(error) => json!({"error": error.0}),
        }
    });
}

#[test]
fn garbled_bytes_never_panic() {
    for seed in 0..2000u64 {
        let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let length = (seed % 40) as usize;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            bytes.push((state >> 33) as u8);
        }
        if bytes.len() >= 4 {
            bytes[..4].copy_from_slice(&(length as u32).to_le_bytes());
        }
        let _ = Document::decode(&bytes);
    }
}
