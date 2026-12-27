//! Kafka Connect's console: a small language of Overterm's over Connect's REST
//! API, a command a line (a config's JSON may go on below it). And Connect's
//! answers as rows, secrets masked. Swift's `ConnectText`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use overterm_masking::{MASK, names};
use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

use crate::completion::CatalogTable;
use crate::result::QueryResult;
use crate::{json, units};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Info,
    Connectors,
    Status(String),
    Config(String),
    Plugins,
    Create {
        name: String,
        config: BTreeMap<String, String>,
    },
    /// `set` laid over the connector's config, `remove` taken out of it.
    Update {
        name: String,
        set: BTreeMap<String, String>,
        remove: Vec<String>,
    },
    Replace {
        name: String,
        config: BTreeMap<String, String>,
    },
    /// What an UPDATE or a REPLACE would change — read, never written.
    Diff(Box<Command>),
    Pause(String),
    Resume(String),
    Restart {
        name: String,
        task: Option<i64>,
        only_failed: bool,
    },
    Delete(String),
}

impl Command {
    pub fn writes(&self) -> bool {
        !matches!(
            self,
            Command::Info
                | Command::Connectors
                | Command::Status(_)
                | Command::Config(_)
                | Command::Plugins
                | Command::Diff(_)
        )
    }

    pub fn is_config_write(&self) -> bool {
        matches!(self, Command::Update { .. } | Command::Replace { .. })
    }

    pub fn connector(&self) -> Option<String> {
        match self {
            Command::Info | Command::Connectors | Command::Plugins => None,
            Command::Status(name)
            | Command::Config(name)
            | Command::Pause(name)
            | Command::Resume(name)
            | Command::Delete(name) => Some(name.clone()),
            Command::Create { name, .. }
            | Command::Replace { name, .. }
            | Command::Update { name, .. }
            | Command::Restart { name, .. } => Some(name.clone()),
            Command::Diff(command) => command.connector(),
        }
    }
}

/// What a new console starts with: the commands, as comments.
pub const HELP: &str = "# Kafka Connect — a command a line; a config's JSON may go on below it. # starts a comment.
#   INFO                                   the worker: version, commit, Kafka cluster
#   CONNECTORS                             every connector: type, state, tasks running, the first error
#   STATUS <connector>                     its state and each task's, with the error's trace
#   CONFIG <connector>                     its config (secret-looking values masked)
#   PLUGINS                                the connector plugins installed
#   CREATE <connector> {\"connector.class\": \"…\", …}   or CREATE {\"name\": \"…\", \"config\": {…}}
#   UPDATE <connector> {…}                 these keys laid over its config; \"key\": null removes one
#   REPLACE <connector> {…}                its whole config replaced — a key left out goes back to its default
#   DIFF UPDATE … / DIFF REPLACE …         what it would change, old → new — nothing written
#   PAUSE <connector>   RESUME <connector>
#   RESTART <connector> [FAILED | TASK n]  it and its tasks (only the failed ones), or one task
#   DELETE <connector>                     asked with its name typed
";

pub const CONNECTORS_SCHEMA: &str = "connectors";
pub const PLUGINS_SCHEMA: &str = "plugins";
pub const COMMANDS: [&str; 13] = [
    "INFO",
    "CONNECTORS",
    "STATUS",
    "CONFIG",
    "PLUGINS",
    "CREATE",
    "UPDATE",
    "REPLACE",
    "DIFF",
    "PAUSE",
    "RESUME",
    "RESTART",
    "DELETE",
];

/// Why a statement or an answer isn't one, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem(pub String);

fn problem<T>(message: impl Into<String>) -> Result<T, Problem> {
    Err(Problem(message.into()))
}

fn first_is_space(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(char::is_whitespace)
}

fn first_word(text: &str) -> String {
    text.graphemes(true)
        .take_while(|g| !first_is_space(g) && *g != "{")
        .collect::<String>()
        .to_uppercase()
}

fn trimmed(units: &[u16], range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start, range.end);
    while start < end && units::is_space(units[start]) {
        start += 1;
    }
    while end > start && units::is_space(units[end - 1]) {
        end -= 1;
    }
    start..end
}

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    let mut current: Option<Range<usize>> = None;
    let end = |current: &mut Option<Range<usize>>, ranges: &mut Vec<Range<usize>>| {
        if let Some(range) = current.take().filter(|it| !it.is_empty()) {
            ranges.push(range);
        }
    };
    let mut at = 0;
    while at < units.len() {
        let line = units::line_range(&units, at);
        at = line.end;
        let content = trimmed(&units, line);
        if content.is_empty() {
            end(&mut current, &mut ranges);
            continue;
        }
        let text = units::text(&units, content.start, content.end);
        if text.starts_with('#') {
            end(&mut current, &mut ranges);
            continue;
        }
        if COMMANDS.contains(&first_word(&text).as_str()) {
            end(&mut current, &mut ranges);
            current = Some(content);
        } else if let Some(started) = current.as_ref() {
            current = Some(started.start..content.end);
        } else {
            current = Some(content);
        }
    }
    end(&mut current, &mut ranges);
    ranges
}

struct Rest<'a> {
    graphemes: Vec<&'a str>,
    at: usize,
}

impl Rest<'_> {
    fn text(&self) -> String {
        self.graphemes[self.at..].concat()
    }

    fn blank(&self) -> bool {
        units::trim_space(&self.text()).is_empty()
    }

    fn word(&mut self) -> Option<String> {
        while self.at < self.graphemes.len() && first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
        let start = self.at;
        while self.at < self.graphemes.len() && !first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
        (self.at > start).then(|| self.graphemes[start..self.at].concat())
    }

    /// The next name: a word (up to a `{`), or a `"double-quoted"` one.
    fn token(&mut self) -> Result<Option<String>, Problem> {
        while self.at < self.graphemes.len()
            && (self.graphemes[self.at] == " " || self.graphemes[self.at] == "\t")
        {
            self.at += 1;
        }
        let Some(first) =
            self.graphemes.get(self.at).copied().filter(|it| *it != "\n" && *it != "{")
        else {
            return Ok(None);
        };
        if first != "\"" {
            let start = self.at;
            while self.at < self.graphemes.len()
                && !first_is_space(self.graphemes[self.at])
                && self.graphemes[self.at] != "{"
            {
                self.at += 1;
            }
            return Ok(Some(self.graphemes[start..self.at].concat()));
        }
        let mut out = String::new();
        let mut index = self.at + 1;
        let mut escaped = false;
        while index < self.graphemes.len() {
            let c = self.graphemes[index];
            if escaped {
                out.push_str(c);
                escaped = false;
            } else if c == "\\" {
                escaped = true;
            } else if c == "\"" {
                self.at = index + 1;
                return Ok(Some(out));
            } else {
                out.push_str(c);
            }
            index += 1;
        }
        problem("A quote isn't closed.")
    }
}

fn json_object(text: &str, usage: &str) -> Result<Map<String, Value>, Problem> {
    let body = units::trim_space(text);
    if body.is_empty() {
        return problem(usage);
    }
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(object)) => Ok(object),
        _ => problem(format!("That isn't a JSON object — {usage}")),
    }
}

/// A config's values as Connect keeps them: strings. One still masked is refused.
fn strings(object: &Map<String, Value>) -> Result<BTreeMap<String, String>, Problem> {
    let mut out = BTreeMap::new();
    for (key, value) in object {
        let Some(text) = json::text(value) else { continue };
        if value.is_array() || value.is_object() {
            return problem(format!(
                "{key}'s value is {} — Connect's config values are text.",
                if value.is_array() { "a list" } else { "an object" }
            ));
        }
        out.insert(key.clone(), text);
    }
    if let Some(key) = out.iter().find(|(_, value)| value.contains(MASK)).map(|it| it.0) {
        return problem(format!(
            "{key} is still masked ({MASK}) — CONFIG hides secrets; write the real value (or a ${{provider:path:key}} reference) instead."
        ));
    }
    Ok(out)
}

pub fn parse(statement: &str) -> Result<Command, Problem> {
    let text = units::trim_space(statement);
    let mut rest = Rest { graphemes: text.graphemes(true).collect(), at: 0 };
    while rest.at < rest.graphemes.len() && first_is_space(rest.graphemes[rest.at]) {
        rest.at += 1;
    }
    let start = rest.at;
    while rest.at < rest.graphemes.len()
        && !first_is_space(rest.graphemes[rest.at])
        && rest.graphemes[rest.at] != "{"
    {
        rest.at += 1;
    }
    let first = rest.graphemes[start..rest.at].concat();
    if first.is_empty() {
        return problem("No command.");
    }
    let verb = first.to_uppercase();
    let nothing_more =
        |rest: &Rest, usage: &str| if rest.blank() { Ok(()) } else { problem(usage) };
    let name = |rest: &mut Rest, usage: &str| match rest.token()? {
        Some(name) if !name.is_empty() => Ok(name),
        _ => problem(usage),
    };
    match verb.as_str() {
        "INFO" => nothing_more(&rest, "INFO takes nothing more.").map(|_| Command::Info),
        "CONNECTORS" => {
            nothing_more(&rest, "CONNECTORS takes nothing more.").map(|_| Command::Connectors)
        }
        "PLUGINS" => nothing_more(&rest, "PLUGINS takes nothing more.").map(|_| Command::Plugins),
        "STATUS" | "CONFIG" | "PAUSE" | "RESUME" | "DELETE" => {
            let usage = format!("{verb} takes a connector: {verb} orders-sink");
            let connector = name(&mut rest, &usage)?;
            nothing_more(&rest, &usage)?;
            Ok(match verb.as_str() {
                "STATUS" => Command::Status(connector),
                "CONFIG" => Command::Config(connector),
                "PAUSE" => Command::Pause(connector),
                "RESUME" => Command::Resume(connector),
                _ => Command::Delete(connector),
            })
        }
        "RESTART" => {
            let usage =
                "RESTART takes a connector, then FAILED or TASK n: RESTART orders-sink TASK 0";
            let connector = name(&mut rest, usage)?;
            let Some(next) = rest.word() else {
                return Ok(Command::Restart { name: connector, task: None, only_failed: false });
            };
            match next.to_uppercase().as_str() {
                "FAILED" => {
                    nothing_more(&rest, usage)?;
                    Ok(Command::Restart { name: connector, task: None, only_failed: true })
                }
                "TASK" => {
                    let Some(task) =
                        rest.word().and_then(|it| it.parse::<i64>().ok()).filter(|it| *it >= 0)
                    else {
                        return problem(usage);
                    };
                    nothing_more(&rest, usage)?;
                    Ok(Command::Restart { name: connector, task: Some(task), only_failed: false })
                }
                _ => problem(usage),
            }
        }
        "CREATE" => {
            while rest.at < rest.graphemes.len() && first_is_space(rest.graphemes[rest.at]) {
                rest.at += 1;
            }
            if rest.graphemes.get(rest.at) == Some(&"{") {
                let object =
                    json_object(&rest.text(), "CREATE's JSON is {\"name\": …, \"config\": {…}}")?;
                let (Some(name), Some(config)) = (
                    object.get("name").and_then(Value::as_str).filter(|it| !it.is_empty()),
                    object.get("config").and_then(Value::as_object),
                ) else {
                    return problem(
                        "CREATE's JSON needs a \"name\" and a \"config\" object — or CREATE <connector> {config}.",
                    );
                };
                return Ok(Command::Create { name: name.to_string(), config: strings(config)? });
            }
            let connector = name(
                &mut rest,
                "CREATE takes a connector and its config: CREATE orders-sink {\"connector.class\": \"…\"}",
            )?;
            let object = json_object(
                &rest.text(),
                &format!("CREATE {connector} takes its config as a JSON object."),
            )?;
            // The config may come wrapped, as GET /connectors/<name> answers.
            let config = object
                .get("config")
                .and_then(Value::as_object)
                .filter(|_| object.len() <= 2)
                .unwrap_or(&object);
            Ok(Command::Create { name: connector, config: strings(config)? })
        }
        "UPDATE" => {
            let connector = name(
                &mut rest,
                "UPDATE takes a connector and the keys to change: UPDATE orders-sink {\"tasks.max\": \"2\"}",
            )?;
            let object = json_object(
                &rest.text(),
                &format!("UPDATE {connector} takes the keys to change as a JSON object."),
            )?;
            let mut remove: Vec<String> = object
                .iter()
                .filter(|(_, value)| value.is_null())
                .map(|(key, _)| key.clone())
                .collect();
            remove.sort();
            let kept: Map<String, Value> =
                object.into_iter().filter(|(_, value)| !value.is_null()).collect();
            let set = strings(&kept)?;
            if set.is_empty() && remove.is_empty() {
                return problem(format!("UPDATE {connector} {{}} changes nothing."));
            }
            Ok(Command::Update { name: connector, set, remove })
        }
        "REPLACE" => {
            let connector = name(
                &mut rest,
                "REPLACE takes a connector and its whole config: REPLACE orders-sink {\"connector.class\": \"…\"}",
            )?;
            let object = json_object(
                &rest.text(),
                &format!("REPLACE {connector} takes its whole config as a JSON object."),
            )?;
            Ok(Command::Replace { name: connector, config: strings(&object)? })
        }
        "DIFF" => {
            let inner = parse(&rest.text())?;
            if inner.is_config_write() {
                Ok(Command::Diff(Box::new(inner)))
            } else {
                problem(
                    "DIFF takes an UPDATE or a REPLACE: DIFF UPDATE orders-sink {\"tasks.max\": \"2\"}",
                )
            }
        }
        _ => problem(format!(
            "Kafka Connect's console takes INFO, CONNECTORS, STATUS, CONFIG, PLUGINS, CREATE, UPDATE, REPLACE, DIFF, PAUSE, RESUME, RESTART or DELETE — not {first}."
        )),
    }
}

/// A name as the console writes it: quoted when it has to be.
pub fn quoted(name: &str) -> String {
    if !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c == '"' || c == '{') {
        return name.into();
    }
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

fn pretty(config: Map<String, Value>) -> String {
    json::serialization_pretty_unescaped(&Value::Object(config))
}

fn object_of(config: &BTreeMap<String, String>) -> Map<String, Value> {
    config.iter().map(|(key, value)| (key.clone(), Value::String(value.clone()))).collect()
}

/// A command as the console writes it.
pub fn spelled(command: &Command) -> String {
    match command {
        Command::Info => "INFO".into(),
        Command::Connectors => "CONNECTORS".into(),
        Command::Plugins => "PLUGINS".into(),
        Command::Status(name) => format!("STATUS {}", quoted(name)),
        Command::Config(name) => format!("CONFIG {}", quoted(name)),
        Command::Pause(name) => format!("PAUSE {}", quoted(name)),
        Command::Resume(name) => format!("RESUME {}", quoted(name)),
        Command::Delete(name) => format!("DELETE {}", quoted(name)),
        Command::Restart { name, task, only_failed } => format!(
            "RESTART {}{}",
            quoted(name),
            task.map(|it| format!(" TASK {it}")).unwrap_or_else(|| if *only_failed {
                " FAILED".into()
            } else {
                String::new()
            })
        ),
        Command::Create { name, config } => {
            format!("CREATE {} {}", quoted(name), pretty(object_of(config)))
        }
        Command::Update { name, set, remove } => {
            let mut object = object_of(set);
            for key in remove {
                object.entry(key.clone()).or_insert(Value::Null);
            }
            format!("UPDATE {} {}", quoted(name), pretty(object))
        }
        Command::Replace { name, config } => {
            format!("REPLACE {} {}", quoted(name), pretty(object_of(config)))
        }
        Command::Diff(command) => format!("DIFF {}", spelled(command)),
    }
}

pub fn verb(statement: &str) -> String {
    first_word(units::trim_space(statement))
}

pub fn only_reads(statement: &str) -> bool {
    parse(statement).is_ok_and(|it| !it.writes())
}

pub fn agent_reads(statement: &str) -> bool {
    only_reads(statement)
}

pub fn danger(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::Delete(name) => Some(format!(
            "DELETE removes the connector “{name}” and stops its tasks — its config is gone; what it wrote and its offsets stay in the cluster."
        )),
        Command::Update { name, .. } => Some(format!(
            "UPDATE lays these keys over “{name}”'s config, as it is when it runs, and restarts its tasks."
        )),
        Command::Replace { name, .. } => Some(format!(
            "REPLACE replaces “{name}”'s whole config — a key left out goes back to its default — and restarts its tasks."
        )),
        _ => None,
    }
}

/// An UPDATE or a REPLACE is asked with its DIFF.
pub fn preview(statement: &str) -> Option<String> {
    let command = parse(statement).ok()?;
    command.is_config_write().then(|| spelled(&Command::Diff(Box::new(command))))
}

/// A DIFF's answer as the question shows it: a line a key, the first 50.
pub fn preview_text(result: &QueryResult) -> String {
    if result.columns != ["key", "old", "new"] {
        return result.message.clone().unwrap_or_default();
    }
    if result.rows.is_empty() {
        return result.message.clone().unwrap_or_else(|| "Nothing changes.".into());
    }
    let cell = |row: &Vec<Option<String>>, at: usize| row.get(at).cloned().flatten();
    let mut lines: Vec<String> = result.message.clone().into_iter().collect();
    lines.extend(result.rows.iter().take(50).map(|row| {
        format!(
            "{}: {} → {}",
            cell(row, 0).unwrap_or_default(),
            cell(row, 1).unwrap_or_else(|| "(not set)".into()),
            cell(row, 2).unwrap_or_else(|| "(removed — back to its default)".into())
        )
    }));
    if result.rows.len() > 50 {
        lines.push(format!("… and {} keys more", result.rows.len() - 50));
    }
    lines.join("\n")
}

pub fn preview_note(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::Update { .. } => Some(
            "Its config is read again when it runs, and these keys laid over it as it is then."
                .into(),
        ),
        Command::Replace { .. } => Some("The whole config is replaced with the one given.".into()),
        _ => None,
    }
}

/// An UPDATE's config: `set` laid over `current`, `remove` taken out.
pub fn merged(
    current: &BTreeMap<String, String>,
    set: &BTreeMap<String, String>,
    remove: &[String],
) -> BTreeMap<String, String> {
    let mut out = current.clone();
    for key in remove {
        out.remove(key);
    }
    out.extend(set.iter().map(|(key, value)| (key.clone(), value.clone())));
    out
}

/// What goes from `old` to `new`, a row a key that changes, masked.
pub fn changes(
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
    connector: &str,
) -> QueryResult {
    let keys: Vec<&String> = old
        .keys()
        .chain(new.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| old.get(*key) != new.get(*key))
        .collect();
    let rows = keys
        .iter()
        .map(|key| {
            let before = old.get(*key).map(|it| shown(key, it));
            let mut after = new.get(*key).map(|it| shown(key, it));
            if let (Some(before), Some(shown_after)) = (&before, &after)
                && before == shown_after
            {
                after = Some(format!("{shown_after} (a secret — changed)"));
            }
            vec![Some((*key).clone()), before, after]
        })
        .collect();
    let message = if keys.is_empty() {
        format!("Nothing changes in {connector}'s config.")
    } else {
        let n = keys.len();
        format!(
            "{n} key{} of {connector}'s config change{}:",
            if n == 1 { "" } else { "s" },
            if n == 1 { "s" } else { "" }
        )
    };
    QueryResult {
        columns: ["key", "old", "new"].map(String::from).to_vec(),
        types: vec!["string".into(); 3],
        rows,
        message: Some(message),
        ..QueryResult::default()
    }
}

pub fn typed_name(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::Delete(name) => Some(name),
        _ => None,
    }
}

pub fn subject(statement: &str) -> Option<String> {
    parse(statement).ok()?.connector()
}

pub fn browse(table: &CatalogTable) -> Option<String> {
    (table.schema == CONNECTORS_SCHEMA).then(|| spelled(&Command::Status(table.name.clone())))
}

// MARK: Answers

/// A config value as an answer shows it: a secret's masked (but a
/// `${provider:…}` reference), a URL's password masked.
pub fn shown(key: &str, value: &str) -> String {
    let secret = names::is_secret_column(key) || key.to_lowercase().ends_with("jaas.config");
    if secret {
        return if value.starts_with("${") && value.ends_with('}') {
            value.into()
        } else {
            names::mask(value)
        };
    }
    names::mask_url(value)
}

/// An error's trace, its URLs' passwords taken out.
pub fn trace(text: Option<&str>) -> Option<String> {
    text.map(names::mask_urls)
}

fn answer(data: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(data).map_err(|_| {
        Problem(format!(
            "Kafka Connect's answer wasn't JSON: {}",
            String::from_utf8_lossy(&data[..data.len().min(200)])
        ))
    })
}

fn table(columns: &[&str], rows: Vec<Vec<Option<String>>>, message: Option<String>) -> QueryResult {
    QueryResult {
        columns: columns.iter().map(|it| it.to_string()).collect(),
        types: vec!["string".into(); columns.len()],
        rows,
        message,
        ..QueryResult::default()
    }
}

/// GET /: the worker's version, commit and Kafka cluster.
pub fn info(data: &[u8]) -> Result<QueryResult, Problem> {
    let Value::Object(info) = answer(data)? else {
        return problem("Kafka Connect's / answered no object.");
    };
    let rows = ["version", "commit", "kafka_cluster_id"]
        .iter()
        .filter_map(|key| {
            info.get(*key).map(|value| vec![Some(key.to_string()), json::text(value)])
        })
        .collect();
    Ok(table(&["key", "value"], rows, None))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub state: String,
    pub worker: Option<String>,
    pub trace: Option<String>,
}

/// One connector's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connector {
    pub name: String,
    pub kind: Option<String>,
    pub state: Option<String>,
    pub worker: Option<String>,
    pub connector_class: Option<String>,
    pub tasks: Vec<Task>,
    pub trace: Option<String>,
}

impl Connector {
    pub fn running(&self) -> usize {
        self.tasks.iter().filter(|it| it.state == "RUNNING").count()
    }

    /// The first failure's first line.
    pub fn first_error(&self) -> Option<String> {
        let trace =
            self.trace.clone().or_else(|| self.tasks.iter().find_map(|it| it.trace.clone()))?;
        trace.split('\n').find(|it| !it.is_empty()).map(String::from)
    }

    /// What the tree says beside it.
    pub fn detail(&self) -> String {
        let mut out = self.state.clone().unwrap_or_else(|| "UNKNOWN".into());
        if !self.tasks.is_empty() {
            out.push_str(&format!(" · {}/{} tasks", self.running(), self.tasks.len()));
        }
        match &self.kind {
            Some(kind) => format!("{kind} · {out}"),
            None => out,
        }
    }
}

fn string(object: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    object?.get(key)?.as_str().map(String::from)
}

pub fn connector(
    name: &str,
    status: Option<&Map<String, Value>>,
    info: Option<&Map<String, Value>>,
) -> Connector {
    let own = status.and_then(|it| it.get("connector")).and_then(Value::as_object);
    let all: Vec<&Map<String, Value>> = match status.and_then(|it| it.get("tasks")) {
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => {
            items.iter().filter_map(Value::as_object).collect()
        }
        _ => Vec::new(),
    };
    let mut tasks: Vec<Task> = all
        .iter()
        .filter_map(|task| {
            let id = task
                .get("id")
                .and_then(|it| it.as_i64().or_else(|| it.as_f64().map(|it| it as i64)))?;
            Some(Task {
                id,
                state: string(Some(task), "state").unwrap_or_else(|| "UNKNOWN".into()),
                worker: string(Some(task), "worker_id"),
                trace: trace(string(Some(task), "trace").as_deref()),
            })
        })
        .collect();
    tasks.sort_by_key(|it| it.id);
    let config = info.and_then(|it| it.get("config")).and_then(Value::as_object);
    let kind = match status.and_then(|it| it.get("type")) {
        Some(value) => value.as_str().map(String::from),
        None => string(info, "type"),
    };
    Connector {
        name: name.into(),
        kind,
        state: string(own, "state"),
        worker: string(own, "worker_id"),
        connector_class: string(config, "connector.class"),
        tasks,
        trace: trace(string(own, "trace").as_deref()),
    }
}

/// `GET /connectors?expand=status[&expand=info]`: every connector, by name.
pub fn connectors(data: &[u8]) -> Result<Vec<Connector>, Problem> {
    let answer = answer(data)?;
    if let Value::Array(items) = &answer
        && let Some(mut names) =
            items.iter().map(|it| it.as_str().map(String::from)).collect::<Option<Vec<_>>>()
    {
        names.sort();
        return Ok(names
            .into_iter()
            .map(|name| Connector {
                name,
                kind: None,
                state: None,
                worker: None,
                connector_class: None,
                tasks: Vec::new(),
                trace: None,
            })
            .collect());
    }
    let Value::Object(by_name) = answer else {
        return problem("Kafka Connect's /connectors answered no object.");
    };
    let mut keys: Vec<&String> = by_name.keys().collect();
    keys.sort();
    Ok(keys
        .into_iter()
        .map(|name| {
            let entry = by_name[name].as_object();
            connector(
                name,
                entry.and_then(|it| it.get("status")).and_then(Value::as_object),
                entry.and_then(|it| it.get("info")).and_then(Value::as_object),
            )
        })
        .collect())
}

pub fn connector_rows(connectors: &[Connector]) -> QueryResult {
    let rows = connectors
        .iter()
        .map(|c| {
            vec![
                Some(c.name.clone()),
                c.kind.clone(),
                c.state.clone(),
                Some(if c.tasks.is_empty() {
                    "0".into()
                } else {
                    format!("{}/{}", c.running(), c.tasks.len())
                }),
                c.worker.clone(),
                c.connector_class.clone(),
                c.first_error(),
            ]
        })
        .collect();
    table(&["connector", "type", "state", "tasks running", "worker", "class", "error"], rows, None)
}

/// GET /connectors/<name>/status: the connector, then each task.
pub fn status(data: &[u8]) -> Result<QueryResult, Problem> {
    let answer = answer(data)?;
    let (Some(status), Some(name)) =
        (answer.as_object(), answer.get("name").and_then(Value::as_str))
    else {
        return problem("Kafka Connect's status answered no connector.");
    };
    let c = connector(name, Some(status), None);
    let mut rows =
        vec![vec![Some("connector".into()), c.state.clone(), c.worker.clone(), c.trace.clone()]];
    rows.extend(c.tasks.iter().map(|it| {
        vec![
            Some(format!("task {}", it.id)),
            Some(it.state.clone()),
            it.worker.clone(),
            it.trace.clone(),
        ]
    }));
    let failed = std::iter::once(&c.trace)
        .chain(c.tasks.iter().map(|it| &it.trace))
        .filter(|it| it.is_some())
        .count();
    let message = format!(
        "{name}{}: {}, {} of {} tasks running{}",
        c.kind.as_ref().map(|it| format!(" ({it})")).unwrap_or_default(),
        c.state.clone().unwrap_or_else(|| "UNKNOWN".into()),
        c.running(),
        c.tasks.len(),
        if failed > 0 {
            format!(" — {failed} failed; RESTART {} FAILED restarts those.", quoted(name))
        } else {
            ".".into()
        }
    );
    Ok(table(&["of", "state", "worker", "trace"], rows, Some(message)))
}

/// A connector Connect has but no status yet: it is starting.
pub fn starting(name: &str) -> QueryResult {
    table(
        &["of", "state", "worker", "trace"],
        vec![vec![Some("connector".into()), Some("STARTING".into()), None, None]],
        Some(format!(
            "{name} has no status yet — it is starting; STATUS {} again in a moment.",
            quoted(name)
        )),
    )
}

/// GET /connectors/<name>/config: key and value, sorted, secrets masked.
pub fn config(data: &[u8]) -> Result<QueryResult, Problem> {
    let Value::Object(config) = answer(data)? else {
        return problem("Kafka Connect's config answered no object.");
    };
    let mut keys: Vec<&String> = config.keys().collect();
    keys.sort();
    let rows: Vec<Vec<Option<String>>> = keys
        .iter()
        .map(|key| vec![Some((*key).clone()), json::text(&config[*key]).map(|it| shown(key, &it))])
        .collect();
    let hidden = rows.iter().filter(|it| it[1].as_deref() == Some(MASK)).count();
    let message = (hidden > 0).then(|| {
        format!("{hidden} secret-looking value{} masked.", if hidden == 1 { "" } else { "s" })
    });
    Ok(table(&["key", "value"], rows, message))
}

/// GET /connector-plugins.
pub fn plugins(data: &[u8]) -> Result<QueryResult, Problem> {
    let list: Vec<Map<String, Value>> = match answer(data)? {
        Value::Array(items) if items.iter().all(Value::is_object) => {
            items.into_iter().filter_map(|it| it.as_object().cloned()).collect()
        }
        _ => return problem("Kafka Connect's plugins answered no list."),
    };
    let mut rows: Vec<Vec<Option<String>>> = list
        .iter()
        .map(|p| {
            vec![
                string(Some(p), "class"),
                string(Some(p), "type"),
                p.get("version").and_then(json::text),
            ]
        })
        .collect();
    rows.sort_by(|a, b| a[0].clone().unwrap_or_default().cmp(&b[0].clone().unwrap_or_default()));
    Ok(table(&["class", "type", "version"], rows, None))
}

/// The tree's plugins.
pub fn plugin_tables(data: &[u8]) -> Result<Vec<CatalogTable>, Problem> {
    Ok(plugins(data)?
        .rows
        .into_iter()
        .filter_map(|row| {
            let name = row[0].clone()?;
            let detail = [row[1].clone(), row[2].clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            Some(CatalogTable {
                schema: PLUGINS_SCHEMA.into(),
                name,
                is_view: false,
                detail: Some(detail),
            })
        })
        .collect())
}
