//! What the MCP inspector makes of a server's answers (Swift's
//! `MCPInspector.tool`/`resource`/`prompt`/`skeleton`, `MCPContent.parts`
//! and `MCPArgumentForm.problems`), pure: the lists' items, a tool's
//! arguments to start from, what a result shows, and what is wrong with the
//! arguments before Call.

use serde_json::{Map, Value};

/// A tool the server lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    pub input_schema: Value,
    pub read_only: Option<bool>,
    pub destructive: Option<bool>,
}

impl Tool {
    pub fn of(value: &Value) -> Tool {
        let annotations = &value["annotations"];
        Tool {
            name: text(&value["name"]),
            title: value["title"].as_str().or(annotations["title"].as_str()).map(str::to_owned),
            description: text(&value["description"]),
            input_schema: value["inputSchema"].clone(),
            read_only: annotations["readOnlyHint"].as_bool(),
            destructive: annotations["destructiveHint"].as_bool(),
        }
    }

    /// The list's badge: "destructive", "read-only", or none.
    pub fn badge(&self) -> Option<&'static str> {
        if self.destructive == Some(true) {
            Some("destructive")
        } else if self.read_only == Some(true) {
            Some("read-only")
        } else {
            None
        }
    }
}

/// A resource, or a resource template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: Option<String>,
    pub is_template: bool,
}

impl Resource {
    pub fn of(value: &Value, template: bool) -> Resource {
        let uri = if template { &value["uriTemplate"] } else { &value["uri"] };
        Resource {
            uri: text(uri),
            name: text(&value["name"]),
            description: text(&value["description"]),
            mime_type: value["mimeType"].as_str().map(str::to_owned),
            is_template: template,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub description: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub name: String,
    pub description: String,
    pub arguments: Vec<Argument>,
}

impl Prompt {
    pub fn of(value: &Value) -> Prompt {
        let arguments = value["arguments"].as_array().map(Vec::as_slice).unwrap_or_default();
        Prompt {
            name: text(&value["name"]),
            description: text(&value["description"]),
            arguments: arguments
                .iter()
                .map(|it| Argument {
                    name: text(&it["name"]),
                    description: text(&it["description"]),
                    required: it["required"].as_bool().unwrap_or(false),
                })
                .collect(),
        }
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// A tool's arguments to start from: each property's default, else an
/// empty value of its type.
pub fn skeleton(schema: &Value) -> Value {
    if !schema["default"].is_null() {
        return schema["default"].clone();
    }
    let kind = schema["type"].as_str().unwrap_or(if schema["properties"].is_null() {
        ""
    } else {
        "object"
    });
    match kind {
        "object" => {
            let properties = schema["properties"].as_object();
            let out: Map<String, Value> = properties
                .into_iter()
                .flatten()
                .map(|(name, property)| (name.clone(), skeleton(property)))
                .collect();
            Value::Object(out)
        }
        "array" => Value::Array(Vec::new()),
        "string" => Value::String(
            schema["enum"].get(0).and_then(Value::as_str).unwrap_or_default().to_owned(),
        ),
        "integer" | "number" => Value::from(0),
        "boolean" => Value::Bool(false),
        _ => Value::Null,
    }
}

/// A piece of what came back, as the inspector shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    /// An image's base64, as the server sent it.
    Image {
        data: String,
        mime_type: String,
    },
    Json(Value),
}

/// A result's `content` (a tool's), `contents` (a resource's) or
/// `messages` (a prompt's); its structured content; else all of it.
pub fn parts(result: &Value) -> Vec<Part> {
    let mut out = Vec::new();
    let items = result["content"]
        .as_array()
        .or(result["contents"].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    for item in items {
        match item["type"].as_str() {
            Some("text") => out.push(Part::Text(text(&item["text"]))),
            Some("image") if item["data"].is_string() => out.push(Part::Image {
                data: text(&item["data"]),
                mime_type: text(&item["mimeType"]),
            }),
            _ => match item["text"].as_str() {
                Some(text) => out.push(Part::Text(text.to_owned())),
                None => out.push(Part::Json(item.clone())),
            },
        }
    }
    for message in result["messages"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let role = message["role"].as_str().unwrap_or_default();
        let content = &message["content"];
        let said = content["text"].as_str().map_or_else(|| pretty(content), str::to_owned);
        out.push(Part::Text(format!("{role}: {said}")));
    }
    if !result["structuredContent"].is_null() {
        out.push(Part::Json(result["structuredContent"].clone()));
    }
    if out.is_empty() {
        out.push(Part::Json(result.clone()));
    }
    out
}

/// JSON indented, as the inspector shows it.
pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// A flat property's kind, as a form would make it a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    String,
    Integer,
    Number,
    Boolean,
    Choice(Vec<String>),
}

pub(crate) fn combined(property: &Value) -> bool {
    !(property["anyOf"].is_null() && property["oneOf"].is_null() && property["allOf"].is_null())
}

/// A property's kind as one field; `None` for anything deeper.
pub fn kind_of(property: &Value) -> Option<Kind> {
    if !property.is_object() || combined(property) {
        return None;
    }
    if let Some(options) = property["enum"].as_array() {
        let strings: Vec<String> =
            options.iter().filter_map(Value::as_str).map(str::to_owned).collect();
        return (strings.len() == options.len() && !strings.is_empty())
            .then_some(Kind::Choice(strings));
    }
    // ["string", "null"]: the one that isn't null; two or more besides null
    // is no one field.
    let kind = match &property["type"] {
        Value::Array(types) => {
            let named: Vec<&str> =
                types.iter().filter_map(Value::as_str).filter(|it| *it != "null").collect();
            let nulls = usize::from(types.contains(&Value::String("null".into())));
            (named.len() == 1 && types.len() == named.len() + nulls).then(|| named[0])
        }
        other => other.as_str(),
    };
    match kind {
        Some("string") => Some(Kind::String),
        Some("integer") => Some(Kind::Integer),
        Some("number") => Some(Kind::Number),
        Some("boolean") => Some(Kind::Boolean),
        _ => None,
    }
}

fn is_whole(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

fn is_whole_number(value: &Value) -> bool {
    is_whole(value) || value.as_f64().is_some_and(|it| it == it.round())
}

/// What is wrong with the arguments for `schema`, in a person's words: not
/// JSON, not an object, a required one missing, a value of the wrong type
/// (null too, unless its type lets it be). Only the top level's properties
/// are checked, deeper schemas being the server's to judge.
pub fn problems(text: &str, schema: &Value) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return vec!["The arguments aren't JSON.".into()];
    };
    let Some(object) = value.as_object() else {
        return vec!["The arguments must be a JSON object.".into()];
    };
    let mut problems = Vec::new();
    for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !object.contains_key(name) {
            problems.push(format!("“{name}” is required."));
        }
    }
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    let mut names: Vec<&String> = properties.keys().collect();
    names.sort();
    for name in names {
        let property = &properties[name];
        let Some(given) = object.get(name) else { continue };
        if given.is_null() && allows_null(property) {
            continue;
        }
        if let Some(kind) = kind_of(property) {
            problems.extend(problem(given, name, &kind));
        } else if let Some(types) = union_types(property)
            && !types.iter().any(|it| accepts(given, it))
        {
            let said: Vec<&str> = types.iter().map(|it| said(it)).collect();
            problems.push(format!("“{name}” must be {}.", said.join(" or ")));
        }
    }
    problems
}

fn union_types(property: &Value) -> Option<Vec<String>> {
    let types = property["type"].as_array()?;
    if !property["enum"].is_null() {
        return None;
    }
    let named: Vec<&str> = types.iter().filter_map(Value::as_str).collect();
    if named.len() != types.len() {
        return None;
    }
    let listed: Vec<String> =
        named.into_iter().filter(|it| *it != "null").map(str::to_owned).collect();
    let known = ["string", "integer", "number", "boolean", "object", "array"];
    (listed.len() >= 2 && listed.iter().all(|it| known.contains(&it.as_str()))).then_some(listed)
}

fn accepts(value: &Value, kind: &str) -> bool {
    match kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_number() && is_whole_number(value),
        "number" => value.is_number(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        _ => false,
    }
}

fn said(kind: &str) -> &'static str {
    match kind {
        "string" => "text",
        "integer" => "a whole number",
        "number" => "a number",
        "boolean" => "true or false",
        "object" => "an object",
        _ => "a list",
    }
}

fn allows_null(property: &Value) -> bool {
    let null = Value::Null;
    property["type"].as_array().is_some_and(|it| it.contains(&Value::String("null".into())))
        || property["enum"].as_array().is_some_and(|it| it.contains(&null))
}

fn problem(value: &Value, name: &str, kind: &Kind) -> Option<String> {
    match kind {
        Kind::String if value.is_string() => None,
        Kind::Boolean if value.is_boolean() => None,
        Kind::Number if value.is_number() => None,
        Kind::Integer if value.is_number() && is_whole_number(value) => None,
        Kind::Choice(options)
            if value.as_str().is_some_and(|it| options.iter().any(|o| o == it)) =>
        {
            None
        }
        Kind::String => Some(format!("“{name}” must be text.")),
        Kind::Boolean => Some(format!("“{name}” must be true or false.")),
        Kind::Integer => Some(format!("“{name}” must be a whole number.")),
        Kind::Number => Some(format!("“{name}” must be a number.")),
        Kind::Choice(options) => Some(format!("“{name}” must be one of {}.", options.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_tool_its_badge_and_its_skeleton() {
        let tool = Tool::of(&json!({
            "name": "rm", "description": "Removes",
            "annotations": {"title": "Remove", "destructiveHint": true},
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string"}, "mode": {"type": "string", "enum": ["a", "b"]},
                "count": {"type": "integer", "default": 3}, "force": {"type": "boolean"},
                "tags": {"type": "array"}, "x": {}}}
        }));
        assert_eq!(tool.title.as_deref(), Some("Remove"));
        assert_eq!(tool.badge(), Some("destructive"));
        assert_eq!(
            skeleton(&tool.input_schema),
            json!({"path": "", "mode": "a", "count": 3, "force": false, "tags": [], "x": null})
        );
    }

    #[test]
    fn a_results_parts() {
        let result = json!({
            "content": [{"type": "text", "text": "hi"}, {"type": "image", "data": "AA==", "mimeType": "image/png"}, {"type": "resource", "uri": "x"}],
            "structuredContent": {"n": 1}
        });
        assert_eq!(
            parts(&result),
            [
                Part::Text("hi".into()),
                Part::Image { data: "AA==".into(), mime_type: "image/png".into() },
                Part::Json(json!({"type": "resource", "uri": "x"})),
                Part::Json(json!({"n": 1})),
            ]
        );
        let prompt =
            json!({"messages": [{"role": "user", "content": {"type": "text", "text": "Go"}}]});
        assert_eq!(parts(&prompt), [Part::Text("user: Go".into())]);
        assert_eq!(parts(&json!({"a": 1})), [Part::Json(json!({"a": 1}))]);
    }

    #[test]
    fn the_arguments_are_checked_before_call() {
        let schema = json!({"type": "object", "required": ["text", "n"], "properties": {
            "text": {"type": "string"}, "n": {"type": "integer"}, "mode": {"enum": ["a", "b"]},
            "maybe": {"type": ["string", "null"]}, "either": {"type": ["string", "integer"]}}});
        assert_eq!(problems("{", &schema), ["The arguments aren't JSON."]);
        assert_eq!(problems("[]", &schema), ["The arguments must be a JSON object."]);
        assert_eq!(problems("{}", &schema), ["“text” is required.", "“n” is required."]);
        assert_eq!(
            problems(
                r#"{"text": 1, "n": 1.5, "mode": "c", "maybe": null, "either": true}"#,
                &schema
            ),
            [
                "“either” must be text or a whole number.",
                "“mode” must be one of a, b.",
                "“n” must be a whole number.",
                "“text” must be text.",
            ]
        );
        assert!(problems(r#"{"text": "x", "n": 2.0, "either": 3}"#, &schema).is_empty());
    }
}
