//! One document of the server's, and what it says of a field.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value};

use super::{Named, fields};

const SCHEMAS: usize = 20_000;
/// All of them, with those that stand within others: a resource definition's all do.
const NODES: usize = 500_000;
const DEPTH: usize = 64;
/// So many schemas one leads to.
const REFERS: usize = 32;
const PATH: usize = 32;
const CHOICES: usize = 100;
const FIELDS: usize = 500;
const REFERENCE: &str = "#/components/schemas/";

/// As much of a schema as is said of it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Schema {
    about: Option<String>,
    of: Option<String>,
    /// Those that it is besides.
    refers: Vec<String>,
    fields: BTreeMap<String, Schema>,
    required: Vec<String>,
    /// Of each in a list, and of each value in a map.
    item: Option<Box<Schema>>,
    value: Option<Box<Schema>>,
    choices: Vec<String>,
    /// Whatever stands in it is taken.
    is_open: bool,
    is_number_or_text: bool,
}

/// The kinds of one group's version.
#[derive(Clone, Debug, Default)]
pub struct Document {
    schemas: HashMap<String, Schema>,
    kinds: HashMap<Named, String>,
    /// How much of an answer it was.
    pub size: usize,
}

/// A field in a list of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// As `kubectl` writes it: `[]Container`, `map[string]string`.
    pub of: String,
    pub is_required: bool,
    pub about: String,
}

impl Field {
    /// The first sentence of what is said of it.
    pub fn short(&self) -> String {
        let text = self.about.split_whitespace().collect::<Vec<_>>().join(" ");
        match text.split_once(". ") {
            Some((first, _)) => format!("{first}."),
            None if text.chars().count() > 160 => text.chars().take(160).chain(['…']).collect(),
            None => text,
        }
    }
}

/// What is said of a field, or of the kind itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub kind: Named,
    /// Without the steps into lists.
    pub path: Vec<String>,
    pub field: Field,
    pub choices: Vec<String>,
    /// What it holds.
    pub fields: Vec<Field>,
}

impl Doc {
    /// `Deployment.spec.replicas`.
    pub fn title(&self) -> String {
        spoken(&self.kind.kind, &self.path)
    }

    /// In a few lines, for one who points at the field.
    pub fn hover(&self, source: &str) -> String {
        const SHOWN: usize = 24;
        let required = if self.field.is_required { " — required" } else { "" };
        let mut text = format!(
            "**{}** `<{}>`{required}\n\n{} · {} · {source}\n\n{}",
            self.field.name,
            self.field.of,
            self.title(),
            self.kind.api_version(),
            self.field.about.chars().take(4_000).collect::<String>(),
        );
        if !self.choices.is_empty() {
            let choices: Vec<_> = self.choices.iter().take(30).map(String::as_str).collect();
            text += &format!("\n\nOne of: {}", choices.join(", "));
        }
        if !self.fields.is_empty() {
            let name = |it: &Field| it.name.clone() + if it.is_required { "*" } else { "" };
            let names: Vec<_> = self.fields.iter().take(SHOWN).map(name).collect();
            let more = if self.fields.len() > SHOWN { ", …" } else { "" };
            text += &format!("\n\nFields: {}{more}", names.join(", "));
        }
        text
    }
}

/// What a path through a kind leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Looked {
    Found(Box<Doc>),
    /// The step at `at` is no field of what holds it.
    Unknown {
        at: usize,
        holder: String,
    },
    /// Under something of which nothing is said: anything is taken there.
    Open,
    NoKind,
}

fn spoken(kind: &str, path: &[String]) -> String {
    [kind].into_iter().chain(path.iter().map(String::as_str)).collect::<Vec<_>>().join(".")
}

fn text(of: &Map<String, Value>, name: &str) -> Option<String> {
    of.get(name)?.as_str().map(ToOwned::to_owned)
}

fn is(of: &Map<String, Value>, name: &str) -> bool {
    of.get(name).and_then(Value::as_bool) == Some(true)
}

impl Schema {
    fn read(of: &Map<String, Value>, depth: usize, left: &mut usize) -> Result<Self, String> {
        *left = left.checked_sub(1).ok_or("The cluster's document is larger than is read here.")?;
        let list = |name: &str| of.get(name).and_then(Value::as_array).into_iter().flatten();
        let choice = |it: &Value| match it {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        };
        let refers = text(of, "$ref").and_then(|it| {
            let name = it.strip_prefix(REFERENCE)?;
            Some(name.replace("~1", "/").replace("~0", "~"))
        });
        let mut schema = Self {
            about: text(of, "description"),
            of: text(of, "type"),
            refers: refers.into_iter().collect(),
            required: list("required").filter_map(|it| Some(it.as_str()?.to_owned())).collect(),
            choices: list("enum").take(CHOICES).filter_map(choice).collect(),
            is_open: is(of, "x-kubernetes-preserve-unknown-fields")
                || is(of, "x-kubernetes-embedded-resource")
                || is(of, "additionalProperties"),
            is_number_or_text: is(of, "x-kubernetes-int-or-string")
                || text(of, "format").as_deref() == Some("int-or-string"),
            ..Self::default()
        };
        if depth >= DEPTH {
            schema.is_open = true;
            return Ok(schema);
        }
        for part in list("allOf").filter_map(Value::as_object) {
            schema.take(Self::read(part, depth + 1, left)?);
        }
        let mut within = |name: &str| -> Result<Option<Box<Self>>, String> {
            let Some(it) = of.get(name).and_then(Value::as_object) else { return Ok(None) };
            Ok(Some(Box::new(Self::read(it, depth + 1, left)?)))
        };
        let (item, value) = (within("items")?, within("additionalProperties")?);
        schema.item = item.or(schema.item);
        schema.value = value.or(schema.value);
        for (name, it) in of.get("properties").and_then(Value::as_object).into_iter().flatten() {
            if let Some(it) = it.as_object() {
                schema.fields.insert(name.clone(), Self::read(it, depth + 1, left)?);
            }
        }
        Ok(schema)
    }

    /// What another says besides; its own words stand.
    fn take(&mut self, other: Self) {
        self.refers.extend(other.refers);
        for (name, it) in other.fields {
            self.fields.entry(name).or_insert(it);
        }
        let new: Vec<_> =
            other.required.into_iter().filter(|it| !self.required.contains(it)).collect();
        self.required.extend(new);
        self.about = self.about.take().or(other.about);
        self.of = self.of.take().or(other.of);
        self.item = self.item.take().or(other.item);
        self.value = self.value.take().or(other.value);
        self.is_open |= other.is_open;
        self.is_number_or_text |= other.is_number_or_text;
        if self.choices.is_empty() {
            self.choices = other.choices;
        }
    }
}

/// A schema with all that it refers to, each once: some lead back to themselves.
struct Whole<'a>(Vec<&'a Schema>);

impl<'a> Whole<'a> {
    fn first<T>(&self, of: impl FnMut(&'a Schema) -> Option<T>) -> Option<T> {
        self.0.iter().copied().find_map(of)
    }

    fn item(&self) -> Option<&'a Schema> {
        self.first(|it| it.item.as_deref())
    }

    fn value(&self) -> Option<&'a Schema> {
        self.first(|it| it.value.as_deref())
    }

    fn of(&self) -> Option<&'a str> {
        self.first(|it| it.of.as_deref())
    }

    fn field(&self, name: &str) -> Option<&'a Schema> {
        self.first(|it| it.fields.get(name))
    }

    fn requires(&self, name: &str) -> bool {
        self.0.iter().any(|it| it.required.iter().any(|it| it == name))
    }

    /// Nothing is said of what stands in it.
    fn says_nothing(&self) -> bool {
        let is_told = self.0.iter().any(|it| !it.fields.is_empty())
            || self.value().is_some()
            || self.item().is_some();
        let is_open = self.0.iter().any(|it| it.is_open);
        is_open || (!is_told && matches!(self.of(), None | Some("object")))
    }
}

impl Document {
    pub fn read(answer: &[u8]) -> Result<Self, String> {
        let root: Value = serde_json::from_slice(answer)
            .map_err(|_| "The cluster's document isn't one that can be read here.")?;
        let empty = Map::new();
        let all = root["components"]["schemas"].as_object().unwrap_or(&empty);
        if all.len() > SCHEMAS {
            return Err(format!("The cluster's document has {} schemas, too many.", all.len()));
        }
        let (mut schemas, mut kinds) = (HashMap::new(), HashMap::new());
        let mut left = NODES;
        for (name, it) in all {
            let Some(it) = it.as_object() else { continue };
            let named = it.get("x-kubernetes-group-version-kind").and_then(Value::as_array);
            for of in named.into_iter().flatten() {
                let part = |name: &str| of[name].as_str().unwrap_or_default().to_owned();
                let of =
                    Named { group: part("group"), version: part("version"), kind: part("kind") };
                if !of.version.is_empty() && !of.kind.is_empty() {
                    kinds.entry(of).or_insert_with(|| name.clone());
                }
            }
            schemas.insert(name.clone(), Schema::read(it, 0, &mut left)?);
        }
        Ok(Self { schemas, kinds, size: answer.len() })
    }

    pub fn has(&self, kind: &Named) -> bool {
        self.kinds.contains_key(kind)
    }

    fn whole<'a>(&'a self, of: &'a Schema) -> Whole<'a> {
        let (mut seen, mut all) = (HashSet::new(), vec![of]);
        let mut at = 0;
        while at < all.len() && all.len() < REFERS {
            let refers = all[at].refers.iter().filter(|it| seen.insert(it.as_str()));
            let others: Vec<_> = refers.filter_map(|it| self.schemas.get(it)).collect();
            all.extend(others);
            at += 1;
        }
        Whole(all)
    }

    /// Out of a list, into what it is of.
    fn inner<'a>(&'a self, mut of: Whole<'a>) -> Whole<'a> {
        for _ in 0..PATH {
            match of.item().filter(|_| of.of() == Some("array")) {
                Some(item) => of = self.whole(item),
                None => break,
            }
        }
        of
    }

    /// `path`: as [`fields`] has it, or as `kubectl` writes it, which says nothing of lists.
    pub fn look(&self, kind: &Named, path: &[String]) -> Looked {
        let Some(root) = self.kinds.get(kind).and_then(|it| self.schemas.get(it)) else {
            return Looked::NoKind;
        };
        if path.len() > PATH {
            return Looked::Open;
        }
        let (mut field, mut node) = (root, self.whole(root));
        let (mut is_required, mut named) = (false, Vec::new());
        for (at, step) in path.iter().enumerate() {
            if step != fields::ITEM {
                node = self.inner(node);
            }
            let next = match step.as_str() {
                fields::ITEM => node.item(),
                name => node.field(name).or_else(|| node.value()),
            };
            let Some(next) = next else {
                let holder = spoken(&kind.kind, &named);
                let is_open = node.says_nothing();
                return if is_open { Looked::Open } else { Looked::Unknown { at, holder } };
            };
            if step != fields::ITEM {
                is_required = node.field(step).is_some() && node.requires(step);
                named.push(step.clone());
            }
            (node, field) = (self.whole(next), next);
        }
        let about = node.first(|it| it.about.clone()).unwrap_or_default();
        let of = if path.is_empty() { "Object".into() } else { self.called(field, 0) };
        let choices = node.first(|it| Some(&it.choices).filter(|it| !it.is_empty()));
        let choices = choices.cloned().unwrap_or_default();
        let name = named.last().unwrap_or(&kind.kind).clone();
        Looked::Found(Box::new(Doc {
            kind: kind.clone(),
            field: Field { name, of, is_required, about },
            path: named,
            choices,
            fields: self.fields(&self.inner(node)),
        }))
    }

    fn fields(&self, of: &Whole) -> Vec<Field> {
        let mut all = BTreeMap::new();
        for (name, it) in of.0.iter().flat_map(|it| &it.fields) {
            all.entry(name).or_insert(it);
        }
        let field = |(name, it): (&String, &Schema)| Field {
            name: name.clone(),
            of: self.called(it, 0),
            is_required: of.requires(name),
            about: self.whole(it).first(|it| it.about.clone()).unwrap_or_default(),
        };
        all.into_iter().take(FIELDS).map(field).collect()
    }

    /// What `kubectl` calls a type.
    fn called(&self, of: &Schema, depth: usize) -> String {
        const NESTED: usize = 8;
        if of.is_number_or_text {
            return "IntOrString".into();
        }
        let refers = of.refers.first().and_then(|it| Some((it, self.schemas.get(it)?)));
        if let Some((name, other)) = refers {
            let short = name.rsplit('.').next().unwrap_or(name);
            let is_map = other.fields.is_empty() && other.value.is_some();
            return match other.of.as_deref() {
                _ if other.is_number_or_text => "IntOrString".into(),
                _ if short == "Quantity" => short.into(),
                Some("array") if depth < NESTED => self.called(other, depth + 1),
                Some("object") if is_map && depth < NESTED => self.called(other, depth + 1),
                Some("object" | "array") | None => short.into(),
                Some(simple) => simple.into(),
            };
        }
        let within = |it: &Option<Box<Schema>>| match it {
            Some(it) if depth < NESTED => self.called(it, depth + 1),
            _ => "Object".into(),
        };
        match of.of.as_deref() {
            Some("array") => format!("[]{}", within(&of.item)),
            Some("object") | None if of.value.is_some() && of.fields.is_empty() => {
                format!("map[string]{}", within(&of.value))
            }
            Some("object") | None => "Object".into(),
            Some(simple) => simple.into(),
        }
    }
}
