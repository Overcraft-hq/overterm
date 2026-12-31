//! What settings.json says, as the app takes it (Swift's `Settings`): every
//! value that fits, the rest said as problems; and a security setting the
//! file changed outside the page held, the value before in effect, until the
//! person keeps or reverts it. Its files go through [`Files`]: this is the
//! rule, the caller is the disk.
//!
//! What was last confirmed of the security settings is kept beside the file
//! (`settings-confirmed.json`), so that a change made while the app wasn't
//! running, or left unanswered at quit, is held at the next launch.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json};

use crate::edit;
use crate::held::Held;
use crate::history::{self, Event, Writer};
use crate::read;
use crate::schema::{self, Kind, SPECS};
use crate::value::Value;

/// settings.json and the confirmed record beside it.
pub trait Files {
    /// settings.json's text; `None` when there is none.
    fn settings(&self) -> Option<String>;
    /// Writes settings.json; false when it couldn't be written.
    fn write_settings(&mut self, text: &str) -> bool;
    /// settings-confirmed.json's text; `None` when there is none.
    fn confirmed(&self) -> Option<String>;
    /// Writes settings-confirmed.json; a failure only means the next launch
    /// holds against an older record.
    fn write_confirmed(&mut self, text: &str);
    /// Adds events to the security settings' history (`settings-history.jsonl`).
    /// A write that fails is the history's problem, never the setting's.
    fn add_history(&mut self, _events: &[Event]) {}
}

/// Whose text [`Store::apply`] takes, and so which security settings it holds.
#[derive(Clone, Debug)]
enum Trust {
    /// The file at the first launch that keeps a record.
    All,
    /// The app's own edit of these keys (a set, a reset, Revert); the others
    /// as the file has them. Who, for the history: none for Revert, which
    /// keeps its own event.
    Keys(BTreeSet<String>, Option<Writer>),
    /// The JSON view's Save: a security setting is the person's own only
    /// where the text changes it from the file before (`None`: that file
    /// didn't parse, so nothing is); the rest held as an outside edit.
    SavedText(Option<BTreeMap<String, Value>>),
    /// The file changed by someone else: every change held.
    Outside,
}

/// The settings in effect.
pub struct Store<F: Files> {
    files: F,
    values: BTreeMap<String, Value>,
    /// The file's own values of the security settings, not fitted, as last
    /// taken: what Revert writes back.
    taken: BTreeMap<String, Value>,
    recorded_taken: Option<BTreeMap<String, Value>>,
    held: BTreeMap<String, Held>,
    problems: Vec<String>,
    problems_parsing: bool,
    /// The file as last read or written, to tell an outside edit from ours.
    known_text: Option<String>,
    /// How many events went to the history: a list on screen reads it again.
    history_added: usize,
}

const EMPTY: &str = "{\n}\n";

impl<F: Files> Store<F> {
    /// At launch: the file against the security settings last confirmed;
    /// what changed since, by anyone, is held. With no record yet the file is
    /// taken as it is: there is nothing before to hold it against.
    pub fn launch(files: F) -> Store<F> {
        let text = files.settings();
        let mut store = Store {
            files,
            values: BTreeMap::new(),
            taken: BTreeMap::new(),
            recorded_taken: None,
            held: BTreeMap::new(),
            problems: Vec::new(),
            problems_parsing: false,
            known_text: text.clone(),
            history_added: 0,
        };
        let Some(record) = store
            .files
            .confirmed()
            .and_then(|text| read::object(&text).ok())
            .map(|object| written(&object))
        else {
            store.apply(text.as_deref().unwrap_or(""), Trust::All);
            return store;
        };
        store.taken = record.clone();
        store.recorded_taken = Some(record.clone());
        for key in schema::held_keys() {
            match record.get(key).and_then(|value| fit(key, value.clone())) {
                Some(value) => store.values.insert(key.to_owned(), value),
                None => store.values.remove(key),
            };
        }
        store.apply(text.as_deref().unwrap_or(""), Trust::Outside);
        store
    }

    /// The files, for the caller that owns them.
    pub fn files(&self) -> &F {
        &self.files
    }

    /// The files, to change them as someone else would; [`Store::reload`]
    /// then reads what changed.
    pub fn files_mut(&mut self) -> &mut F {
        &mut self.files
    }

    /// The files, the store done with.
    pub fn into_files(self) -> F {
        self.files
    }

    /// The setting's value: the file's, else its default.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.values.get(key).cloned().or_else(|| schema::spec(key)?.default_value())
    }

    /// Whether the file sets it.
    pub fn is_set(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    /// The setting as the file has it, not fitted, for an edit that writes
    /// the whole value back and must keep what it didn't change. A security
    /// setting's is the value last taken: the one before while it is held,
    /// never an agent's change the app would then write as its own. `None`
    /// when the file doesn't parse, or the value isn't one.
    pub fn file_value(&self, key: &str) -> Option<Value> {
        let object = read::object(&self.file_text()).ok()?;
        let spec = schema::spec(key);
        let default = || spec.and_then(schema::Spec::default_value);
        if spec.is_some_and(|spec| spec.held) {
            return self.taken.get(key).cloned().or_else(default);
        }
        match object.get(key) {
            None => default(),
            Some(raw) => Value::from_json(raw),
        }
    }

    /// What is wrong with the file: it doesn't parse (and nothing in it
    /// applies), or a setting's value can't be used (that one doesn't).
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The security settings the file changed outside the page, by key.
    pub fn held(&self) -> &BTreeMap<String, Held> {
        &self.held
    }

    /// The file's text, a fresh one when there is none.
    pub fn file_text(&self) -> String {
        self.files.settings().unwrap_or_else(|| EMPTY.to_owned())
    }

    /// Reads the file again: an edit made outside the page, its security
    /// settings held.
    pub fn reload(&mut self) {
        let text = self.files.settings();
        if text == self.known_text {
            return;
        }
        self.known_text = text.clone();
        self.apply(text.as_deref().unwrap_or(""), Trust::Outside);
    }

    /// Sets `key` (`None`: back to its default), editing the file in place.
    /// The app's own edit: a held key takes this value, not the file's. False
    /// when it isn't in effect: refused (a file that doesn't parse, an
    /// unknown key) or not written.
    pub fn set(&mut self, key: &str, value: Option<Value>) -> bool {
        self.set_by(key, value, Writer::OVERTERM)
    }

    /// [`Store::set`], `by` named in the security settings' history.
    pub fn set_by(&mut self, key: &str, value: Option<Value>, by: Writer) -> bool {
        let Some(spec) = schema::spec(key) else { return false };
        // An outside edit not read yet is held first: this write must not
        // carry it in as the app's own.
        self.reload();
        let stored = if value == spec.default_value() { None } else { value };
        if self.values.get(key) == stored.as_ref() && !self.held.contains_key(key) {
            return true;
        }
        if self.problems_parsing {
            return false;
        }
        let current = self.file_text();
        let mut all = self.values.clone();
        match &stored {
            Some(value) => all.insert(key.to_owned(), value.clone()),
            None => all.remove(key),
        };
        let json = stored.as_ref().map(Value::json);
        let members = stored.as_ref().and_then(Value::members);
        let text = edit::setting(&current, key, json.as_deref(), members.as_deref())
            .unwrap_or_else(|| text_of(&all));
        if !self.write(&text) {
            return false;
        }
        self.apply(&text, Trust::Keys([key.to_owned()].into(), Some(by)));
        true
    }

    /// Every one of `keys` back to its default in one write, each line taken
    /// out in place. The app's own edit: a held key takes its default.
    pub fn reset(&mut self, keys: &[&str]) -> bool {
        self.reset_by(keys, Writer::SETTINGS_PAGE)
    }

    /// [`Store::reset`], `by` named in the security settings' history.
    pub fn reset_by(&mut self, keys: &[&str], by: Writer) -> bool {
        self.reload();
        let mut known: Vec<&str> =
            keys.iter().copied().filter(|key| schema::spec(key).is_some()).collect();
        if known.is_empty() {
            return true;
        }
        if self.problems_parsing {
            return false;
        }
        known.sort_unstable();
        let current = self.file_text();
        let mut text = Some(current.clone());
        for key in &known {
            text = text.and_then(|text| edit::setting(&text, key, None, None));
        }
        let mut all = self.values.clone();
        for key in &known {
            all.remove(*key);
        }
        let written = text.unwrap_or_else(|| text_of(&all));
        if written == current && !known.iter().any(|key| self.held.contains_key(*key)) {
            return true;
        }
        if !self.write(&written) {
            return false;
        }
        let keys = known.iter().map(|key| (*key).to_owned()).collect();
        self.apply(&written, Trust::Keys(keys, Some(by)));
        true
    }

    /// The JSON view's Save: the text as typed, written even with problems.
    /// A security setting is the person's own only where the text changes it
    /// from the file on disk; saving an agent's edit as it was is no Keep.
    pub fn save(&mut self, text: &str) -> bool {
        self.reload();
        let before = read::object(self.known_text.as_deref().unwrap_or(""))
            .ok()
            .map(|object| written(&object));
        if !self.write(text) {
            return false;
        }
        self.apply(text, Trust::SavedText(before));
        true
    }

    /// Keep: the held settings take the file's values. Only what was shown:
    /// a file changed again since is shown again first.
    pub fn keep(&mut self, shown: &BTreeMap<String, Held>) {
        self.reload();
        if shown.is_empty() || *shown != self.held {
            return;
        }
        for (key, change) in shown {
            set_or_remove(&mut self.values, key, change.proposed.clone());
            set_or_remove(&mut self.taken, key, change.written.clone());
        }
        self.held.clear();
        self.record();
        let now = history::now();
        let events = shown.values().map(|it| {
            let (from, to) = (it.current.as_ref(), it.proposed.as_ref());
            Event::make(&it.key, history::Kind::Kept, None, from, to, now.clone())
        });
        self.remember(events.collect());
    }

    /// Revert: the values before written back into the file, in place.
    /// Nothing while the file doesn't parse; the values before stay in
    /// effect meanwhile.
    pub fn revert(&mut self, shown: &BTreeMap<String, Held>) {
        self.reload();
        if shown.is_empty() || *shown != self.held || self.problems_parsing {
            return;
        }
        let mut text = Some(self.file_text());
        for change in shown.values() {
            let json = change.before.as_ref().map(Value::json);
            let members = change.before.as_ref().and_then(Value::members);
            text = text.and_then(|text| {
                edit::setting(&text, &change.key, json.as_deref(), members.as_deref())
            });
        }
        let written = text.unwrap_or_else(|| text_of(&self.values));
        if !self.write(&written) {
            return;
        }
        let now = history::now();
        let events = shown.values().map(|it| {
            let (from, to) = (it.proposed.as_ref(), it.current.as_ref());
            Event::make(&it.key, history::Kind::Reverted, None, from, to, now.clone())
        });
        self.remember(events.collect());
        self.apply(&written, Trust::Keys(shown.keys().cloned().collect(), None));
    }

    /// How many events this store added to the history.
    pub fn history_added(&self) -> usize {
        self.history_added
    }

    fn remember(&mut self, events: Vec<Event>) {
        if events.is_empty() {
            return;
        }
        self.files.add_history(&events);
        self.history_added += events.len();
    }

    fn write(&mut self, text: &str) -> bool {
        if !self.files.write_settings(text) {
            return false;
        }
        self.known_text = Some(text.to_owned());
        true
    }

    /// What was taken written down when it changed: what the next launch
    /// holds the file against.
    fn record(&mut self) {
        if self.recorded_taken.as_ref() == Some(&self.taken) {
            return;
        }
        self.files.write_confirmed(&text_of(&self.taken));
        self.recorded_taken = Some(self.taken.clone());
    }

    /// Takes the text's settings: every valid one, the rest reported; a
    /// security setting changed by someone else held.
    fn apply(&mut self, text: &str, trust: Trust) {
        let object = match read::object(text) {
            Ok(object) => object,
            Err(error) => {
                self.problems_parsing = true;
                self.problems = vec![format!(
                    "settings.json doesn't parse, so none of it applies until it does: {}",
                    error.message
                )];
                return;
            }
        };
        self.problems_parsing = false;
        let mut parsed = BTreeMap::new();
        let mut found = Vec::new();
        let mut keys: Vec<&String> = object.keys().collect();
        keys.sort();
        for key in keys {
            let raw = &object[key];
            let Some(spec) = schema::spec(key) else {
                found.push(format!(
                    "\"{key}\" isn't a setting Overterm knows; it is left as it is."
                ));
                continue;
            };
            let Some(value) = Value::from_json(raw) else {
                let problem = spec
                    .problem(&Value::String(String::new()))
                    .unwrap_or_else(|| "has a value Overterm can't use".to_owned());
                found.push(format!("\"{key}\" {problem}."));
                continue;
            };
            let Some(fitted) =
                fit_number(spec.kind, value).and_then(|value| match spec.problem(&value) {
                    Some(problem) => {
                        found.push(format!("\"{key}\" {problem}; its default applies."));
                        None
                    }
                    None => Some(value),
                })
            else {
                continue;
            };
            let (kept, problems) = spec.fitted(fitted);
            found.extend(problems);
            parsed.insert(key.clone(), kept);
        }
        self.problems = found;
        let mut next = parsed.clone();
        let mut next_held = BTreeMap::new();
        let mut events = Vec::new();
        let writer = match &trust {
            Trust::Keys(_, writer) => *writer,
            Trust::SavedText(_) => Some(Writer::SETTINGS_JSON),
            Trust::All | Trust::Outside => None,
        };
        let now = history::now();
        for spec in SPECS.iter().filter(|spec| spec.held) {
            let key = spec.key;
            let written = object.get(key).and_then(Value::from_json);
            let trusted = match &trust {
                Trust::All => true,
                Trust::Keys(keys, _) => keys.contains(key),
                Trust::SavedText(before) => {
                    before.as_ref().is_some_and(|before| before.get(key) != written.as_ref())
                }
                Trust::Outside => false,
            };
            if trusted || parsed.get(key) == self.values.get(key) {
                set_or_remove(&mut self.taken, key, written);
                // The app's own change of a security setting, in the history.
                let fallback = spec.default_value();
                let (old, new) = (self.values.get(key), parsed.get(key));
                if let Some(writer) = writer.filter(|_| trusted)
                    && new.or(fallback.as_ref()) != old.or(fallback.as_ref())
                {
                    let kind = history::Kind::Changed;
                    events.push(Event::make(key, kind, Some(writer), old, new, now.clone()));
                }
                continue;
            }
            set_or_remove(&mut next, key, self.values.get(key).cloned());
            next_held.insert(
                key.to_owned(),
                Held {
                    key: key.to_owned(),
                    current: self.values.get(key).cloned(),
                    proposed: parsed.get(key).cloned(),
                    before: self.taken.get(key).cloned(),
                    written,
                },
            );
        }
        self.held = next_held;
        self.record();
        self.remember(events);
        self.values = next;
    }
}

/// A whole number where a fraction fits is fine (1 for 1.0).
fn fit_number(kind: Kind, value: Value) -> Option<Value> {
    match (kind, value) {
        (Kind::Number { .. }, Value::Int(int)) => Some(Value::Double(int as f64)),
        (_, value) => Some(value),
    }
}

/// A raw value as it would apply; `None` when the setting can't use it.
fn fit(key: &str, value: Value) -> Option<Value> {
    let spec = schema::spec(key)?;
    let fitted = fit_number(spec.kind, value)?;
    if spec.problem(&fitted).is_some() {
        return None;
    }
    Some(spec.fitted(fitted).0)
}

/// The security settings' raw values in a parsed file; absent: unset.
fn written(object: &Map<String, Json>) -> BTreeMap<String, Value> {
    schema::held_keys()
        .filter_map(|key| Some((key.to_owned(), Value::from_json(object.get(key)?)?)))
        .collect()
}

fn set_or_remove(map: &mut BTreeMap<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(value) => map.insert(key.to_owned(), value),
        None => map.remove(key),
    };
}

/// A whole file holding `values`, sorted: for a new file, or when the text
/// can't be edited in place.
pub fn text_of(values: &BTreeMap<String, Value>) -> String {
    if values.is_empty() {
        return EMPTY.to_owned();
    }
    let lines: Vec<String> =
        values.iter().map(|(key, value)| format!("  \"{key}\": {}", value.json())).collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

#[cfg(test)]
mod tests;
