//! What a `.base` file says.

use super::expression::Expression;
use super::value::number_text;
use crate::code;
use crate::names;
use crate::yaml::{self, Value as Yaml};

const LARGEST: usize = 1 << 20;
const MOST_VIEWS: usize = 32;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Base {
    pub filters: Option<Filter>,
    /// By name, as they are written.
    pub formulas: Vec<(String, String)>,
    /// A column's title, by [`Base::canonical`].
    pub titles: Vec<(String, String)>,
    /// The base's own summaries, by name.
    pub summaries: Vec<(String, String)>,
    /// Never none.
    pub views: Vec<View>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    Is(Expression),
    /// It can't be read: the view says so and shows nothing.
    Invalid {
        source: String,
        problem: String,
    },
    All(Vec<Filter>),
    Any(Vec<Filter>),
    /// None of them.
    Not(Vec<Filter>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// `table`, `cards`, `list`, or another's.
    pub kind: String,
    pub name: String,
    pub filters: Option<Filter>,
    /// The columns: `file.name`, `note.status`, `status`, `formula.x`.
    pub order: Vec<String>,
    pub sort: Vec<Sort>,
    pub group_by: Option<Sort>,
    pub limit: Option<usize>,
    /// A column, and its summary's name.
    pub summaries: Vec<(String, String)>,
    /// The property that has a card's picture.
    pub image: Option<String>,
    /// `cover` or `contain`.
    pub image_fit: Option<String>,
    pub image_ratio: Option<f64>,
    pub card_size: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sort {
    pub property: String,
    pub is_descending: bool,
}

impl Base {
    /// The error is for a person. A file that says nothing is one table of all
    /// files, as a new base is.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > LARGEST {
            return Err("The base is too big to read.".to_owned());
        }
        let root = yaml::parse(text).map_err(|_| "The base isn't YAML that can be read.")?;
        if !matches!(root, Yaml::Null | Yaml::Map(_)) {
            let wanted = "A base is a YAML mapping: filters, formulas, properties, views.";
            return Err(wanted.to_owned());
        }
        let titles = pairs(root.get("properties")).filter_map(|(id, property)| {
            let title = property.get("displayName").map(scalar)?;
            (!title.is_empty()).then(|| (Self::canonical(id), title))
        });
        let named =
            |key: &str| pairs(root.get(key)).map(|(name, it)| (name.clone(), scalar(it))).collect();
        let mut views: Vec<View> = Vec::new();
        for view in items(root.get("views")).filter(|it| matches!(it, Yaml::Map(_))) {
            if views.len() < MOST_VIEWS {
                views.push(View::of(view, views.len()));
            }
        }
        if views.is_empty() {
            views.push(View::of(&Yaml::Null, 0));
        }
        Ok(Self {
            filters: root.get("filters").map(Filter::of),
            formulas: named("formulas"),
            titles: titles.collect(),
            summaries: named("summaries"),
            views,
        })
    }

    /// `status` and `note.status` are one property.
    pub fn canonical(id: &str) -> String {
        let id = id.trim();
        let is_whole = ["note.", "file.", "formula.", "this."].iter().any(|it| id.starts_with(it));
        if is_whole { id.to_owned() } else { format!("note.{id}") }
    }

    /// A column's title: the base's own, else its id as Obsidian writes it.
    pub fn title<'a>(&'a self, id: &'a str) -> &'a str {
        let canonical = Self::canonical(id);
        if let Some((_, title)) = self.titles.iter().find(|(id, _)| *id == canonical) {
            return title;
        }
        id.strip_prefix("note.").or_else(|| id.strip_prefix("formula.")).unwrap_or(id)
    }

    /// The view `![[x.base#View]]` names, in any case.
    pub fn view_named(&self, name: &str) -> Option<usize> {
        let exact = self.views.iter().position(|view| view.name == name);
        let key = names::key(name);
        exact.or_else(|| self.views.iter().position(|view| names::key(&view.name) == key))
    }
}

/// The `base` blocks of a note: each one's line, and what it says.
pub fn blocks(text: &str) -> Vec<(usize, &str)> {
    let blocks = code::blocks(text).into_iter();
    let bases = blocks.filter(|block| block.language.eq_ignore_ascii_case("base"));
    bases.map(|block| (block.line, &text[block.body])).collect()
}

fn pairs(map: Option<&Yaml>) -> impl Iterator<Item = &(String, Yaml)> {
    let pairs = if let Some(Yaml::Map(pairs)) = map { pairs.as_slice() } else { &[] };
    pairs.iter()
}

fn items(list: Option<&Yaml>) -> impl Iterator<Item = &Yaml> {
    list.and_then(Yaml::as_list).unwrap_or_default().iter()
}

fn scalar(value: &Yaml) -> String {
    match value.as_f64() {
        Some(number) if !matches!(value, Yaml::Text(_)) => number_text(number),
        _ => value.to_string(),
    }
}

/// A number written as one, larger than nothing.
fn size(value: Option<&Yaml>) -> Option<f64> {
    let value = value.filter(|value| !matches!(value, Yaml::Text(_)))?;
    value.as_f64().filter(|size| size.is_finite() && *size > 0.0)
}

impl Filter {
    fn of(value: &Yaml) -> Self {
        let source = match value {
            Yaml::Map(pairs) => {
                let each = |key: &str| {
                    let filters = value.get(key)?;
                    Some(match filters {
                        Yaml::List(filters) => filters.iter().map(Self::of).collect(),
                        one => vec![Self::of(one)],
                    })
                };
                return if let Some(all) = each("and") {
                    Self::All(all)
                } else if let Some(any) = each("or") {
                    Self::Any(any)
                } else if let Some(none) = each("not") {
                    Self::Not(none)
                } else {
                    let keys = pairs.iter().map(|(key, _)| &**key).collect::<Vec<_>>();
                    Self::Invalid {
                        source: keys.join(", "),
                        problem: "A filter is a statement, or and/or/not over a list.".to_owned(),
                    }
                };
            }
            Yaml::Text(text) => text.clone(),
            Yaml::Bool(_) => value.to_string(),
            other => {
                let problem = "A filter is a statement in quotes.".to_owned();
                return Self::Invalid { source: other.to_string(), problem };
            }
        };
        match Expression::parse(&source) {
            Ok(expression) => Self::Is(expression),
            Err(problem) => Self::Invalid { source, problem },
        }
    }

    /// Why it can't be read, when it can't.
    pub(super) fn problem(&self) -> Option<String> {
        match self {
            Self::Is(_) => None,
            Self::Invalid { source, problem } => {
                Some(format!("The filter “{source}” can't be read: {problem}"))
            }
            Self::All(filters) | Self::Any(filters) | Self::Not(filters) => {
                filters.iter().find_map(Self::problem)
            }
        }
    }
}

impl Sort {
    /// `{property, direction}`, or the property alone.
    fn of(value: &Yaml) -> Option<Self> {
        let (property, direction) = match value {
            Yaml::Map(_) => (scalar(value.get("property")?), value.get("direction")),
            Yaml::Text(property) => (property.clone(), None),
            _ => return None,
        };
        let direction = direction.and_then(Yaml::as_str).unwrap_or_default().to_uppercase();
        let sort = Self { property, is_descending: direction.starts_with("DESC") };
        (!sort.property.is_empty()).then_some(sort)
    }
}

impl View {
    fn of(view: &Yaml, at: usize) -> Self {
        let text = |key: &str| {
            view.get(key).and_then(Yaml::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
        };
        let kind = text("type").unwrap_or_else(|| "table".to_owned());
        let name = view.get("name").map(scalar).filter(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| {
            let number = if at == 0 { String::new() } else { format!(" {}", at + 1) };
            capitalized(&kind) + &number
        });
        let limit = view.get("limit").filter(|limit| !matches!(limit, Yaml::Text(_)));
        let limit = limit.and_then(Yaml::as_f64).filter(|limit| *limit >= 0.0);
        let summaries = pairs(view.get("summaries"));
        Self {
            name,
            filters: view.get("filters").map(Filter::of),
            order: items(view.get("order")).map(scalar).filter(|id| !id.is_empty()).collect(),
            sort: items(view.get("sort")).filter_map(Sort::of).collect(),
            group_by: view.get("groupBy").and_then(Sort::of),
            limit: limit.map(|limit| limit as usize),
            summaries: summaries.map(|(id, name)| (id.clone(), scalar(name))).collect(),
            image: text("image"),
            image_fit: text("imageFit").filter(|fit| matches!(&**fit, "cover" | "contain")),
            image_ratio: size(view.get("imageAspectRatio")).map(|ratio| ratio.min(10.0)),
            card_size: size(view.get("cardSize")).map(|size| size.clamp(80.0, 1000.0)),
            kind,
        }
    }
}

pub(super) fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}
