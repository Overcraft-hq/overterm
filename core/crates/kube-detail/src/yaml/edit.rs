//! An object as a person edits it: a text in memory that is never a file, without what only
//! the server says of it. What looks like a password in an environment is masked in it as in
//! all that is shown, and what is still masked when it is applied is what it was.

use std::collections::HashMap;

use overterm_masking::MASK;
use overterm_masking::names::masked;
use saphyr_parser::Parser;
use serde_json::Value;

use super::{masking, read, write};
use crate::history::compare::{self, Line};
use crate::object::Object;

/// What the server keeps of its own beside a name, and no person writes.
pub(super) const SERVERS: [&str; 8] = [
    "creationTimestamp",
    "deletionGracePeriodSeconds",
    "deletionTimestamp",
    "generation",
    "managedFields",
    "resourceVersion",
    "selfLink",
    "uid",
];
/// How many fields that stay all the same are named.
const FEW: usize = 5;

/// The text while somebody edits it, against the object as it is followed.
#[derive(Clone, Debug)]
pub struct Buffer {
    uid: String,
    version: Option<String>,
    /// The text that was begun with, which is how the object was served.
    base: String,
    pub now: Now,
    /// What was typed is applied, and the object isn't served so yet.
    awaits: bool,
}

/// What became of the object since its text was taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Now {
    #[default]
    Same,
    /// Somebody changed it under the edits: how it is now.
    Moved(String),
    /// Another object has its name.
    Replaced,
    Gone,
}

impl Buffer {
    pub fn new(object: &Object) -> Result<Self, String> {
        let uid = object.uid().ok_or("The server doesn't say which object it is.")?;
        let version = object.version().map(Into::into);
        let base = text(object.json())?;
        Ok(Self { uid: uid.into(), version, base, now: Now::Same, awaits: false })
    }

    /// The text of an object that isn't there yet.
    pub fn of_new(text: String) -> Self {
        Self { uid: String::new(), version: None, base: text, now: Now::Same, awaits: false }
    }

    pub fn uid(&self) -> &str {
        &self.uid
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The object as it is served now. The text to go on with, where nobody has typed
    /// anything that it would take away.
    pub fn served(&mut self, object: &Object, typed: &str) -> Option<String> {
        if object.uid() != Some(&*self.uid) {
            self.now = Now::Replaced;
            return None;
        }
        if self.version.as_deref() == object.version() {
            // It was gone for a moment.
            if matches!(self.now, Now::Gone | Now::Replaced) {
                self.now = Now::Same;
            }
            return None;
        }
        // What can't be written as it is isn't taken: the edits end as they are refused.
        let text = text(object.json()).ok()?;
        self.version = object.version().map(Into::into);
        self.awaits = false;
        if text == self.base {
            self.now = Now::Same;
        } else if typed == self.base {
            (self.base, self.now) = (text.clone(), Now::Same);
            return Some(text);
        } else {
            self.now = Now::Moved(text);
        }
        None
    }

    pub fn gone(&mut self) {
        self.now = Now::Gone;
    }

    /// What was `sent` is what the object is now. The text to go on with, where the server
    /// has served it already.
    pub fn applied(&mut self, sent: &str, typed: &str) -> Option<String> {
        self.base = sent.into();
        match std::mem::take(&mut self.now) {
            Now::Moved(text) if text == typed || sent == typed => {
                self.base.clone_from(&text);
                (text != typed).then_some(text)
            }
            Now::Moved(text) => {
                self.base = text;
                None
            }
            now => {
                (self.now, self.awaits) = (now, true);
                None
            }
        }
    }

    /// Whether the server's next word on it is still to come.
    pub fn awaits(&self) -> bool {
        self.awaits
    }

    /// The edits go on over what the server has now, and would undo what changed there: the
    /// difference shows it.
    pub fn keep(&mut self) {
        if let Now::Moved(text) = &mut self.now {
            self.base = std::mem::take(text);
            self.now = Now::Same;
        }
    }

    /// The server's text, in place of the edits.
    pub fn take(&mut self) -> String {
        self.keep();
        self.base.clone()
    }
}

/// Without what the server says of it: its state, its versions, who wrote what.
fn editable(object: &Value) -> Value {
    let mut object = object.clone();
    crate::object::strip(&mut object);
    if let Some(whole) = object.as_object_mut() {
        whole.remove("status");
    }
    if let Some(metadata) = object.get_mut("metadata").and_then(Value::as_object_mut) {
        metadata.retain(|key, _| !SERVERS.contains(&&**key));
    }
    object
}

/// What a person edits of it. Refused where it wouldn't be read back as it is written.
pub fn text(object: &Value) -> Result<String, String> {
    let shown = masking(&editable(object));
    let text = write(&shown);
    match read(&text) {
        Some(again) if again == shown => Ok(text),
        _ => Err("There is something in it that this version can't write as YAML and read back \
                  the same, so it isn't edited here."
            .into()),
    }
}

/// What is typed as the object to be applied over `live`, with what is still masked as it is
/// there. It is that object at that version and no other.
pub fn manifest(typed: &str, live: &Value) -> Result<Value, String> {
    let Some(mut object) = read(typed).filter(Value::is_object) else {
        return Err(trouble(typed)
            .unwrap_or_else(|| "It has to be one object in YAML, and no more than one.".into()));
    };
    for field in ["apiVersion", "kind"] {
        same(field, &object[field], &live[field])?;
    }
    let was = &live["metadata"];
    let metadata = object.get_mut("metadata").and_then(Value::as_object_mut);
    let Some(metadata) = metadata else { return Err("It has no metadata any more.".into()) };
    same("metadata.name", metadata.get("name").unwrap_or(&Value::Null), &was["name"])?;
    let namespace = metadata.entry("namespace").or_insert_with(|| was["namespace"].clone());
    same("metadata.namespace", namespace, &was["namespace"])?;
    if namespace.is_null() {
        metadata.remove("namespace");
    }
    metadata.retain(|key, _| !SERVERS.contains(&&**key));
    for field in ["uid", "resourceVersion"] {
        let said = was[field].as_str().filter(|it| !it.is_empty());
        let said = said.ok_or("The server doesn't say which object it is.")?;
        metadata.insert(field.into(), said.into());
    }
    if let Some(whole) = object.as_object_mut() {
        whole.remove("status");
    }
    let mut hidden = HashMap::new();
    values(live, "", &mut |path, name, value| {
        // One name twice in one environment: which of them is meant can't be told.
        let is_again = hidden.contains_key(path);
        hidden.insert(path.to_owned(), (!is_again).then(|| (masked(name, value), value.clone())));
    });
    restore(&mut object, "", &hidden)?;
    Ok(object)
}

fn same(field: &str, typed: &Value, was: &Value) -> Result<(), String> {
    if typed == was {
        return Ok(());
    }
    let was = was.as_str().unwrap_or("nothing");
    Err(format!("Its {field} is {was}: it says which object this is, and isn't changed here."))
}

/// Why it isn't read, and at which line.
pub(super) fn trouble(text: &str) -> Option<String> {
    let mut parser = Parser::new_from_str(text);
    while let Some(event) = parser.next_event() {
        if let Err(why) = event {
            return Some(format!("Line {} is no YAML: {}.", why.marker().line(), why.info()));
        }
    }
    None
}

/// Where in an object one is: a list's items by their names, else by their place.
fn beside(path: &str, at: usize, item: &Value) -> String {
    match item["name"].as_str() {
        Some(name) => format!("{path}[{name}]"),
        None => format!("{path}[{at}]"),
    }
}

/// Every value of an environment, as [`masking`] finds them.
fn values<'a>(value: &'a Value, path: &str, found: &mut impl FnMut(&str, &str, &'a String)) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let path = format!("{path}.{key}");
                if key == "env" {
                    for it in value.as_array().into_iter().flatten() {
                        if let (Some(name), Value::String(value)) =
                            (it["name"].as_str(), &it["value"])
                        {
                            found(&format!("{path}[{name}]"), name, value);
                        }
                    }
                }
                values(value, &path, found);
            }
        }
        Value::Array(list) => {
            let items = list.iter().enumerate();
            items.for_each(|(at, it)| values(it, &beside(path, at, it), found));
        }
        _ => {}
    }
}

pub(super) type Hidden = HashMap<String, Option<(String, String)>>;

/// Gives back what was masked and is still so.
pub(super) fn restore(value: &mut Value, path: &str, hidden: &Hidden) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let path = format!("{path}.{key}");
                if key == "env" {
                    variables(value, &path, hidden)?;
                }
                restore(value, &path, hidden)?;
            }
        }
        Value::Array(list) => {
            for (at, it) in list.iter_mut().enumerate() {
                let path = beside(path, at, it);
                restore(it, &path, hidden)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn variables(env: &mut Value, path: &str, hidden: &Hidden) -> Result<(), String> {
    for it in env.as_array_mut().into_iter().flatten() {
        let Some(name) = it["name"].as_str().map(ToOwned::to_owned) else { continue };
        let Some(typed) = it["value"].as_str().filter(|it| it.contains(MASK)) else { continue };
        let was = hidden.get(&format!("{path}[{name}]")).and_then(Option::as_ref);
        match was.filter(|was| was.0 == typed) {
            Some((_, was)) => it["value"] = was.as_str().into(),
            None => {
                return Err(format!(
                    "{name} has {MASK} in it, which stands for a value that isn't shown, and \
                     isn't where that was: type the value itself, or put it back as it was."
                ));
            }
        }
    }
    Ok(())
}

/// What becomes of `live`, line by line, by what the server says it would be.
pub fn difference(live: &Value, then: &Value) -> Vec<Line> {
    compare::values(&editable(live), &editable(then))
}

/// The fields that were taken out of the text and would be there all the same: another has
/// them too.
pub fn stays(live: &Value, typed: &Value, then: &Value) -> Vec<String> {
    let mut found = Vec::new();
    staying(&editable(live), typed, then, "", &mut found);
    let more = found.len().saturating_sub(FEW);
    found.truncate(FEW);
    if more > 0 {
        found.push(format!("{more} more"));
    }
    found
}

fn staying(live: &Value, typed: &Value, then: &Value, path: &str, found: &mut Vec<String>) {
    match (live, typed, then) {
        (Value::Object(live), Value::Object(typed), Value::Object(then)) => {
            for (key, was) in live {
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                match (typed.get(key), then.get(key)) {
                    (None, Some(_)) => found.push(path),
                    (Some(typed), Some(then)) => staying(was, typed, then, &path, found),
                    _ => {}
                }
            }
        }
        (Value::Array(live), Value::Array(typed), Value::Array(then)) => {
            let of = |list: &[Value], name: &str| {
                list.iter().find(|it| it["name"].as_str() == Some(name)).cloned()
            };
            for was in live {
                // One without a name is another list, and the difference shows it.
                let Some(name) = was["name"].as_str() else { continue };
                let path = format!("{path}[{name}]");
                match (of(typed, name), of(then, name)) {
                    (None, Some(_)) => found.push(path),
                    (Some(typed), Some(then)) => staying(was, &typed, &then, &path, found),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
