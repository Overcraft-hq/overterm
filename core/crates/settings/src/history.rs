//! The security settings' history (Swift's `SecuritySettingEvent` and
//! `SettingsHistory`, SET-N3): every change to a security setting — an outside
//! edit kept or reverted, or a change made in the app, and where — as a JSON
//! line in `settings-history.jsonl` beside settings.json, the newest
//! [`LIMIT`] kept. Values are summarised, masked and capped: a list or
//! entries by what was added, removed or changed by name, never the whole
//! value. The two apps write the same lines into the same file.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

use crate::held;
use crate::schema;
use crate::value::Value;
use crate::visible;

/// The file, beside settings.json.
pub const FILE: &str = "settings-history.jsonl";
/// The most lines the file keeps.
pub const LIMIT: usize = 1000;
/// The longest a summary or a line is kept.
pub const MAX_LENGTH: usize = 200;
/// The most lines an event keeps; the rest counted.
pub const MAX_CHANGES: usize = 20;

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An outside edit kept.
    Kept,
    /// An outside edit refused: the file written back.
    Reverted,
    /// Changed in the app (`via` says where).
    Changed,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Kept => "kept",
            Kind::Reverted => "reverted",
            Kind::Changed => "changed",
        }
    }

    fn of(word: &str) -> Option<Kind> {
        [Kind::Kept, Kind::Reverted, Kind::Changed].into_iter().find(|it| it.word() == word)
    }
}

/// Who wrote a security setting from inside the app (Swift's `SettingsWriter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writer(pub &'static str);

impl Writer {
    /// A row of the Settings page.
    pub const SETTINGS_PAGE: Writer = Writer("the Settings page");
    /// The Settings page's settings.json view, saved.
    pub const SETTINGS_JSON: Writer = Writer("settings.json on the Settings page");
    /// Kubernetes' Context Settings sheet, and the context list's Hide/Show.
    pub const KUBERNETES_CONTEXTS: Writer = Writer("Kubernetes' Context Settings");
    /// Terraform's Root Settings sheet.
    pub const TERRAFORM_ROOTS: Writer = Writer("Terraform's Root Settings");
    /// The sidebar rail's Hide menu item.
    pub const SIDEBAR: Writer = Writer("the sidebar's menu");
    /// Start and the first run's setup.
    pub const SETUP: Writer = Writer("Overterm's setup");
    /// Anything else in the app that writes a setting.
    pub const OVERTERM: Writer = Writer("Overterm");
}

/// One change to a security setting, as the history keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// ISO 8601, to the second, in UTC: `2026-12-31T10:00:00Z`.
    pub date: String,
    pub key: String,
    pub kind: Kind,
    /// Who, for [`Kind::Changed`]: a [`Writer`]'s name.
    pub via: Option<String>,
    /// The value before and after, summarised: a scalar's JSON, a list's or
    /// entries' count.
    pub from: String,
    pub to: String,
    /// What changed, a line each: names added and removed, entries changed
    /// field by field. Empty for a scalar.
    pub changes: Vec<String>,
}

impl Event {
    /// The event for `key` going `old` → `new` (None: its default), each value
    /// masked and summarised.
    pub fn make(
        key: &str,
        kind: Kind,
        via: Option<Writer>,
        old: Option<&Value>,
        new: Option<&Value>,
        date: String,
    ) -> Event {
        let fallback = schema::spec(key).and_then(schema::Spec::default_value);
        let before = old.or(fallback.as_ref()).map(masked);
        let after = new.or(fallback.as_ref()).map(masked);
        let is_many = |it: &Option<Value>| matches!(it, Some(Value::List(_) | Value::Entries(_)));
        let mut lines: Vec<String> = Vec::new();
        if is_many(&before) || is_many(&after) {
            lines = held::change(before.as_ref(), after.as_ref())
                .into_iter()
                .map(|it| it.text)
                .collect();
        }
        if lines.len() > MAX_CHANGES {
            let more = lines.len() - (MAX_CHANGES - 1);
            lines.truncate(MAX_CHANGES - 1);
            lines.push(format!("…and {more} more"));
        }
        Event {
            date,
            key: key.to_owned(),
            kind,
            via: via.map(|it| it.0.to_owned()),
            from: summary(before.as_ref()),
            to: summary(after.as_ref()),
            changes: lines.iter().map(|it| safe(it)).collect(),
        }
    }

    /// The event in words, for the list.
    pub fn said(&self) -> String {
        match self.kind {
            Kind::Kept => "Kept an edit made outside Overterm".to_owned(),
            Kind::Reverted => "Reverted an edit made outside Overterm".to_owned(),
            Kind::Changed => {
                format!("Changed in {}", self.via.as_deref().unwrap_or(Writer::OVERTERM.0))
            }
        }
    }

    /// Its line in the file, as Swift's `JSONEncoder` writes it: keys sorted,
    /// slashes not escaped, `via` left out when there is none.
    pub fn line(&self) -> String {
        let text = |it: &str| Json::String(it.to_owned()).to_string();
        let changes: Vec<String> = self.changes.iter().map(|it| text(it)).collect();
        let mut fields = vec![
            format!("\"changes\":[{}]", changes.join(",")),
            format!("\"date\":{}", text(&self.date)),
            format!("\"from\":{}", text(&self.from)),
            format!("\"key\":{}", text(&self.key)),
            format!("\"kind\":{}", text(self.kind.word())),
            format!("\"to\":{}", text(&self.to)),
        ];
        if let Some(via) = &self.via {
            fields.push(format!("\"via\":{}", text(via)));
        }
        format!("{{{}}}", fields.join(","))
    }

    /// A line of the file read back; None for one that isn't an event.
    pub fn parse(line: &str) -> Option<Event> {
        let object: Map<String, Json> = serde_json::from_str(line).ok()?;
        let text = |name: &str| object.get(name)?.as_str().map(str::to_owned);
        let changes = match object.get("changes")? {
            Json::Array(all) => {
                all.iter().map(|it| it.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?
            }
            _ => return None,
        };
        let date = text("date")?;
        date.parse::<jiff::Timestamp>().ok()?;
        let via = match object.get("via") {
            None | Some(Json::Null) => None,
            Some(Json::String(via)) => Some(via.clone()),
            Some(_) => return None,
        };
        Some(Event {
            date,
            key: text("key")?,
            kind: Kind::of(&text("kind")?)?,
            via,
            from: text("from")?,
            to: text("to")?,
            changes,
        })
    }
}

/// Now, as an event's date.
pub fn now() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A value as one short phrase: a scalar's JSON, a list's or entries' count.
pub fn summary(value: Option<&Value>) -> String {
    let count = |count: usize, one: &str, many: &str| match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    };
    match value {
        None => "unset".to_owned(),
        Some(Value::List(names)) => count(names.len(), "name", "names"),
        Some(Value::Entries(entries)) => count(entries.len(), "entry", "entries"),
        Some(Value::Records(records)) => count(records.len(), "record", "records"),
        Some(scalar) => safe(&scalar.json()),
    }
}

/// An entry's or a record's field whose name says it holds a secret, masked:
/// none should, by design, but the history is a file.
pub fn masked(value: &Value) -> Value {
    use overterm_masking::names::{is_secret_column, mask};
    match value {
        Value::Entries(entries) => Value::Entries(
            entries
                .iter()
                .map(|(name, fields)| {
                    let fields: BTreeMap<String, Value> = fields
                        .iter()
                        .map(|(field, value)| {
                            let value = match is_secret_column(field) {
                                true => Value::String(mask("x")),
                                false => masked(value),
                            };
                            (field.clone(), value)
                        })
                        .collect();
                    (name.clone(), fields)
                })
                .collect(),
        ),
        Value::Records(records) => Value::Records(
            records
                .iter()
                .map(|record| {
                    let mask = |(field, text): (&String, &String)| {
                        let text = if is_secret_column(field) { mask(text) } else { text.clone() };
                        (field.clone(), text)
                    };
                    record.iter().map(mask).collect()
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Text as the history keeps it: every token shape and URL password masked,
/// every character visible, cut at [`MAX_LENGTH`]. JSON's escaped slashes
/// read as slashes first, so a path reads as a path and a URL's password is
/// found.
pub fn safe(text: &str) -> String {
    let plain = text.replace("\\/", "/");
    let (tokens, _) = overterm_masking::tokens::mask_tokens(&plain);
    let shown = visible::displayed(&overterm_masking::names::mask_urls(&tokens));
    match shown.chars().count() > MAX_LENGTH {
        true => shown.chars().take(MAX_LENGTH).collect::<String>() + "…",
        false => shown,
    }
}

/// What reading the file found: the events newest first, how many lines
/// couldn't be read, and the problem in words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub events: Vec<Event>,
    pub unreadable: usize,
    pub problem: Option<String>,
}

/// The file's text read: `Ok(None)` there is none, `Err` it couldn't be read.
pub fn read(text: Result<Option<&str>, ()>) -> Reading {
    let text = match text {
        Ok(None) => return Reading::default(),
        Ok(Some(text)) => text,
        Err(()) => {
            return Reading {
                problem: Some(format!("{FILE} couldn't be read.")),
                ..Reading::default()
            };
        }
    };
    let mut reading = Reading::default();
    for line in text.split('\n').filter(|it| !it.is_empty()) {
        match Event::parse(line) {
            Some(event) => reading.events.push(event),
            None => reading.unreadable += 1,
        }
    }
    reading.events.reverse();
    let unreadable = reading.unreadable;
    if unreadable > 0 {
        let (lines, they) = match unreadable {
            1 => ("line", "it isn't"),
            _ => ("lines", "they aren't"),
        };
        reading.problem =
            Some(format!("{unreadable} {lines} of {FILE} couldn't be read, so {they} listed."));
    }
    reading
}

/// The file's text with `events` added at the end, the newest `limit` lines
/// kept — lines it can't read included, as they were.
pub fn appended(existing: &str, events: &[Event], limit: usize) -> String {
    let lines = existing.split('\n').filter(|it| !it.is_empty()).map(str::to_owned);
    let all: Vec<String> = lines.chain(events.iter().map(Event::line)).collect();
    let kept = &all[all.len().saturating_sub(limit)..];
    kept.join("\n") + "\n"
}

#[cfg(test)]
mod tests;
