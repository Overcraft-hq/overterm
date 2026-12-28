//! What the person marked: what is production, and what may be done there.
//!
//! Nothing is production but by this, so whoever lets an agent change something, or
//! spares a person a question, has to know that it was read. A file that can't be read
//! may hold a mark, and so may one whose mark nobody understands: a pattern that is none,
//! a class with a letter too few, an account of eleven digits. Such a one counts for
//! nothing in what the settings hold, so it is looked for here ([`odd`]), and the person is
//! told of it.

use std::collections::BTreeMap;

use overterm_settings::held::Held;
use overterm_settings::schema::{self, Kind};
use overterm_settings::store::{Files as _, Store};
use overterm_settings::value::Value;
use overterm_settings::{edit, read};
use overterm_terraform::marked::{Marked as Roots, Set, Unknown};

use super::disk::{Disk, stands};

/// Their names.
pub(super) const KEYS: [&str; 4] = [
    "kubernetes.contexts",
    "terraform.roots",
    "terraform.productionPattern",
    "terraform.productionAccounts",
];

/// Of an entry's fields, those that say something of production.
const FIELDS: [&str; 2] = ["class", "writable"];

#[derive(Clone, Debug, PartialEq)]
pub enum Marks {
    /// The file couldn't be read as the app began, no earlier word of the
    /// person's is kept, and none was said since; or one of the marks can't be
    /// understood. No tool of an agent's goes by that.
    NotRead,
    Read(Marked),
}

/// Each as the crate that it is for takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Marked {
    /// `kubernetes.contexts`: an entry for each.
    pub contexts: Value,
    /// `terraform.roots`: an entry for each.
    pub roots: Value,
    pub production_pattern: String,
    pub production_accounts: Vec<String>,
}

impl Marked {
    pub(super) fn of(value: impl Fn(&str) -> Option<Value>) -> Self {
        let entries = |key| value(key).unwrap_or(Value::Entries(BTreeMap::new()));
        let pattern = value("terraform.productionPattern");
        let accounts = value("terraform.productionAccounts");
        Self {
            contexts: entries("kubernetes.contexts"),
            roots: entries("terraform.roots"),
            production_pattern: pattern
                .as_ref()
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned(),
            production_accounts: accounts
                .and_then(|it| it.as_list().map(<[_]>::to_vec))
                .unwrap_or_default(),
        }
    }

    /// The contexts that are production.
    pub fn production_contexts(&self) -> Vec<String> {
        let contexts = self.contexts.as_entries().into_iter().flatten();
        contexts.filter(|(_, it)| is_production(it)).map(|(name, _)| name.clone()).collect()
    }

    /// The roots that are production by their paths in a checkout.
    pub fn production_roots(&self) -> Vec<String> {
        let roots = self.roots.as_entries().into_iter().flatten();
        roots.filter(|(_, it)| is_production(it)).map(|(path, _)| path.clone()).collect()
    }

    /// As it is asked of a root.
    pub fn of_roots(&self) -> Roots {
        let roots = self.roots.as_entries().into_iter().flatten().map(|(path, it)| {
            let is_writable = it.get("writable").and_then(Value::as_bool);
            (path.clone(), Set { is_production: is_production(it), is_writable })
        });
        let accounts = self.production_accounts.iter().cloned();
        Roots::new(roots, &self.production_pattern, accounts, self.production_contexts())
    }
}

fn is_production(entry: &BTreeMap<String, Value>) -> bool {
    entry.get("class").and_then(Value::as_str) == Some("production")
}

/// What was taken away or mended by somebody else, of the marks that nobody understood, and
/// that the store has nothing to ask about.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Gone(BTreeMap<&'static str, (String, Option<String>)>);

impl Gone {
    /// For the person to read, whole.
    pub fn lines(&self) -> impl Iterator<Item = String> {
        self.0.iter().map(|(key, (before, now))| {
            let now = now.as_deref().map_or("is gone".to_owned(), |now| format!("is now {now}"));
            format!("{key}: {before}, which marked something nobody could tell, {now}")
        })
    }
}

/// What the person is asked about.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct About {
    pub held: BTreeMap<String, Held>,
    pub gone: Gone,
}

impl About {
    pub fn of(store: &Store<Disk>) -> Self {
        let mut gone = BTreeMap::new();
        if store.files().is_whole() {
            let (file, unclear) =
                (store.files().last().unwrap_or_default(), store.files().unclear());
            let odd = odd(store);
            for key in KEYS {
                let is_asked = store.held().contains_key(key) || odd.contains_key(key);
                if let Some(before) = unclear.get(key).filter(|_| !is_asked) {
                    gone.insert(key, (before.clone(), stands(&file, key).ok().flatten()));
                }
            }
        }
        Self { held: store.held().clone(), gone: Gone(gone) }
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty() && self.gone.0.is_empty()
    }

    fn keys(&self) -> impl Iterator<Item = &str> {
        self.held.keys().map(String::as_str).chain(self.gone.0.keys().copied())
    }

    /// Whether it is still what there is to ask about.
    fn stands(&self, store: &mut Store<Disk>) -> bool {
        store.reload();
        !self.is_empty() && Self::of(store) == *self
    }

    /// The person's Keep, of what they were shown and nothing else.
    pub fn keep(&self, store: &mut Store<Disk>) {
        if !self.stands(store) {
            return;
        }
        let file = store.files().last();
        store.keep(&self.held);
        // It has read the file once more.
        if store.files().last() == file && store.held().is_empty() {
            let mut unclear = store.files().unclear();
            unclear.retain(|key, _| !self.keys().any(|it| it == key));
            store.files().set_unclear(unclear);
        }
    }

    /// All of it as it was, also what nobody understands. Not by the store's own way
    /// (`Store::revert`): in a file of one line it leaves a setting that is to go, and takes
    /// it for the person's. This is read as somebody else's, so what isn't as before is held.
    pub fn take_back(&self, store: &mut Store<Disk>) {
        if !self.stands(store) || !store.files().is_whole() {
            return;
        }
        let unclear = store.files().unclear();
        let before = store.files().last().unwrap_or_default();
        let mut text = before.clone();
        for key in self.keys() {
            let held = self.held.get(key).and_then(|it| it.before.as_ref());
            let (wanted, members) = match unclear.get(key) {
                Some(wanted) => (Some(wanted.clone()), None),
                None => (held.map(Value::json), held.and_then(Value::members)),
            };
            text = with(&text, key, wanted.as_deref(), members.as_deref());
        }
        if text != before && store.files_mut().write_settings(&text) {
            store.reload();
        }
    }
}

/// The file with `value` for `key`, or without it: in place where that can be done.
fn with(
    text: &str,
    key: &str,
    value: Option<&str>,
    members: Option<&[(String, String)]>,
) -> String {
    let value = value.and_then(|it| serde_json::from_str::<serde_json::Value>(it).ok());
    let is_so = |text: &String| read::object(text).is_ok_and(|it| it.get(key) == value.as_ref());
    if is_so(&text.to_owned()) {
        return text.to_owned();
    }
    let json = value.as_ref().map(ToString::to_string);
    if let Some(text) = edit::setting(text, key, json.as_deref(), members).filter(is_so) {
        return text;
    }
    let mut object = read::object(text).unwrap_or_default();
    match value {
        Some(value) => _ = object.insert(key.to_owned(), value),
        None => _ = object.remove(key),
    }
    serde_json::to_string_pretty(&object).map_or_else(|_| text.to_owned(), |it| it + "\n")
}

/// The person sets a mark in the app, whatever stood there.
pub(super) fn is_said(store: &Store<Disk>, key: &str) {
    let mut unclear = store.files().unclear();
    unclear.remove(key);
    store.files().set_unclear(unclear);
}

/// Remembers each mark that nobody understands. After all that is done to the store.
pub(super) fn note(store: &Store<Disk>) {
    if !store.files().is_whole() {
        return;
    }
    let mut unclear = store.files().unclear();
    for (key, (text, _)) in odd(store) {
        unclear.entry(key.to_owned()).or_insert(text);
    }
    store.files().set_unclear(unclear);
}

/// The marks that nobody understands: how each stands there, and what is wrong with it, in
/// words. Before a change that the person hasn't seen yet it is what stood there that counts.
pub(super) fn odd(store: &Store<Disk>) -> BTreeMap<&'static str, (String, String)> {
    let object = read::object(store.files().last().as_deref().unwrap_or("")).unwrap_or_default();
    // What only its own crate understands.
    let misread = Marked::of(|key| store.value(key)).of_roots().misread();
    let odd = KEYS.into_iter().filter_map(|key| {
        let (text, value) = match store.held().get(key) {
            Some(held) => held.before.clone().map(|it| (it.json(), Some(it)))?,
            None => object.get(key).map(|it| (it.to_string(), Value::from_json(it)))?,
        };
        let why = match value {
            Some(value) => wrong(key, value),
            None => Some(format!("“{key}” has a value that nobody can use")),
        };
        let is_its = |it: &&Unknown| match it {
            Unknown::Pattern => key == "terraform.productionPattern",
            Unknown::Account(_) => key == "terraform.productionAccounts",
            _ => key == "terraform.roots",
        };
        let why = why.or_else(|| Some(misread.as_ref().filter(is_its)?.to_string()))?;
        Some((key, (text, why)))
    });
    odd.collect()
}

fn wrong(key: &str, written: Value) -> Option<String> {
    let spec = schema::spec(key)?;
    if let Some(problem) = spec.problem(&written) {
        // It goes on to say that nothing is marked by it.
        let problem = problem.split(", so ").next().unwrap_or_default();
        return Some(format!("“{key}” {problem}"));
    }
    let (Kind::Entries { fields, .. }, Some(entries)) = (&spec.kind, written.as_entries()) else {
        return None;
    };
    // A name that nobody knows may be one of the two with a slip in it.
    let is_other = |name: &str| !FIELDS.contains(&name) && fields.iter().any(|it| it.name == name);
    let marks = entries.iter().map(|(name, entry)| {
        let marks = entry.iter().filter(|(field, _)| !is_other(field));
        (name.clone(), marks.map(|(field, value)| (field.clone(), value.clone())).collect())
    });
    let problem = spec.fitted(Value::Entries(marks.collect())).1.into_iter().next()?;
    // It goes on to say what becomes of it.
    Some(problem.split("; it is ").next().unwrap_or_default().to_owned())
}
