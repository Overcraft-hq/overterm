//! A state: `terraform show -json` with no file, and `terraform state list`.
//!
//! There is no `state show -json`, so one resource is read from this too.
//! `terraform output`, which prints what is sensitive, is never needed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::address;
use crate::hidden::Hidden;
use crate::json::{Json, Mark, Unreadable};
pub use crate::read::Error;
use crate::read::{Gathered, Reader, is_known_format};
use crate::said;
use crate::value::Value;

/// What a state says of itself, and nothing of what it holds. The same lineage has to stand
/// where one is pushed: `terraform state push` asks for that, but an empty workspace takes
/// any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub lineage: String,
    pub serial: u64,
    pub resources: usize,
}

impl Head {
    /// `None` unless `json` is a whole state as terraform saves one: it has its lineage and
    /// its serial, and an end.
    pub fn read(json: impl std::io::Read) -> Option<Self> {
        serde_json::from_reader::<_, Saved>(std::io::BufReader::new(json)).ok()?.head()
    }
}

/// `lineage 0b1c…, serial 7, 12 resources`.
impl fmt::Display for Head {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let Self { lineage, serial, resources } = self;
        let many = if *resources == 1 { "" } else { "s" };
        let lineage = said::cut(lineage, 60);
        write!(
            out,
            "lineage {}, serial {serial}, {resources} resource{many}",
            said::escaped(&lineage)
        )
    }
}

#[derive(Deserialize)]
struct Saved {
    version: u64,
    serial: u64,
    lineage: String,
    #[serde(default)]
    resources: Vec<IgnoredAny>,
}

impl Saved {
    fn head(self) -> Option<Head> {
        let Self { version, serial, lineage, resources } = self;
        let is_one = version > 0 && !lineage.is_empty();
        is_one.then_some(Head { lineage, serial, resources: resources.len() })
    }
}

/// Whether a line of `apply -json` is the state itself, all of it: terraform prints it where
/// it can save it nowhere. `None` for any other line.
pub fn is_printed(line: &[u8]) -> Option<bool> {
    /// Of internal/command/views/json_view.go.
    const DUMP: &str = "Emergency state dump";
    #[derive(Deserialize)]
    struct Line {
        #[serde(rename = "@message")]
        message: String,
        state: Saved,
    }
    let is_one = line.windows(DUMP.len()).any(|part| part == DUMP.as_bytes());
    let whole = || {
        let line = serde_json::from_slice::<Line>(line.trim_ascii());
        line.is_ok_and(|line| line.message == DUMP && line.state.head().is_some())
    };
    is_one.then(whole)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub terraform_version: Option<String>,
    /// The root module's first, then those of the modules in it.
    pub resources: Vec<Resource>,
    pub outputs: Vec<Output>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub address: String,
    /// `None` in the root module.
    pub module: Option<String>,
    pub is_data: bool,
    pub kind: String,
    pub name: String,
    /// Its instance's key, a text in quotes.
    pub index: Option<String>,
    pub provider: String,
    pub values: Option<Value>,
    /// The next apply replaces it.
    pub is_tainted: bool,
    /// The key of an object that a replacement left behind.
    pub deposed: Option<String>,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    /// As the configuration writes it: `list(string)`.
    pub kind: String,
    /// One that doesn't say is taken for one.
    pub is_sensitive: bool,
    /// `None` where it is sensitive.
    pub value: Option<Value>,
}

impl State {
    /// Reads `terraform show -json`. How many bytes it may have is up to who has
    /// them: what is kept grows with them.
    pub fn read(json: &[u8]) -> Result<Self, Error> {
        let whole: Wire = serde_json::from_slice(json)?;
        is_known_format(whole.format_version)?;
        let mut found = Gathered::default();
        let values = whole.values.map(WireValues::deserialize).transpose();
        let values = values.map_err(|_| UNREADABLE)?.unwrap_or_default();
        values.gather(&mut found).map_err(|_| UNREADABLE)?;
        let hidden = Hidden::new(found.0);
        let reader = Reader::new(&hidden);
        let mut state = Self {
            terraform_version: whole.terraform_version.map(|version| reader.text(&version)),
            resources: Vec::new(),
            outputs: Vec::new(),
        };
        for (name, output) in &values.outputs {
            state.outputs.push(output.read(name, &reader).map_err(|_| UNREADABLE)?);
        }
        let mut resources = |module: &WireModule| {
            for resource in &module.resources {
                state.resources.push(resource.read(module.address.as_deref(), &reader)?);
            }
            Ok(())
        };
        if let Some(root) = &values.root_module {
            root.each(MOST_MODULES, &mut resources).map_err(|_| UNREADABLE)?;
        }
        Ok(state)
    }

    /// The object at `address`, the one in use where a deposed one is left too.
    pub fn resource(&self, address: &str) -> Option<&Resource> {
        let mut there = self.resources.iter().filter(|resource| resource.address == address);
        there.clone().find(|resource| resource.deposed.is_none()).or_else(|| there.next())
    }

    /// The addresses, each once.
    pub fn addresses(&self) -> Vec<&str> {
        let mut seen = BTreeSet::new();
        let addresses = self.resources.iter().map(|resource| &*resource.address);
        addresses.filter(|address| seen.insert(*address)).collect()
    }

    /// The state without what `is_secret` says of a name is secret.
    pub(crate) fn without(&self, is_secret: fn(&str) -> bool) -> Self {
        let mut state = self.clone();
        for value in state.resources.iter_mut().filter_map(|resource| resource.values.as_mut()) {
            *value = value.without(is_secret);
        }
        for output in &mut state.outputs {
            output.is_sensitive |= is_secret(&output.name);
            let shown = output.value.take().filter(|_| !output.is_sensitive);
            output.value = shown.map(|value| value.without(is_secret));
        }
        state
    }
}

const UNREADABLE: Error = Error::Part("values");

/// How many modules are read one inside another.
const MOST_MODULES: usize = 32;

/// Every value that is marked sensitive in the `values` of a state.
pub(crate) fn gather(values: &RawValue, found: &mut Gathered) -> Result<(), Unreadable> {
    WireValues::deserialize(values)?.gather(found)
}

// What is read, and nothing else is.

#[derive(Deserialize)]
struct Wire<'a> {
    #[serde(borrow)]
    format_version: Option<&'a RawValue>,
    terraform_version: Option<String>,
    #[serde(borrow)]
    values: Option<&'a RawValue>,
}

#[derive(Deserialize, Default)]
struct WireValues<'a> {
    #[serde(borrow, default)]
    outputs: BTreeMap<String, WireOutput<'a>>,
    #[serde(borrow)]
    root_module: Option<WireModule<'a>>,
}

#[derive(Deserialize)]
struct WireOutput<'a> {
    sensitive: Option<bool>,
    #[serde(borrow)]
    value: Option<&'a RawValue>,
    #[serde(borrow, rename = "type")]
    kind: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireModule<'a> {
    address: Option<String>,
    #[serde(borrow, default)]
    resources: Vec<WireResource<'a>>,
    #[serde(borrow, default)]
    child_modules: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireResource<'a> {
    address: String,
    mode: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    #[serde(borrow)]
    index: Option<&'a RawValue>,
    provider_name: Option<String>,
    #[serde(borrow)]
    values: Option<&'a RawValue>,
    #[serde(borrow)]
    sensitive_values: Option<&'a RawValue>,
    #[serde(default)]
    tainted: bool,
    deposed_key: Option<String>,
    #[serde(default)]
    depends_on: Vec<String>,
}

impl WireValues<'_> {
    fn gather(&self, found: &mut Gathered) -> Result<(), Unreadable> {
        for output in self.outputs.values().filter(|output| output.is_sensitive()) {
            found.whole(output.value)?;
        }
        let Some(root) = &self.root_module else { return Ok(()) };
        root.each(MOST_MODULES, &mut |module| {
            module.resources.iter().try_for_each(|resource| {
                found.by_mirror(resource.values, resource.sensitive_values)
            })
        })
    }
}

impl WireModule<'_> {
    /// Hands on this module, then those in it.
    fn each(
        &self,
        left: usize,
        with: &mut impl FnMut(&WireModule) -> Result<(), Unreadable>,
    ) -> Result<(), Unreadable> {
        with(self)?;
        let left = left.checked_sub(1).ok_or(Unreadable)?;
        for child in &self.child_modules {
            WireModule::deserialize(*child)?.each(left, with)?;
        }
        Ok(())
    }
}

impl WireOutput<'_> {
    fn is_sensitive(&self) -> bool {
        self.sensitive.unwrap_or(true)
    }

    fn read(&self, name: &str, reader: &Reader) -> Result<Output, Unreadable> {
        let is_sensitive = self.is_sensitive();
        let value = match is_sensitive {
            true => None,
            false => Some(reader.value(&Json::of(self.value)?, Mark::None, Mark::None, name)),
        };
        // No credential is looked for in a type: `{password=string}` has none.
        let kind = reader.hidden.redact(&type_name(&Json::of(self.kind)?, 6)).into_owned();
        Ok(Output { name: reader.text(name), kind, is_sensitive, value })
    }
}

impl WireResource<'_> {
    fn read(&self, module: Option<&str>, reader: &Reader) -> Result<Resource, Unreadable> {
        let (values, mirror) = (Json::of(self.values)?, Json::of(self.sensitive_values)?);
        let sensitive = Mark::of(&mirror, &values);
        let has_values = !values.is_null() || sensitive.is_whole();
        Ok(Resource {
            address: reader.text(&self.address),
            module: module.map(|module| reader.text(module)),
            is_data: self.mode.as_deref() == Some("data"),
            kind: reader.text(&self.kind),
            name: reader.text(&self.name),
            index: reader.index(self.index),
            provider: self.provider_name.as_ref().map(|name| reader.text(name)).unwrap_or_default(),
            values: has_values.then(|| reader.value(&values, sensitive, Mark::None, "")),
            is_tainted: self.tainted,
            deposed: self.deposed_key.as_ref().map(|key| reader.text(key)),
            depends_on: reader.texts(&self.depends_on),
        })
    }
}

/// A type as the configuration writes it: `["list","string"]` is
/// `list(string)`.
fn type_name(kind: &Json, left: usize) -> String {
    /// Of an object or a tuple.
    const FIRST: usize = 6;
    let Some(left) = left.checked_sub(1) else { return "…".into() };
    let (word, of) = match kind {
        Json::Text(word) => return word.clone().into_owned(),
        Json::List(parts) => match &parts[..] {
            [Json::Text(word), of, ..] => (&**word, of),
            [Json::Text(word)] => return word.clone().into_owned(),
            _ => return "?".into(),
        },
        _ => return "?".into(),
    };
    let first = |len: usize, mut names: Vec<String>| {
        if len > FIRST {
            names.push("…".into());
        }
        names.join(", ")
    };
    match (word, of) {
        ("tuple", Json::List(items)) => {
            let names = items.iter().take(FIRST).map(|item| type_name(item, left)).collect();
            format!("tuple([{}])", first(items.len(), names))
        }
        ("object", Json::Object(fields)) => {
            let name = |(name, kind): (&crate::json::Key, &Json)| {
                format!("{}={}", name.0, type_name(kind, left))
            };
            let names = fields.iter().take(FIRST).map(name).collect();
            format!("object({{{}}})", first(fields.len(), names))
        }
        _ => format!("{word}({})", type_name(of, left)),
    }
}

/// What `terraform state list` prints.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub addresses: Vec<String>,
    /// How many lines were no address.
    pub others: usize,
}

impl Listed {
    /// Reads an address a line. One is of a type and a name, or a module: it
    /// begins with a letter, so none is ever taken for an option.
    pub fn read(printed: &str) -> Self {
        let hidden = Hidden::default();
        let reader = Reader::new(&hidden);
        let mut listed = Self::default();
        for line in printed.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let begins = line.starts_with(|first: char| first.is_alphabetic() || first == '_');
            match begins && line.contains('.') {
                true => listed.addresses.push(reader.text(line)),
                false => listed.others += 1,
            }
        }
        listed
    }
}

/// The addresses of one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<'a> {
    /// `None` for the root module.
    pub module: Option<&'a str>,
    pub addresses: Vec<&'a str>,
}

/// `addresses` by their modules, the root's first, those that have `filter` in
/// them whatever its case.
pub fn grouped<'a>(addresses: impl IntoIterator<Item = &'a str>, filter: &str) -> Vec<Group<'a>> {
    let filter = filter.trim().to_lowercase();
    let mut groups: BTreeMap<Option<&str>, Vec<&str>> = BTreeMap::new();
    for address in addresses {
        if filter.is_empty() || address.to_lowercase().contains(&filter) {
            groups.entry(address::module(address)).or_default().push(address);
        }
    }
    let group = |(module, addresses)| Group { module, addresses };
    groups.into_iter().map(group).collect()
}

impl Resource {
    /// Its attributes, each with its value on one line.
    pub fn attributes(&self) -> Vec<(String, String)> {
        match &self.values {
            Some(Value::Object(fields)) => fields
                .iter()
                .map(|(name, value)| (said::escaped(name).into_owned(), value.said(said::SHORT)))
                .collect(),
            Some(value) => vec![("value".into(), value.said(said::SHORT))],
            None => Vec::new(),
        }
    }
}
