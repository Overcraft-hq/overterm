//! The clipboard history's rules as Swift's `ClipboardRules` answers them
//! (`Tests/Answers/clipboard`).

use overterm_answers::{load, text, texts};
use overterm_clipboard::{
    ClipKind, ClipboardCapture, ClipboardOptions, ClipboardSnapshot, format, looks_like_secret,
};
use serde_json::{Value, json};

/// A component to nine places, as Swift's test writes it: Foundation writes a
/// double in 15 digits, which isn't always the double it was.
fn short(value: f64) -> Value {
    let value = (value * 1e9).round() / 1e9;
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

fn kind_name(kind: ClipKind) -> &'static str {
    kind.name()
}

#[test]
fn what_a_copy_is() {
    let answers = load("clipboard", "kind");
    answers.check(|input| {
        json!(kind_name(ClipKind::detect(
            text(input, "text"),
            input["isFileURL"].as_bool().expect("isFileURL")
        )))
    });
    answers.survives("text", 64, |text| ClipKind::detect(text, false));
    let colors = load("clipboard", "color");
    colors.check(|input| {
        let text = input.as_str().expect("text");
        json!({
            "isColor": ClipKind::is_color_string(text),
            "components": ClipKind::components(text).map(|it| json!([short(it.red), short(it.green), short(it.blue), short(it.alpha)])),
        })
    });
    load("clipboard", "words").check(|input| {
        let kind = ClipKind::from_name(input.as_str().expect("name")).expect("a kind");
        json!({ "symbol": kind.symbol(), "label": kind.label() })
    });
}

#[test]
fn what_looks_like_a_credential() {
    let answers = load("clipboard", "secret");
    answers.check(|input| json!(looks_like_secret(input.as_str().expect("text"))));
}

fn snapshot(input: &Value) -> ClipboardSnapshot {
    let mut text = input["text"].as_str().map(str::to_string);
    if let Some(repeated) = input["repeat"].as_array() {
        let count = usize::try_from(repeated[1].as_u64().expect("count")).expect("a count");
        text = Some(repeated[0].as_str().expect("text").repeat(count));
    }
    let image =
        input["imageBytes"].as_u64().map(|count| vec![0; usize::try_from(count).expect("a size")]);
    ClipboardSnapshot {
        types: texts(input, "types").into_iter().collect(),
        text,
        image,
        app: text_or_empty(input, "app"),
        ..ClipboardSnapshot::default()
    }
}

fn text_or_empty(input: &Value, field: &str) -> String {
    input[field].as_str().unwrap_or("").to_string()
}

fn options(input: &Value) -> ClipboardOptions {
    let mut options = ClipboardOptions {
        record_secrets: input["recordSecrets"].as_bool().expect("recordSecrets"),
        ..ClipboardOptions::default()
    };
    if let Some(bytes) = input["maxImageBytes"].as_u64() {
        options.max_image_bytes = usize::try_from(bytes).expect("a size");
    }
    if input["excludedApps"].is_array() {
        options.excluded_apps = texts(input, "excludedApps").into_iter().collect();
    }
    options
}

#[test]
fn whether_a_copy_is_kept() {
    load("clipboard", "capture").check(|input| {
        match ClipboardCapture::decide(&snapshot(&input["copy"]), &options(&input["options"])) {
            ClipboardCapture::Text { text, kind, secret } => {
                let count = text.chars().count();
                let shown = if count > 40 {
                    format!("{}×{count}", text.chars().next().expect("a character"))
                } else {
                    text
                };
                json!({ "text": shown, "kind": kind_name(kind), "secret": secret })
            }
            ClipboardCapture::Image { data, secret } => {
                json!({ "image": data.len(), "secret": secret })
            }
            ClipboardCapture::Skip { note } => json!({ "skip": note }),
        }
    });
}

#[test]
fn how_an_item_is_said() {
    load("clipboard", "bytes").check(|input| json!(format::bytes(input.as_i64().expect("a size"))));
    load("clipboard", "line").check(|input| {
        json!(format::line(
            text(input, "text"),
            usize::try_from(input["limit"].as_u64().expect("limit")).expect("a limit")
        ))
    });
    load("clipboard", "refused-key")
        .check(|input| json!(ClipboardOptions::refuses_hot_key(input.as_str().expect("a key"))));
}
