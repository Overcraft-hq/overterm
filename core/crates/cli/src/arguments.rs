//! What `overterm` was asked to do, read from its words (Swift's
//! `CLIArguments`): the generic `call`, and a few friendlier spellings of it.

use serde_json::{Map, Number, Value};

/// A command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// `overterm`, `--help`, `help`: what the command does.
    Usage,
    /// `help <tool>`, `call <tool> --help`: a tool's own schema.
    ToolHelp(String),
    /// `tools`: the pane's tool list.
    Tools {
        json: bool,
    },
    Call(Call),
}

/// One tool's call as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Call {
    pub tool: String,
    /// `--json '{…}'`: the arguments as one JSON object.
    pub object: Option<String>,
    /// `--json -`: that object read from standard input.
    pub object_from_stdin: bool,
    pub pairs: Vec<Pair>,
    /// A bare `--json`: the answer as the bridge gave it.
    pub json: bool,
}

/// `key=value`, or `key:=<json>` when `raw`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub key: String,
    pub value: String,
    pub raw: bool,
}

/// Words it can't read: said, and exit 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageError(pub String);

fn error<T>(text: impl Into<String>) -> Result<T, UsageError> {
    Err(UsageError(text.into()))
}

/// The commands `help <word>` explains with the usage, not as a tool.
const COMMANDS: [&str; 6] = ["tools", "call", "help", "note", "notes", "browser"];

pub fn parse(words: &[String]) -> Result<Command, UsageError> {
    let Some(first) = words.first() else { return Ok(Command::Usage) };
    let rest = &words[1..];
    let has_help = |words: &[String]| words.iter().any(|word| word == "-h" || word == "--help");
    match first.as_str() {
        "-h" | "--help" => Ok(Command::Usage),
        "help" => match rest.first() {
            Some(topic) if !COMMANDS.contains(&topic.as_str()) && !topic.starts_with('-') => {
                Ok(Command::ToolHelp(topic.clone()))
            }
            _ => Ok(Command::Usage),
        },
        "tools" => {
            if has_help(rest) {
                return Ok(Command::Usage);
            }
            if !rest.iter().all(|word| word == "--json") {
                return error("tools takes only --json.");
            }
            Ok(Command::Tools { json: !rest.is_empty() })
        }
        "call" => {
            let Some(tool) = rest.first().filter(|tool| !tool.starts_with('-')) else {
                return error(
                    "call needs a tool's name: overterm call <tool> [key=value …]. overterm tools lists them.",
                );
            };
            let options = &rest[1..];
            if has_help(options) {
                return Ok(Command::ToolHelp(tool.clone()));
            }
            Ok(Command::Call(call(tool, options)?))
        }
        "note" | "notes" => Ok(Command::Call(alias(
            first,
            rest,
            &[
                ("search", "notes_search", Some("query"), true),
                ("read", "notes_read", Some("note"), false),
            ],
        )?)),
        "browser" => Ok(Command::Call(alias(
            first,
            rest,
            &[
                ("open", "browser_navigate", Some("url"), false),
                ("snapshot", "browser_snapshot", None, false),
            ],
        )?)),
        _ => error(format!("Unknown command “{first}”. overterm --help lists them.")),
    }
}

/// `call <tool>`'s options: `--json '{…}'`, `--json -`, a bare `--json`,
/// `key=value`, `key:=<json>`, and `--` before pairs that begin with a dash.
fn call(tool: &str, words: &[String]) -> Result<Call, UsageError> {
    let mut call = Call { tool: tool.to_owned(), ..Call::default() };
    let mut index = 0;
    let mut pairs_only = false;
    let set_object = |call: &mut Call, text: &str| -> Result<(), UsageError> {
        if call.object.is_some() || call.object_from_stdin {
            return error("--json '{…}' is given once.");
        }
        if text == "-" {
            call.object_from_stdin = true;
        } else {
            call.object = Some(text.to_owned());
        }
        Ok(())
    };
    while index < words.len() {
        let word = &words[index];
        index += 1;
        if !pairs_only {
            if word == "--" {
                pairs_only = true;
                continue;
            }
            if word == "--json" {
                // Followed by an object (or `-`), it is the arguments; alone, the answer is printed as JSON.
                if index < words.len()
                    && (words[index] == "-" || words[index].trim_matches(is_space).starts_with('{'))
                {
                    set_object(&mut call, &words[index])?;
                    index += 1;
                } else {
                    call.json = true;
                }
                continue;
            }
            if let Some(object) = word.strip_prefix("--json=") {
                set_object(&mut call, object)?;
                continue;
            }
            if word.starts_with('-') {
                return error(format!(
                    "Unknown option “{word}”. Arguments are key=value; -- before one that begins with a dash."
                ));
            }
        }
        call.pairs.push(pair(word)?);
    }
    Ok(call)
}

/// Spaces and tabs, as Foundation's `.whitespaces` (no line ends).
fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// `key=value`, or `key:=<json>`: the first `=` splits, a `:` just before it
/// makes the value JSON.
fn pair(word: &str) -> Result<Pair, UsageError> {
    let Some((key, value)) = word.split_once('=') else {
        return error(format!(
            "“{word}” is not key=value. overterm help <tool> lists its arguments."
        ));
    };
    let (key, raw) = match key.strip_suffix(':') {
        Some(key) => (key, true),
        None => (key, false),
    };
    if key.is_empty() {
        return error(format!("“{word}” has no key before its =."));
    }
    Ok(Pair { key: key.to_owned(), value: value.to_owned(), raw })
}

/// `<group> <verb> [words…] [--json]` as one tool and one argument.
fn alias(
    group: &str,
    words: &[String],
    verbs: &[(&str, &str, Option<&str>, bool)],
) -> Result<Call, UsageError> {
    let names = verbs.iter().map(|it| it.0).collect::<Vec<_>>().join(", ");
    let Some((verb, tool, key, joins)) =
        words.first().and_then(|verb| verbs.iter().find(|it| it.0 == verb)).copied()
    else {
        return error(format!("overterm {group} takes: {names}."));
    };
    let mut call = Call { tool: tool.to_owned(), ..Call::default() };
    let mut given = Vec::new();
    for word in &words[1..] {
        if word == "--json" {
            call.json = true;
        } else {
            given.push(word.as_str());
        }
    }
    let Some(key) = key else {
        if !given.is_empty() {
            return error(format!("overterm {group} {verb} takes nothing more."));
        }
        return Ok(call);
    };
    if given.is_empty() {
        return error(format!("overterm {group} {verb} needs its {key}."));
    }
    if !joins && given.len() != 1 {
        return error(format!(
            "overterm {group} {verb} takes one {key}; quote it if it has spaces."
        ));
    }
    call.pairs = vec![Pair { key: key.to_owned(), value: given.join(" "), raw: false }];
    Ok(call)
}

/// The arguments a call sends: the object, then each pair over it, typed as
/// the tool's schema says (`properties`, `None` when not known).
pub fn arguments(
    object: Option<&str>,
    pairs: &[Pair],
    properties: Option<&Map<String, Value>>,
) -> Result<Map<String, Value>, UsageError> {
    let mut arguments = Map::new();
    if let Some(object) = object {
        match serde_json::from_str::<Value>(object) {
            Ok(Value::Object(parsed)) => arguments = parsed,
            _ => return error("--json takes one JSON object, like '{\"key\": \"value\"}'."),
        }
    }
    for pair in pairs {
        let schema = properties.and_then(|it| it.get(&pair.key)).and_then(Value::as_object);
        arguments.insert(pair.key.clone(), value(pair, schema)?);
    }
    Ok(arguments)
}

/// One pair's value: JSON for `:=`, else as its property's type says — a
/// string when the schema says nothing.
fn value(pair: &Pair, schema: Option<&Map<String, Value>>) -> Result<Value, UsageError> {
    if pair.raw {
        return serde_json::from_str(&pair.value)
            .or_else(|_| error(format!("{}:= takes JSON, not “{}”.", pair.key, pair.value)));
    }
    let types: Vec<&str> = match schema.and_then(|it| it.get("type")) {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) if many.iter().all(Value::is_string) => {
            many.iter().filter_map(Value::as_str).collect()
        }
        _ => Vec::new(),
    };
    if types.is_empty() || types.contains(&"string") {
        return Ok(Value::String(pair.value.clone()));
    }
    let text = pair.value.trim_matches(is_space);
    if types.contains(&"integer")
        && let Some(number) = whole(text)
    {
        return Ok(Value::Number(number.into()));
    }
    if types.contains(&"number")
        && let Ok(number) = text.parse::<f64>()
    {
        // NaN and the infinities are no JSON: Swift's message for them.
        return Number::from_f64(number)
            .map(Value::Number)
            .ok_or_else(|| UsageError("the arguments aren't JSON.".into()));
    }
    if types.contains(&"boolean") {
        match text.to_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => return Ok(Value::Bool(true)),
            "false" | "no" | "0" | "off" => return Ok(Value::Bool(false)),
            _ => {}
        }
    }
    if types.contains(&"array") {
        if text.starts_with('[')
            && let Ok(Value::Array(parsed)) = serde_json::from_str(text)
        {
            return Ok(Value::Array(parsed));
        }
        // a,b,c: a list of words, each typed as the items are.
        let items = schema.and_then(|it| it.get("items")).and_then(Value::as_object);
        let mut list = Vec::new();
        for item in text.split(',').filter(|it| !it.is_empty()) {
            let item = Pair {
                key: pair.key.clone(),
                value: item.trim_matches(is_space).to_owned(),
                raw: false,
            };
            list.push(value(&item, items)?);
        }
        return Ok(Value::Array(list));
    }
    if types.contains(&"object")
        && text.starts_with('{')
        && let Ok(Value::Object(parsed)) = serde_json::from_str(text)
    {
        return Ok(Value::Object(parsed));
    }
    let wanted: Vec<String> = types
        .iter()
        .map(|it| match *it {
            "integer" => "a whole number".to_owned(),
            "number" => "a number".to_owned(),
            "boolean" => "true or false".to_owned(),
            "object" => "a JSON object".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    error(format!("“{}” takes {}, not “{}”.", pair.key, wanted.join(" or "), pair.value))
}

/// A whole number as Swift's `Int(_:)` reads one: a sign and digits.
fn whole(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}
