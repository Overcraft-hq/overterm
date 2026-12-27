//! From the JSON to what may be shown: the one place where a value is let
//! through.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fmt;

use overterm_masking::{scrub, url};
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::hidden::Hidden;
use crate::json::{Json, Mark, Unreadable, marked};
use crate::names;
use crate::said;
use crate::value::{Path, Step, Value};

/// Why a plan or a state isn't shown. Nothing of it is quoted, for what is
/// wrong with it may stand beside a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotJson {
        line: usize,
        column: usize,
    },
    /// A format this doesn't read, by its number where it has one.
    Format(Option<String>),
    /// A part that must be understood isn't: what it would change can't be said.
    Part(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotJson { line, column } => {
                write!(out, "not Terraform's JSON (line {line}, column {column})")
            }
            Self::Format(Some(number)) => {
                write!(out, "a format Overterm doesn't read (format_version {number})")
            }
            Self::Format(None) => out.write_str("not Terraform's JSON: it has no format_version"),
            Self::Part(part) => write!(out, "Overterm can't read its {part}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::NotJson { line: error.line(), column: error.column() }
    }
}

/// Whether this is a format 1.x: a later one of these only adds to it.
pub(crate) fn is_known_format(format: Option<&RawValue>) -> Result<(), Error> {
    let format = format.and_then(|raw| String::deserialize(raw).ok()).unwrap_or_default();
    let is_number = format.len() <= 16
        && format
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit()));
    match (is_number, format.split('.').next()) {
        (true, Some("1")) => Ok(()),
        (true, _) => Err(Error::Format(Some(format))),
        (false, _) => Err(Error::Format(None)),
    }
}

/// The marked values of a plan or a state as they are gathered.
#[derive(Default)]
pub(crate) struct Gathered(pub(crate) BTreeSet<String>);

impl Gathered {
    /// What `mirror` marks of `value`.
    pub(crate) fn by_mirror(
        &mut self,
        value: Option<&RawValue>,
        mirror: Option<&RawValue>,
    ) -> Result<(), Unreadable> {
        // Most mirrors mark nothing: `{}`, `false`.
        if value.is_none() || !mirror.is_some_and(|mirror| mirror.get().contains("true")) {
            return Ok(());
        }
        let (value, mirror) = (Json::of(value)?, Json::of(mirror)?);
        marked(&value, Mark::of(&mirror, &value), &mut |text| self.add(text));
        Ok(())
    }

    /// All of `value`.
    pub(crate) fn whole(&mut self, value: Option<&RawValue>) -> Result<(), Unreadable> {
        marked(&Json::of(value)?, Mark::Whole, &mut |text| self.add(text));
        Ok(())
    }

    fn add(&mut self, text: &str) {
        if !text.is_empty() && !self.0.contains(text) {
            self.0.insert(text.to_owned());
        }
    }
}

/// What is let through, knowing what must not be.
pub(crate) struct Reader<'h> {
    pub(crate) hidden: &'h Hidden,
    /// What became of a text: names, tags and most values stand in a plan as
    /// often as there are resources.
    known: RefCell<HashMap<Box<str>, Box<str>>>,
}

impl<'h> Reader<'h> {
    pub(crate) fn new(hidden: &'h Hidden) -> Self {
        Self { hidden, known: RefCell::default() }
    }
    /// A name, an address, a word of Terraform's: without a marked value in it,
    /// an address's password and what looks like a credential. In this order, for
    /// a value that was changed would no longer be found.
    pub(crate) fn text(&self, text: &str) -> String {
        self.shown(&self.hidden.redact(text))
    }

    pub(crate) fn texts<'t>(&self, texts: impl IntoIterator<Item = &'t String>) -> Vec<String> {
        texts.into_iter().map(|text| self.text(text)).collect()
    }

    /// The same, no longer than `most`. It is cut last: of a marked value in two
    /// parts neither would be found.
    pub(crate) fn cut(&self, text: &str, most: usize) -> String {
        said::cut(&self.text(text), most).into_owned()
    }

    fn shown(&self, text: &str) -> String {
        /// So many are remembered, none of them long.
        const MOST: usize = 50_000;
        const LONGEST: usize = 2 * 1024;
        if let Some(shown) = self.known.borrow().get(text) {
            return shown.to_string();
        }
        let shown = scrub(&url::without_credentials(text)).into_owned();
        let mut known = self.known.borrow_mut();
        if known.len() < MOST && text.len() <= LONGEST {
            known.insert(text.into(), (&*shown).into());
        }
        shown
    }

    /// `value` as far as it may be shown; `name` is the attribute it is under.
    pub(crate) fn value(&self, value: &Json, sensitive: Mark, unknown: Mark, name: &str) -> Value {
        if sensitive.is_whole() {
            return Value::Sensitive;
        }
        if unknown.is_whole() {
            return Value::Unknown;
        }
        match value {
            Json::Null => Value::Null,
            Json::Bool(is_so) => Value::Bool(*is_so),
            Json::Number(number) => match self.is_kept_back(number, name) {
                true => Value::Sensitive,
                false => Value::Number((*number).to_owned()),
            },
            Json::Text(text) => match self.is_kept_back(text, name) {
                true => Value::Sensitive,
                false => Value::Text(self.shown(text)),
            },
            Json::List(items) => Value::List(
                items
                    .iter()
                    .enumerate()
                    .map(|(at, item)| {
                        let (sensitive, unknown) =
                            (sensitive.item(at, item), unknown.item(at, item));
                        self.value(item, sensitive, unknown, name)
                    })
                    .collect(),
            ),
            Json::Object(fields) => {
                // A Kubernetes Secret in a manifest: nobody marks what it holds.
                let is_secret =
                    matches!(fields.get("kind"), Some(Json::Text(kind)) if kind == "Secret");
                let holds = |name: &str| is_secret && matches!(name, "data" | "stringData");
                let mut shown: Vec<(String, Value)> = fields
                    .iter()
                    .map(|(name, field)| {
                        let name = &*name.0;
                        let (sensitive, unknown) =
                            (sensitive.field(name, field), unknown.field(name, field));
                        let value = match holds(name) && !field.is_null() {
                            true => Value::Sensitive,
                            false => self.value(field, sensitive, unknown, name),
                        };
                        (self.text(name), value)
                    })
                    .collect();
                // What is known once it is applied isn't among the values.
                let later = unknown.names().filter(|name| !fields.contains_key(*name));
                shown.extend(later.map(|name| (self.text(name), Value::Unknown)));
                shown.sort_by(|(a, _), (b, _)| a.cmp(b));
                Value::Object(shown)
            }
        }
    }

    /// A value that has no mirror.
    pub(crate) fn plain(&self, value: &Json) -> Value {
        self.value(value, Mark::None, Mark::None, "")
    }

    fn is_kept_back(&self, text: &str, name: &str) -> bool {
        names::is_secret(name) || self.hidden.is_in(text)
    }

    pub(crate) fn path<'t>(&self, steps: impl IntoIterator<Item = &'t Step>) -> Path {
        let shown = |step: &Step| match step {
            Step::Name(name) => Step::Name(self.text(name)),
            Step::Place(place) => Step::Place(*place),
        };
        Path(steps.into_iter().map(shown).collect())
    }

    /// The key of a resource's instance, as an address has it.
    pub(crate) fn index(&self, index: Option<&RawValue>) -> Option<String> {
        match Json::read(index?).ok()? {
            Json::Number(number) => Some(number.to_owned()),
            Json::Text(text) => Some(format!("\"{}\"", said::escaped(&self.text(&text)))),
            _ => None,
        }
    }
}

/// How many of a resource's changed paths are kept.
const MOST_PATHS: usize = 200;

/// Where two values differ, by their paths alone.
#[derive(Default)]
pub(crate) struct Differences {
    pub(crate) paths: Vec<Vec<Step>>,
    /// There are more than are kept.
    pub(crate) are_more: bool,
    at: Vec<Step>,
}

impl Differences {
    /// Looks at the values as they are, before they are masked. A value that is
    /// known only later is a changed one. Of what is sensitive as a whole it is
    /// said that it changes, and not where in it.
    pub(crate) fn between(
        &mut self,
        (before, before_mark): (&Json, Mark),
        (after, after_mark): (&Json, Mark),
        unknown: Mark,
    ) {
        if unknown.is_whole() {
            return self.here();
        }
        let is_hidden = before_mark.is_whole() || after_mark.is_whole();
        match (before, after) {
            (Json::Object(a), Json::Object(b)) if !is_hidden => {
                let mut names: BTreeSet<&str> =
                    a.keys().chain(b.keys()).map(|key| &*key.0).collect();
                names.extend(unknown.names());
                for name in names {
                    let (a, b) =
                        (a.get(name).unwrap_or(&Json::Null), b.get(name).unwrap_or(&Json::Null));
                    self.at.push(Step::Name(name.to_owned()));
                    self.between(
                        (a, before_mark.field(name, a)),
                        (b, after_mark.field(name, b)),
                        unknown.field(name, b),
                    );
                    self.at.pop();
                }
            }
            (Json::List(a), Json::List(b)) if !is_hidden && a.len() == b.len() => {
                for (at, (a, b)) in a.iter().zip(b).enumerate() {
                    self.at.push(Step::Place(at));
                    self.between(
                        (a, before_mark.item(at, a)),
                        (b, after_mark.item(at, b)),
                        unknown.item(at, b),
                    );
                    self.at.pop();
                }
            }
            _ if before != after => self.here(),
            _ => {}
        }
    }

    fn here(&mut self) {
        match self.at.is_empty() {
            true => {}
            false if self.paths.len() < MOST_PATHS => self.paths.push(self.at.clone()),
            false => self.are_more = true,
        }
    }
}
