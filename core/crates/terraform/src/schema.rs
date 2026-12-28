//! A resource's or a data source's arguments as its provider describes them (TF-N7):
//! `terraform providers schema -json`, which the installed provider answers, so of the
//! version the lock file pins.
//!
//! Read by name: names, types, what is required, optional, computed, sensitive or
//! deprecated, and descriptions, each cut; nested blocks to a depth. Nothing else of a
//! schema is kept, and nothing is fetched: the registry's page is a link that a person
//! opens.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

use crate::hcl::Body;

/// A description is kept up to so many characters.
pub const LONGEST_DESCRIPTION: usize = 600;
/// Nested blocks are read so deep; a deeper one is named, and empty.
pub const DEEPEST: usize = 5;
/// A type is written up to so many characters.
const LONGEST_TYPE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Resource,
    DataSource,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Resource, Self::DataSource];

    /// As a block's keyword has it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Resource => "resource",
            Self::DataSource => "data",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Resource => "resource",
            Self::DataSource => "data source",
        }
    }

    fn schema_key(self) -> &'static str {
        match self {
            Self::Resource => "resource_schemas",
            Self::DataSource => "data_source_schemas",
        }
    }

    fn registry_folder(self) -> &'static str {
        match self {
            Self::Resource => "resources",
            Self::DataSource => "data-sources",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    /// As HCL writes it: `string`, `list(string)`, `map(object({ … }))`.
    pub kind: String,
    pub is_required: bool,
    pub is_optional: bool,
    pub is_computed: bool,
    pub is_sensitive: bool,
    pub is_deprecated: bool,
    pub description: String,
}

impl Argument {
    /// Only read back: computed, never set.
    pub fn is_attribute_only(&self) -> bool {
        self.is_computed && !self.is_required && !self.is_optional
    }

    fn bytes(&self) -> usize {
        64 + self.name.len() + self.kind.len() + self.description.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    /// `single`, `list`, `set`, `map`, `group`.
    pub nesting: String,
    pub min_items: i64,
    pub max_items: i64,
    pub description: String,
    pub arguments: Vec<Argument>,
    pub blocks: Vec<Block>,
}

impl Block {
    fn bytes(&self) -> usize {
        96 + self.name.len()
            + self.description.len()
            + self.arguments.iter().map(Argument::bytes).sum::<usize>()
            + self.blocks.iter().map(Block::bytes).sum::<usize>()
    }
}

/// One type's arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub kind: Kind,
    /// `aws_s3_bucket`.
    pub name: String,
    /// The provider's address: `registry.terraform.io/hashicorp/aws`.
    pub provider: String,
    pub description: String,
    pub is_deprecated: bool,
    pub arguments: Vec<Argument>,
    pub blocks: Vec<Block>,
}

impl Doc {
    /// The registry's page for the type at `version`, the lock file's: only for a
    /// provider of registry.terraform.io, whose pages' paths are known. None for another
    /// registry, a built-in provider, or a name that is none.
    pub fn registry_url(&self, version: Option<&str>) -> Option<String> {
        let is_plain = |word: &str| {
            !word.is_empty()
                && word.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        };
        let parts: Vec<&str> = self.provider.split('/').filter(|part| !part.is_empty()).collect();
        let ["registry.terraform.io", namespace, name] = *parts else { return None };
        let page = self.name.strip_prefix(&format!("{name}_")).unwrap_or(&self.name);
        let release = version.filter(|version| is_plain(version)).unwrap_or("latest");
        let folder = self.kind.registry_folder();
        (is_plain(namespace) && is_plain(name) && is_plain(page)).then(|| {
            format!("https://registry.terraform.io/providers/{namespace}/{name}/{release}/docs/{folder}/{page}")
        })
    }

    /// About how many bytes it holds: what a cache of them counts.
    pub fn bytes(&self) -> usize {
        128 + self.name.len()
            + self.provider.len()
            + self.description.len()
            + self.arguments.iter().map(Argument::bytes).sum::<usize>()
            + self.blocks.iter().map(Block::bytes).sum::<usize>()
    }
}

/// Why a schema isn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotJson,
    NoProviders,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(match self {
            Self::NotJson => "terraform's answer isn't JSON",
            Self::NoProviders => "terraform's answer has no provider schemas",
        })
    }
}

impl std::error::Error for Error {}

/// Every type that a root's providers describe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schemas {
    /// By `resource.aws_s3_bucket`, `data.aws_s3_bucket`.
    docs: BTreeMap<String, Doc>,
}

impl Schemas {
    /// `providers schema -json`'s output. A provider or a type that isn't of the shape
    /// expected is left out, never guessed at.
    pub fn read(json: &[u8]) -> Result<Self, Error> {
        let Ok(Value::Object(whole)) = serde_json::from_slice::<Value>(json) else {
            return Err(Error::NotJson);
        };
        let Some(Value::Object(providers)) = whole.get("provider_schemas") else {
            return Err(Error::NoProviders);
        };
        let mut docs = BTreeMap::new();
        for (address, provider) in sorted(providers) {
            for kind in Kind::ALL {
                let Some(Value::Object(types)) = provider.get(kind.schema_key()) else { continue };
                for (name, schema) in sorted(types) {
                    let Some(Value::Object(block)) = schema.get("block") else { continue };
                    let doc = Doc {
                        kind,
                        name: name.clone(),
                        provider: address.clone(),
                        description: cut(block.get("description")),
                        is_deprecated: flag(block, "deprecated"),
                        arguments: arguments(block.get("attributes")),
                        blocks: blocks(block.get("block_types"), 1),
                    };
                    docs.insert(key(kind, name), doc);
                }
            }
        }
        Ok(Self { docs })
    }

    pub fn doc(&self, kind: Kind, name: &str) -> Option<&Doc> {
        self.docs.get(&key(kind, name))
    }

    /// In the order of their kinds' words and their names: data sources first.
    pub fn docs(&self) -> impl Iterator<Item = &Doc> {
        self.docs.values()
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.docs.values().map(Doc::bytes).sum()
    }
}

fn key(kind: Kind, name: &str) -> String {
    format!("{}.{name}", kind.word())
}

/// The type whose block `at` is in, a byte of `text`, or at its end: what Docs is about.
/// Only a `resource` or a `data` block with a type.
pub fn target(text: &str, at: usize) -> Option<(Kind, String)> {
    let body = Body::read(text);
    let block =
        body.blocks.iter().find(|block| block.place.contains(&at) || block.place.end == at)?;
    let name = block.labels.first().filter(|name| !name.is_empty())?;
    let kind = match &*block.kind {
        "resource" => Kind::Resource,
        "data" => Kind::DataSource,
        _ => return None,
    };
    Some((kind, name.to_string()))
}

/// An object's fields in the order of their names, whatever order the map keeps.
fn sorted(fields: &Map<String, Value>) -> Vec<(&String, &Map<String, Value>)> {
    let mut sorted: Vec<_> =
        fields.iter().filter_map(|(name, value)| Some((name, value.as_object()?))).collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    sorted
}

fn flag(object: &Map<String, Value>, name: &str) -> bool {
    object.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn cut(text: Option<&Value>) -> String {
    let text = text.and_then(Value::as_str).unwrap_or_default().trim();
    let mut letters = text.graphemes(true);
    let kept: String = letters.by_ref().take(LONGEST_DESCRIPTION).collect();
    match letters.next() {
        Some(_) => kept + "…",
        None => kept,
    }
}

/// `text`, cut to so many characters with `…` after.
fn shortened(text: String, most: usize) -> String {
    let mut letters = text.graphemes(true);
    let kept: String = letters.by_ref().take(most).collect();
    match letters.next() {
        Some(_) => kept + "…",
        None => text,
    }
}

fn arguments(value: Option<&Value>) -> Vec<Argument> {
    let Some(Value::Object(attributes)) = value else { return Vec::new() };
    sorted(attributes)
        .into_iter()
        .map(|(name, attribute)| {
            let kind = match (attribute.get("type"), attribute.get("nested_type")) {
                (Some(kind), _) => type_name(kind),
                (None, Some(Value::Object(nested))) => nested_type_name(nested),
                _ => "dynamic".to_owned(),
            };
            Argument {
                name: name.clone(),
                kind,
                is_required: flag(attribute, "required"),
                is_optional: flag(attribute, "optional"),
                is_computed: flag(attribute, "computed"),
                is_sensitive: flag(attribute, "sensitive"),
                is_deprecated: flag(attribute, "deprecated"),
                description: cut(attribute.get("description")),
            }
        })
        .collect()
}

fn blocks(value: Option<&Value>, depth: usize) -> Vec<Block> {
    let Some(Value::Object(types)) = value else { return Vec::new() };
    sorted(types)
        .into_iter()
        .map(|(name, kind)| {
            let count = |name: &str| kind.get(name).and_then(Value::as_i64).unwrap_or(0);
            let nesting = kind.get("nesting_mode").and_then(Value::as_str).unwrap_or("single");
            let mut block = Block {
                name: name.clone(),
                nesting: nesting.to_owned(),
                min_items: count("min_items"),
                max_items: count("max_items"),
                ..Block::default()
            };
            if let Some(Value::Object(inner)) = kind.get("block") {
                block.description = cut(inner.get("description"));
                if depth < DEEPEST {
                    block.arguments = arguments(inner.get("attributes"));
                    block.blocks = blocks(inner.get("block_types"), depth + 1);
                }
            }
            block
        })
        .collect()
}

/// A type as its JSON says it, written as HCL writes it: `"string"`, `["list","string"]`
/// is `list(string)`, `["object",{"a":"string"}]` is `object({ a = string })`. Past a
/// depth or a length, `…`.
pub fn type_name(value: &Value) -> String {
    type_name_at(value, 0)
}

fn type_name_at(value: &Value, depth: usize) -> String {
    if depth >= 8 {
        return "…".to_owned();
    }
    if let Value::String(name) = value {
        return name.clone();
    }
    let Some([Value::String(head), inner]) = value.as_array().map(Vec::as_slice) else {
        return "dynamic".to_owned();
    };
    let name = match &**head {
        "list" | "set" | "map" => format!("{head}({})", type_name_at(inner, depth + 1)),
        "object" => {
            let fields = inner.as_object().map(sorted_values).unwrap_or_default();
            let fields = fields
                .into_iter()
                .map(|(name, field)| format!("{name} = {}", type_name_at(field, depth + 1)));
            format!("object({{ {} }})", fields.collect::<Vec<_>>().join(", "))
        }
        "tuple" => {
            let items = inner.as_array().map(Vec::as_slice).unwrap_or_default();
            let items = items.iter().map(|item| type_name_at(item, depth + 1));
            format!("tuple([{}])", items.collect::<Vec<_>>().join(", "))
        }
        _ => "dynamic".to_owned(),
    };
    shortened(name, LONGEST_TYPE)
}

fn sorted_values(fields: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut sorted: Vec<_> = fields.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    sorted
}

/// A protocol 6 attribute's nested type: its attributes as an object, in its nesting.
fn nested_type_name(nested: &Map<String, Value>) -> String {
    let attributes = nested.get("attributes").and_then(Value::as_object);
    let fields =
        attributes.map(sorted_values).unwrap_or_default().into_iter().map(|(name, attribute)| {
            let kind = attribute.get("type").map_or_else(|| "…".to_owned(), type_name);
            format!("{name} = {kind}")
        });
    let object = format!("object({{ {} }})", fields.collect::<Vec<_>>().join(", "));
    let shaped = match nested.get("nesting_mode").and_then(Value::as_str) {
        Some(mode @ ("list" | "set" | "map")) => format!("{mode}({object})"),
        _ => object,
    };
    shortened(shaped, LONGEST_TYPE)
}
