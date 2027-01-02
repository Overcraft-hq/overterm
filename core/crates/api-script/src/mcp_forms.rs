//! The MCP inspector's forms, pure (Swift's `MCPArgumentForm`,
//! `MCPElicitationForm`, `MCPSamplingRequest`): a tool's flat arguments as
//! fields that read and write the arguments' JSON text, an elicitation's
//! requested schema as a form and the answer it makes, and a sampling
//! request read for the person with the reply they write by hand — no model
//! is ever called.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::mcp_inspect::{Kind, combined, kind_of, pretty};

/// An object with its keys in order, whatever `serde_json` keeps them in.
fn sorted(object: BTreeMap<String, Value>) -> Value {
    let mut out = Map::new();
    for (name, value) in object {
        out.insert(name, value);
    }
    Value::Object(out)
}

fn object_of(text: &str) -> BTreeMap<String, Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(object)) => object.into_iter().collect(),
        _ => BTreeMap::new(),
    }
}

/// A number as a person writes it: a whole one without its `.0`.
fn say_number(number: f64) -> String {
    if number == number.round() && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

// MARK: A tool's arguments

/// One of a flat schema's properties, as a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgumentField {
    pub name: String,
    pub kind: Kind,
    pub required: bool,
    pub description: String,
}

/// A tool's arguments as a form, when its input schema is flat: an object
/// whose properties are each a string, a number, a whole number, a boolean
/// or one of a list of strings. Anything deeper keeps the JSON editor. The
/// form reads and writes the arguments' text, which stays what Call sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgumentForm {
    pub fields: Vec<ArgumentField>,
}

impl ArgumentForm {
    /// The form for `schema`; `None` when it isn't flat. Required fields
    /// first, each list by name.
    pub fn make(schema: &Value) -> Option<ArgumentForm> {
        if !schema.is_object() || combined(schema) {
            return None;
        }
        let kind = schema["type"].as_str().or_else(|| schema.get("properties").map(|_| "object"));
        if kind != Some("object") {
            return None;
        }
        let required: Vec<&str> =
            schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut fields = Vec::new();
        for (name, property) in schema["properties"].as_object().into_iter().flatten() {
            fields.push(ArgumentField {
                name: name.clone(),
                kind: kind_of(property)?,
                required: required.contains(&name.as_str()),
                description: property["description"].as_str().unwrap_or_default().to_owned(),
            });
        }
        fields.sort_by(|a, b| (!a.required, &a.name).cmp(&(!b.required, &b.name)));
        Some(ArgumentForm { fields })
    }

    /// The arguments' object as the text says it, empty when it isn't one.
    pub fn values(text: &str) -> BTreeMap<String, Value> {
        object_of(text)
    }

    /// What a field shows: a string as it is, a number as written, a
    /// boolean as true or false, nothing for a value that isn't there.
    pub fn display(value: Option<&Value>) -> String {
        match value {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(Value::Bool(flag)) => flag.to_string(),
            Some(Value::Number(number)) if number.is_f64() => {
                say_number(number.as_f64().unwrap_or_default())
            }
            Some(Value::Number(number)) => number.to_string(),
            Some(other) => pretty(other),
        }
    }

    /// The text with `field` set from what was typed: a number when it reads
    /// as one (else kept as typed, for the check to name), an optional field
    /// left empty taken out rather than sent as "".
    pub fn setting(field: &ArgumentField, typed: &str, text: &str) -> String {
        let mut object = object_of(text);
        let trimmed = typed.trim();
        if typed.is_empty() && !field.required && field.kind != Kind::Boolean {
            object.remove(&field.name);
        } else {
            let value = match field.kind {
                Kind::String | Kind::Choice(_) => Value::String(typed.to_owned()),
                Kind::Boolean => Value::Bool(typed == "true"),
                Kind::Integer => trimmed
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(typed.to_owned())),
                Kind::Number => {
                    if let Ok(whole) = trimmed.parse::<i64>() {
                        Value::from(whole)
                    } else if let Some(number) =
                        trimmed.parse::<f64>().ok().filter(|it| it.is_finite())
                    {
                        Value::from(number)
                    } else {
                        Value::String(typed.to_owned())
                    }
                }
            };
            object.insert(field.name.clone(), value);
        }
        pretty(&sorted(object))
    }

    /// Whether `typed` already says `stored` — "1." and "1.50" say 1 and
    /// 1.5 — so a field being typed into keeps what was typed.
    pub fn says(field: &ArgumentField, typed: &str, stored: Option<&Value>) -> bool {
        let parsed = object_of(&Self::setting(field, typed, "{}")).remove(&field.name);
        match (parsed.as_ref(), stored) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
            (a, b) => a == b,
        }
    }
}

// MARK: Elicitation

/// One of a choice's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    Text {
        format: Option<String>,
        min_length: Option<usize>,
        max_length: Option<usize>,
        pattern: Option<String>,
    },
    Number {
        integer: bool,
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    Boolean,
    Choice(Vec<Choice>),
    Choices {
        choices: Vec<Choice>,
        min_items: Option<usize>,
        max_items: Option<usize>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub title: String,
    pub description: String,
    pub required: bool,
    pub kind: FieldKind,
    pub default: Value,
}

/// An `elicitation/create` request's `requestedSchema` as a form (form
/// mode): a flat object of primitive properties — strings (with `format`
/// email, uri, date, date-time, lengths, a pattern), numbers and integers
/// (minimum, maximum), booleans, single choices (`enum`, or `oneOf` of
/// `const`/`title`, the older `enumNames` too) and several (an array of such
/// `items`) — each with its default.
#[derive(Clone, Debug, PartialEq)]
pub struct ElicitationForm {
    pub message: String,
    pub fields: Vec<Field>,
    /// Properties the form can't show (nested, unknown types): said, and the
    /// request can still be declined.
    pub unsupported: Vec<String>,
}

fn count(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|it| usize::try_from(it).ok())
}

fn choices(schema: &Value) -> Option<Vec<Choice>> {
    let options = schema["oneOf"].as_array().or_else(|| schema["anyOf"].as_array());
    if let Some(options) = options.filter(|it| !it.is_empty()) {
        let list: Vec<Choice> = options
            .iter()
            .filter_map(|option| {
                let value = option["const"].as_str()?.to_owned();
                let title = option["title"].as_str().map_or_else(|| value.clone(), str::to_owned);
                Some(Choice { value, title })
            })
            .collect();
        return (list.len() == options.len()).then_some(list);
    }
    let values: Vec<&str> =
        schema["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if values.is_empty() {
        return None;
    }
    let names: Vec<&str> =
        schema["enumNames"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    Some(
        values
            .iter()
            .enumerate()
            .map(|(at, value)| Choice {
                value: (*value).to_owned(),
                title: if names.len() == values.len() { names[at] } else { value }.to_owned(),
            })
            .collect(),
    )
}

fn field_kind(property: &Value) -> Option<FieldKind> {
    match property["type"].as_str()? {
        "string" => {
            Some(choices(property).map(FieldKind::Choice).unwrap_or_else(|| FieldKind::Text {
                format: property["format"].as_str().map(str::to_owned),
                min_length: count(&property["minLength"]),
                max_length: count(&property["maxLength"]),
                pattern: property["pattern"].as_str().map(str::to_owned),
            }))
        }
        kind @ ("number" | "integer") => Some(FieldKind::Number {
            integer: kind == "integer",
            minimum: property["minimum"].as_f64(),
            maximum: property["maximum"].as_f64(),
        }),
        "boolean" => Some(FieldKind::Boolean),
        "array" => Some(FieldKind::Choices {
            choices: choices(&property["items"])?,
            min_items: count(&property["minItems"]),
            max_items: count(&property["maxItems"]),
        }),
        _ => None,
    }
}

fn format_problem(text: &str, format: &str) -> Option<&'static str> {
    let matches = |pattern: &str| regex::Regex::new(pattern).is_ok_and(|it| it.is_match(text));
    match format {
        "email" => (!matches(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")).then_some("must be an email address."),
        "uri" => {
            (!matches(r"^[A-Za-z][A-Za-z0-9+.\-]*:")).then_some("must be a URI with a scheme.")
        }
        "date" => (!matches(r"^\d{4}-\d{2}-\d{2}$")).then_some("must be a date (YYYY-MM-DD)."),
        "date-time" => text
            .parse::<jiff::Timestamp>()
            .is_err()
            .then_some("must be a date and time (ISO 8601)."),
        _ => None,
    }
}

impl ElicitationForm {
    pub fn make(params: &Value) -> ElicitationForm {
        let schema = &params["requestedSchema"];
        let required: Vec<&str> =
            schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let empty = Map::new();
        let properties = schema["properties"].as_object().unwrap_or(&empty);
        let mut names: Vec<&String> = properties.keys().collect();
        names.sort_by_key(|name| (!required.contains(&name.as_str()), name.as_str()));
        let (mut fields, mut unsupported) = (Vec::new(), Vec::new());
        for name in names {
            let property = &properties[name];
            let Some(kind) = field_kind(property) else {
                unsupported.push(name.clone());
                continue;
            };
            fields.push(Field {
                name: name.clone(),
                title: property["title"].as_str().unwrap_or(name).to_owned(),
                description: property["description"].as_str().unwrap_or_default().to_owned(),
                required: required.contains(&name.as_str()),
                kind,
                default: property["default"].clone(),
            });
        }
        let message = params["message"].as_str().unwrap_or_default().to_owned();
        ElicitationForm { message, fields, unsupported }
    }

    /// Each field's value to start from: its default, else nothing (a
    /// boolean's `false`).
    pub fn initial_values(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        for field in &self.fields {
            if !field.default.is_null() {
                out.insert(field.name.clone(), field.default.clone());
            } else if field.kind == FieldKind::Boolean {
                out.insert(field.name.clone(), Value::Bool(false));
            }
        }
        out
    }

    /// Text typed into a field as the value it stands for: a number field's
    /// text a number when it is one, else kept as text for `problems`.
    pub fn value(typed: &str, field: &Field) -> Value {
        let trimmed = typed.trim();
        if trimmed.is_empty() {
            return Value::Null;
        }
        if let FieldKind::Number { integer, .. } = field.kind {
            if integer && let Ok(whole) = trimmed.parse::<i64>() {
                return Value::from(whole);
            }
            if !integer && let Ok(number) = trimmed.parse::<f64>() {
                return if number == number.round() && number.abs() < 1e15 {
                    Value::from(number as i64)
                } else {
                    Value::from(number)
                };
            }
        }
        Value::String(typed.to_owned())
    }

    /// What a field shows for its value.
    pub fn display(value: Option<&Value>) -> String {
        match value {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::Bool(flag)) => flag.to_string(),
            _ => String::new(),
        }
    }

    /// What is wrong with `values` against the schema; empty when Accept may
    /// send.
    pub fn problems(&self, values: &BTreeMap<String, Value>) -> Vec<String> {
        let mut out = Vec::new();
        for field in &self.fields {
            let title = &field.title;
            let value = values.get(&field.name).unwrap_or(&Value::Null);
            let empty = value.is_null()
                || value.as_str() == Some("")
                || value.as_array().is_some_and(Vec::is_empty);
            if empty {
                if field.required {
                    out.push(format!("“{title}” is required."));
                }
                continue;
            }
            match &field.kind {
                FieldKind::Text { format, min_length, max_length, pattern } => {
                    let Some(text) = value.as_str() else {
                        out.push(format!("“{title}” must be text."));
                        continue;
                    };
                    let length = text.chars().count();
                    if let Some(least) = min_length.filter(|it| length < *it) {
                        out.push(format!("“{title}” needs at least {least} characters."));
                    }
                    if let Some(most) = max_length.filter(|it| length > *it) {
                        out.push(format!("“{title}” takes at most {most} characters."));
                    }
                    if let Some(pattern) = pattern
                        && !regex::Regex::new(pattern).is_ok_and(|it| it.is_match(text))
                    {
                        out.push(format!("“{title}” must match {pattern}."));
                    }
                    if let Some(problem) = format.as_deref().and_then(|it| format_problem(text, it))
                    {
                        out.push(format!("“{title}” {problem}"));
                    }
                }
                FieldKind::Number { integer, minimum, maximum } => {
                    let number = match value {
                        Value::Number(number) if number.is_i64() || number.is_u64() => {
                            number.as_f64()
                        }
                        Value::Number(number) if !integer => number.as_f64(),
                        _ => None,
                    };
                    let Some(number) = number else {
                        let kind = if *integer { "a whole number" } else { "a number" };
                        out.push(format!("“{title}” must be {kind}."));
                        continue;
                    };
                    if let Some(least) = minimum.filter(|it| number < *it) {
                        out.push(format!("“{title}” must be at least {}.", say_number(least)));
                    }
                    if let Some(most) = maximum.filter(|it| number > *it) {
                        out.push(format!("“{title}” must be at most {}.", say_number(most)));
                    }
                }
                FieldKind::Boolean => {
                    if !value.is_boolean() {
                        out.push(format!("“{title}” must be true or false."));
                    }
                }
                FieldKind::Choice(choices) => {
                    if !choices.iter().any(|it| Some(it.value.as_str()) == value.as_str()) {
                        out.push(format!("“{title}” must be one of the choices."));
                    }
                }
                FieldKind::Choices { choices, min_items, max_items } => {
                    let picked: Vec<&str> =
                        value.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    if picked.iter().any(|item| !choices.iter().any(|it| it.value == *item)) {
                        out.push(format!("“{title}” has a value not offered."));
                    }
                    if let Some(least) = min_items.filter(|it| picked.len() < *it) {
                        out.push(format!("“{title}” needs at least {least} picked."));
                    }
                    if let Some(most) = max_items.filter(|it| picked.len() > *it) {
                        out.push(format!("“{title}” takes at most {most}."));
                    }
                }
            }
        }
        out
    }

    /// Accept's `content`: only the fields with a value.
    pub fn content(&self, values: &BTreeMap<String, Value>) -> Value {
        let mut out = BTreeMap::new();
        for field in &self.fields {
            let Some(value) = values.get(&field.name) else { continue };
            if value.is_null() || value.as_str() == Some("") {
                continue;
            }
            out.insert(field.name.clone(), value.clone());
        }
        sorted(out)
    }

    /// The three answers: `accept` with its content, `decline`, `cancel`.
    pub fn result(action: &str, content: Option<Value>) -> Value {
        let mut out = BTreeMap::new();
        out.insert("action".to_owned(), Value::String(action.to_owned()));
        if action == "accept"
            && let Some(content) = content
        {
            out.insert("content".to_owned(), content);
        }
        sorted(out)
    }
}

// MARK: Sampling

/// A `sampling/createMessage` request, read for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplingRequest {
    /// Each message's role and text.
    pub messages: Vec<(String, String)>,
    pub system_prompt: Option<String>,
    pub max_tokens: Option<i64>,
    pub model_hints: Vec<String>,
}

/// What the sampling spec says a client returns when the person refuses.
pub const REJECTED_CODE: i64 = -1;

impl SamplingRequest {
    pub fn make(params: &Value) -> SamplingRequest {
        let messages = params["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|message| {
                let content = &message["content"];
                let parts =
                    content.as_array().map_or_else(|| vec![content], |it| it.iter().collect());
                let text: Vec<String> = parts
                    .into_iter()
                    .map(|part| match part["type"].as_str() {
                        Some("text") => part["text"].as_str().unwrap_or_default().to_owned(),
                        Some(kind @ ("image" | "audio")) => {
                            format!("[{kind} {}]", part["mimeType"].as_str().unwrap_or_default())
                        }
                        _ => pretty(part),
                    })
                    .collect();
                let role = message["role"].as_str().unwrap_or_default().to_owned();
                (role, text.join("\n"))
            })
            .collect();
        let model_hints = params["modelPreferences"]["hints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|it| it["name"].as_str().map(str::to_owned))
            .collect();
        SamplingRequest {
            messages,
            system_prompt: params["systemPrompt"].as_str().map(str::to_owned),
            max_tokens: params["maxTokens"].as_i64(),
            model_hints,
        }
    }

    /// The model the reply says, to start from: the server's first hint.
    pub fn suggested_model(&self) -> String {
        self.model_hints.first().cloned().unwrap_or_else(|| "written-by-hand".into())
    }

    /// The reply (`CreateMessageResult`): its role, a text content, the
    /// model named, `endTurn`.
    pub fn result(model: &str, role: &str, text: &str) -> Value {
        let model = if model.trim().is_empty() { "written-by-hand" } else { model };
        serde_json::json!({
            "role": role,
            "content": {"type": "text", "text": text},
            "model": model,
            "stopReason": "endTurn",
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_flat_schema_is_a_form() {
        let schema = json!({"type": "object", "required": ["text"], "properties": {
            "text": {"type": "string", "description": "What to echo"},
            "count": {"type": "integer"}, "loud": {"type": "boolean"},
            "mode": {"enum": ["a", "b"]}, "maybe": {"type": ["number", "null"]}}});
        let form = ArgumentForm::make(&schema).unwrap();
        let names: Vec<&str> = form.fields.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["text", "count", "loud", "maybe", "mode"]);
        assert!(form.fields[0].required);
        assert_eq!(form.fields[0].description, "What to echo");
        assert_eq!(form.fields[3].kind, Kind::Number);
        assert_eq!(form.fields[4].kind, Kind::Choice(vec!["a".into(), "b".into()]));
        // Anything deeper keeps the JSON editor.
        let deep = json!({"type": "object", "properties": {"o": {"type": "object"}}});
        assert_eq!(ArgumentForm::make(&deep), None);
        assert_eq!(ArgumentForm::make(&json!({"anyOf": []})), None);
        let either = json!({"properties": {"e": {"type": ["string", "integer"]}}});
        assert_eq!(ArgumentForm::make(&either), None);
        assert_eq!(ArgumentForm::make(&json!({"properties": {}})).unwrap().fields, []);
    }

    #[test]
    fn a_field_typed_is_the_arguments_text() {
        let schema = json!({"type": "object", "required": ["text"], "properties": {
            "text": {"type": "string"}, "count": {"type": "integer"},
            "ratio": {"type": "number"}, "loud": {"type": "boolean"}}});
        let form = ArgumentForm::make(&schema).unwrap();
        let field = |name: &str| form.fields.iter().find(|it| it.name == name).unwrap();
        let text = ArgumentForm::setting(field("text"), "hi", "{}");
        let text = ArgumentForm::setting(field("count"), "3", &text);
        let text = ArgumentForm::setting(field("ratio"), "1.5", &text);
        let text = ArgumentForm::setting(field("loud"), "true", &text);
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({"text": "hi", "count": 3, "ratio": 1.5, "loud": true})
        );
        assert!(text.find("count").unwrap() < text.find("text").unwrap(), "keys in order");
        // Not a number: kept as typed for the check to name.
        let wrong = ArgumentForm::setting(field("count"), "three", &text);
        assert_eq!(ArgumentForm::values(&wrong)["count"], json!("three"));
        // An optional field emptied is taken out; a required one stays "".
        let out = ArgumentForm::setting(field("ratio"), "", &text);
        assert!(!ArgumentForm::values(&out).contains_key("ratio"));
        let kept = ArgumentForm::setting(field("text"), "", &text);
        assert_eq!(ArgumentForm::values(&kept)["text"], json!(""));
        // What the fields show.
        let values = ArgumentForm::values(&text);
        assert_eq!(ArgumentForm::display(values.get("ratio")), "1.5");
        assert_eq!(ArgumentForm::display(values.get("loud")), "true");
        assert_eq!(ArgumentForm::display(None), "");
        assert_eq!(ArgumentForm::display(Some(&json!(2.0))), "2");
        // "1." and "1.50" already say what is stored.
        assert!(ArgumentForm::says(field("ratio"), "1.50", Some(&json!(1.5))));
        assert!(ArgumentForm::says(field("ratio"), "1.", Some(&json!(1))));
        assert!(!ArgumentForm::says(field("ratio"), "15", Some(&json!(1.5))));
        // Text that isn't an object starts again from nothing.
        assert_eq!(ArgumentForm::values("[1]"), BTreeMap::new());
    }

    fn elicitation() -> ElicitationForm {
        ElicitationForm::make(&json!({
            "message": "Who are you?",
            "requestedSchema": {"type": "object", "required": ["name", "age"], "properties": {
                "name": {"type": "string", "title": "Name", "minLength": 2, "default": "Ada"},
                "age": {"type": "integer", "minimum": 0, "maximum": 150},
                "email": {"type": "string", "format": "email"},
                "site": {"type": "string", "format": "uri"},
                "born": {"type": "string", "format": "date"},
                "at": {"type": "string", "format": "date-time"},
                "code": {"type": "string", "pattern": "^[A-Z]{3}$"},
                "subscribe": {"type": "boolean"},
                "size": {"type": "string", "oneOf": [{"const": "s", "title": "Small"}, {"const": "l", "title": "Large"}]},
                "color": {"type": "string", "enum": ["r", "g"], "enumNames": ["Red", "Green"]},
                "tags": {"type": "array", "items": {"enum": ["x", "y", "z"]}, "maxItems": 2},
                "nested": {"type": "object"}
            }}
        }))
    }

    #[test]
    fn an_elicitations_schema_is_a_form() {
        let form = elicitation();
        assert_eq!(form.message, "Who are you?");
        let names: Vec<&str> = form.fields.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "age",
                "name",
                "at",
                "born",
                "code",
                "color",
                "email",
                "site",
                "size",
                "subscribe",
                "tags"
            ]
        );
        assert_eq!(form.unsupported, ["nested"]);
        assert_eq!(form.fields[1].title, "Name");
        let color = form.fields.iter().find(|it| it.name == "color").unwrap();
        assert_eq!(
            color.kind,
            FieldKind::Choice(vec![
                Choice { value: "r".into(), title: "Red".into() },
                Choice { value: "g".into(), title: "Green".into() }
            ])
        );
        let initial = form.initial_values();
        assert_eq!(initial["name"], json!("Ada"));
        assert_eq!(initial["subscribe"], json!(false));
        assert!(!initial.contains_key("age"));
    }

    #[test]
    fn accept_checks_the_form_first() {
        let form = elicitation();
        let mut values = form.initial_values();
        assert_eq!(form.problems(&values), ["“age” is required."]);
        let age = &form.fields[0];
        values.insert("age".into(), ElicitationForm::value("200", age));
        values.insert("name".into(), json!("A"));
        values.insert("email".into(), json!("nope"));
        values.insert("site".into(), json!("example.com"));
        values.insert("born".into(), json!("1815-12"));
        values.insert("at".into(), json!("yesterday"));
        values.insert("code".into(), json!("abc"));
        values.insert("size".into(), json!("m"));
        values.insert("tags".into(), json!(["x", "y", "w"]));
        assert_eq!(
            form.problems(&values),
            [
                "“age” must be at most 150.",
                "“Name” needs at least 2 characters.",
                "“at” must be a date and time (ISO 8601).",
                "“born” must be a date (YYYY-MM-DD).",
                "“code” must match ^[A-Z]{3}$.",
                "“email” must be an email address.",
                "“site” must be a URI with a scheme.",
                "“size” must be one of the choices.",
                "“tags” has a value not offered.",
                "“tags” takes at most 2.",
            ]
        );
        values.insert("age".into(), ElicitationForm::value("1.5", age));
        assert_eq!(form.problems(&values)[0], "“age” must be a whole number.");
        values.insert("age".into(), ElicitationForm::value(" 36 ", age));
        values.insert("name".into(), json!("Ada"));
        values.insert("email".into(), json!("ada@example.com"));
        values.insert("site".into(), json!("https://example.com"));
        values.insert("born".into(), json!("1815-12-10"));
        values.insert("at".into(), json!("1843-07-01T10:00:00Z"));
        values.insert("code".into(), json!("ADA"));
        values.insert("size".into(), json!("s"));
        values.insert("tags".into(), json!(["x"]));
        values.insert("color".into(), json!(""));
        assert_eq!(form.problems(&values), Vec::<String>::new());
        let content = form.content(&values);
        assert_eq!(content["age"], json!(36));
        assert!(content.get("color").is_none(), "an empty field isn't sent");
        assert_eq!(
            ElicitationForm::result("accept", Some(json!({"a": 1}))),
            json!({"action": "accept", "content": {"a": 1}})
        );
        assert_eq!(
            ElicitationForm::result("decline", Some(json!({}))),
            json!({"action": "decline"})
        );
        assert_eq!(ElicitationForm::display(Some(&json!(36))), "36");
        assert_eq!(ElicitationForm::value("", age), Value::Null);
    }

    #[test]
    fn a_sampling_request_read_and_answered_by_hand() {
        let request = SamplingRequest::make(&json!({
            "messages": [
                {"role": "user", "content": {"type": "text", "text": "Hi"}},
                {"role": "user", "content": [{"type": "image", "mimeType": "image/png", "data": "AA=="}, {"type": "text", "text": "this"}]}
            ],
            "systemPrompt": "Be brief", "maxTokens": 100,
            "modelPreferences": {"hints": [{"name": "claude-sonnet"}, {"name": "other"}]}
        }));
        assert_eq!(
            request.messages,
            [
                ("user".to_owned(), "Hi".to_owned()),
                ("user".to_owned(), "[image image/png]\nthis".to_owned())
            ]
        );
        assert_eq!(request.system_prompt.as_deref(), Some("Be brief"));
        assert_eq!(request.max_tokens, Some(100));
        assert_eq!(request.suggested_model(), "claude-sonnet");
        assert_eq!(SamplingRequest::make(&json!({})).suggested_model(), "written-by-hand");
        assert_eq!(
            SamplingRequest::result(" ", "assistant", "Hello"),
            json!({"role": "assistant", "content": {"type": "text", "text": "Hello"},
                   "model": "written-by-hand", "stopReason": "endTurn"})
        );
    }
}
