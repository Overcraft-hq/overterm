//! What the person marked: what is production, and what may be done there.
//!
//! Nothing is production but by this, so whoever lets an agent change something, or
//! spares a person a question, has to know that it was read. A file that can't be read
//! may hold a mark, and so may one whose mark nobody understands: a pattern that is none,
//! a class with a letter too few, an account of eleven digits. Such a one counts for
//! nothing in what the settings hold, so it is looked for here ([`odd`]), and the person is
//! told of it.

use std::collections::BTreeMap;

use overterm_settings::read;
use overterm_settings::schema::{self, Kind};
use overterm_settings::store::{Files as _, Store};
use overterm_settings::value::Value;
use overterm_terraform::marked::{Marked as Roots, Set};

use super::disk::Disk;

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

/// What is wrong with the first of the marks that nobody understands, in words.
///
/// Of a file that doesn't parse it is what the person confirmed last that is looked at:
/// that holds. So does what stood there before a change that he hasn't seen yet.
pub(super) fn odd(store: &Store<Disk>) -> Option<String> {
    let file = store.files().last();
    let object = read::object(file.as_deref().unwrap_or("")).ok();
    let object = object.or_else(|| read::object(&store.files().confirmed()?).ok())?;
    let odd = KEYS.iter().find_map(|key| {
        let written = match store.held().get(*key) {
            Some(held) => held.before.clone()?,
            None => match Value::from_json(object.get(*key)?) {
                Some(value) => value,
                None => return Some(format!("“{key}” has a value that nobody can use")),
            },
        };
        wrong(key, written)
    });
    // What only its own crate understands.
    odd.or_else(|| Some(Marked::of(|key| store.value(key)).of_roots().misread()?.to_string()))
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
