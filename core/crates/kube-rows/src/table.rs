//! A list as the API server lays it out: `kubectl get`'s own columns, a custom
//! resource's too, so one table shows every kind.
//!
//! Lists are asked for with their rows only, and a row is known by its
//! namespace and name; the object is asked for when somebody opens it. Where
//! the objects' metadata comes along (across all namespaces, which is where the
//! namespace is), a few things of it are kept and the rest is passed over
//! unread: never an annotation, `kubectl`'s copy of what was applied among
//! them, never a label but `app.kubernetes.io/…`, never anything of a Secret
//! but its row.

use std::borrow::Cow;
use std::fmt;
use std::ops::Index;
use std::sync::Arc;

use serde::de::{DeserializeSeed, MapAccess, SeqAccess};
use serde_json::value::RawValue;

use crate::json::{self, Given, Key, Take};
use crate::kind::{Kind, Known};
use crate::row::{self, Beside, Keep, Maker, Row};
use crate::status::{Status, StatusFields};
use crate::time;

/// One of a Table's columns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// OpenAPI's: `string`, `integer`, `number`, `boolean`, `date`.
    pub kind: String,
    /// `name` for the one that says which object a row is.
    pub format: String,
    pub description: String,
    /// 0 for the columns `kubectl get` shows; the rest are `-o wide`'s.
    pub priority: i64,
}

impl Column {
    /// A column of text, in the default view.
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), kind: "string".into(), ..Self::default() }
    }
}

/// A list's columns, and where among them the ones are that are read. Found
/// once: a list of 10,000 rows is not searched for its Status 10,000 times.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    all: Vec<Column>,
    pub(crate) name: usize,
    pub(crate) namespace: Option<usize>,
    pub(crate) status: Option<usize>,
    pub(crate) kind: Option<usize>,
    pub(crate) ready: Option<usize>,
    pub(crate) desired: Option<usize>,
    pub(crate) updated: Option<usize>,
    pub(crate) available: Option<usize>,
    pub(crate) restarts: Option<usize>,
    pub(crate) age: Option<usize>,
    pub(crate) created: Option<usize>,
    /// How long ago an event was seen last.
    pub(crate) seen: Option<usize>,
    address: Option<usize>,
}

impl Columns {
    pub fn new(mut all: Vec<Column>) -> Self {
        all.truncate(row::CELLS);
        let find =
            |name: &str| all.iter().position(|column| column.name.eq_ignore_ascii_case(name));
        Self {
            name: all
                .iter()
                .position(|column| column.format == "name")
                .or_else(|| find("Name"))
                .unwrap_or(0),
            namespace: find("Namespace"),
            status: find("Status"),
            kind: find("Type"),
            ready: find("Ready"),
            desired: find("Desired"),
            updated: find("Up-to-date"),
            available: find("Available"),
            restarts: find("Restarts"),
            age: find("Age"),
            created: find("Created At"),
            seen: find("Last Seen"),
            address: find("URL"),
            all,
        }
    }

    /// Where the column called `name` is, in any case.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.all.iter().position(|column| column.name.eq_ignore_ascii_case(name))
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn get(&self, at: usize) -> Option<&Column> {
        self.all.get(at)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Column> {
        self.all.iter()
    }
}

impl Index<usize> for Columns {
    type Output = Column;

    fn index(&self, at: usize) -> &Column {
        &self.all[at]
    }
}

/// A list, or a page of one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Arc<Columns>,
    pub rows: Vec<Row>,
    /// The list's, to watch from.
    pub version: Option<String>,
    /// Where the next page begins, when the server cut the list.
    pub next: Option<String>,
    /// How many more there are, where the server says.
    pub remaining: Option<i64>,
}

/// An answer that is no list. It says where it went wrong and never what the
/// answer said: an object that fails to read may be a Secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Malformed(pub(crate) String);

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "The server's answer can't be read: {}", self.0)
    }
}

impl std::error::Error for Malformed {}

impl From<serde_json::Error> for Malformed {
    fn from(error: serde_json::Error) -> Self {
        Self(format!("line {}, column {}", error.line(), error.column()))
    }
}

impl From<std::str::Utf8Error> for Malformed {
    fn from(error: std::str::Utf8Error) -> Self {
        Self(error.to_string())
    }
}

/// Reads the lists of one kind, each asked for in one namespace or across all.
#[derive(Clone, Debug)]
pub struct Reader {
    known: Known,
    namespaced: bool,
    namespace: Option<String>,
    keep: Option<Keep>,
}

impl Reader {
    /// `namespace`: the one the list is asked for in.
    pub fn new(kind: &Kind, namespace: Option<&str>) -> Self {
        let namespace = namespace.filter(|_| kind.namespaced).map(Into::into);
        Self { known: kind.known(), namespaced: kind.namespaced, namespace, keep: None }
    }

    /// With what `keep` makes of each object's metadata. A Secret's is shown to
    /// nobody.
    pub fn keeping(self, keep: Option<Keep>) -> Self {
        Self { keep: keep.filter(|_| self.known != Known::Secrets), ..self }
    }

    /// A Table; or, from a server that has none for the kind, its plain list
    /// as names and times. `kept`: the columns of an earlier page.
    pub fn read(&self, bytes: &[u8], kept: Option<&Arc<Columns>>) -> Result<Table, Malformed> {
        let text = str::from_utf8(bytes)?;
        let mut read = Reading::new(self, kept.cloned().unwrap_or_default());
        let mut json = serde_json::Deserializer::from_str(text);
        Given(&mut read).deserialize(&mut json).and_then(|()| json.end())?;
        read.table()
    }
}

/// One answer as it is read: a Table, a plain list, one object, or a `Status`.
/// Which one is known only at its end, for its keys come in any order.
pub(crate) struct Reading<'a, 'de> {
    reader: &'a Reader,
    pub(crate) columns: Arc<Columns>,
    /// Whether the columns stand: rows that come before them wait in `later`.
    settled: bool,
    later: Option<&'de RawValue>,
    maker: Maker,
    rows: Vec<Row>,
    items: Option<Vec<Item>>,
    said: String,
    pub(crate) metadata: Metadata,
    /// Whether a row's object is marked as a first list's end.
    ends_first_list: bool,
    status: StatusFields,
}

#[derive(Default)]
pub(crate) struct Metadata {
    pub(crate) version: Option<String>,
    next: Option<String>,
    remaining: Option<i64>,
    item: Item,
    ends_first_list: bool,
}

/// What a plain object says of itself.
#[derive(Default)]
struct Item {
    name: Option<String>,
    namespace: Option<String>,
    created: String,
}

const FIRST_LIST_ENDS: &str = "k8s.io/initial-events-end";
/// The longest resource version, or place of a next page.
const TOKEN: usize = 64 * 1024;

impl<'a, 'de> Reading<'a, 'de> {
    pub(crate) fn new(reader: &'a Reader, columns: Arc<Columns>) -> Self {
        Self {
            reader,
            columns,
            settled: false,
            later: None,
            maker: Maker::default(),
            rows: Vec::new(),
            items: None,
            said: String::new(),
            metadata: Metadata::default(),
            ends_first_list: false,
            status: StatusFields::default(),
        }
    }

    pub(crate) fn is_table(&self) -> bool {
        self.said == "Table"
    }

    pub(crate) fn ends_first_list(&self) -> bool {
        self.metadata.ends_first_list || self.is_table() && self.ends_first_list
    }

    pub(crate) fn status(self) -> Status {
        self.status.read()
    }

    pub(crate) fn table(self) -> Result<Table, Malformed> {
        let Metadata { version, next, remaining, item, .. } = self.metadata;
        let next = next.filter(|next| !next.is_empty());
        if self.said == "Table" {
            return Ok(Table { columns: self.columns, rows: self.rows, version, next, remaining });
        }
        let items = match self.items {
            Some(items) => items,
            None if item.name.is_some() => vec![item],
            None if self.said.is_empty() => return Err(Malformed("it says no kind".into())),
            None => return Err(Malformed(json::cut(&self.said, 100).into())),
        };
        let (columns, rows) = plain(self.reader, &items);
        Ok(Table { columns: Arc::new(columns), rows, version, next, remaining: None })
    }
}

/// What a server without Tables gives: a name, and when it was made.
fn plain(reader: &Reader, items: &[Item]) -> (Columns, Vec<Row>) {
    let namespaced = reader.namespaced && items.iter().any(|item| item.namespace.is_some());
    let mut columns = vec![
        Column { format: "name".into(), ..Column::new("Name") },
        Column { kind: "date".into(), ..Column::new("Created At") },
    ];
    if namespaced {
        columns.insert(0, Column::new("Namespace"));
    }
    let mut maker = Maker::default();
    let rows = items.iter().filter_map(|item| {
        let namespace = item.namespace.as_deref().filter(|_| namespaced);
        maker.begin();
        if namespaced {
            maker.words(namespace.unwrap_or_default());
        }
        maker.words(item.name.as_deref()?);
        maker.words(&item.created);
        maker.finish(
            namespaced.into(),
            namespace.or(reader.namespace.as_deref()),
            &Beside::default(),
        )
    });
    let rows = rows.collect();
    (Columns::new(columns), rows)
}

impl<'de> Take<'de> for &mut Reading<'_, 'de> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "kind" => self.said = json::owned(&mut object, row::NAME)?.unwrap_or_default(),
                "metadata" => {
                    self.metadata = Metadata::default();
                    object.next_value_seed(Given(&mut self.metadata))?;
                }
                "columnDefinitions" => {
                    let mut columns = Vec::new();
                    object.next_value_seed(Given(Definitions(&mut columns)))?;
                    if !columns.is_empty() {
                        self.columns = Arc::new(Columns::new(columns));
                    }
                    self.settled = true;
                }
                "rows" if self.settled => {
                    self.rows.clear();
                    object.next_value_seed(Given(Rows(self)))?;
                }
                "rows" => self.later = Some(json::raw(&mut object)?),
                "items" => {
                    let items = self.items.insert(Vec::new());
                    object.next_value_seed(Given(Items(items)))?;
                }
                _ if self.status.takes(&key) => self.status.take(&key, &mut object)?,
                _ => json::skip(&mut object)?,
            }
        }
        // The rows came first, or no columns did: read now that these stand.
        if let Some(rows) = self.later.take() {
            self.rows.clear();
            let again =
                Given(Rows(self)).deserialize(&mut serde_json::Deserializer::from_str(rows.get()));
            again.map_err(serde::de::Error::custom)?;
        }
        Ok(())
    }
}

impl<'de> Take<'de> for &mut Metadata {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "resourceVersion" => self.version = json::owned(&mut object, TOKEN)?,
                "continue" => self.next = json::owned(&mut object, TOKEN)?,
                "remainingItemCount" => self.remaining = json::whole(json::raw(&mut object)?),
                "name" => self.item.name = json::owned(&mut object, row::NAME)?,
                "namespace" => self.item.namespace = json::owned(&mut object, row::NAME)?,
                "creationTimestamp" => {
                    self.item.created = json::owned(&mut object, row::NAME)?.unwrap_or_default()
                }
                "annotations" => {
                    object.next_value_seed(Given(FirstListEnds(&mut self.ends_first_list)))?
                }
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

struct FirstListEnds<'a>(&'a mut bool);

impl<'de> Take<'de> for FirstListEnds<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            if key == FIRST_LIST_ENDS {
                *self.0 = json::text(json::raw(&mut object)?).as_deref() == Some("true");
            } else {
                json::skip(&mut object)?;
            }
        }
        Ok(())
    }
}

struct Definitions<'a>(&'a mut Vec<Column>);

impl<'de> Take<'de> for Definitions<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        loop {
            // One that is no column keeps its place: the cells go by it.
            let mut column = Column { kind: "string".into(), ..Column::default() };
            if list.next_element_seed(Given(&mut column))?.is_none() {
                return Ok(());
            }
            if self.0.len() < row::CELLS {
                self.0.push(column);
            }
        }
    }
}

impl<'de> Take<'de> for &mut Column {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            let text = match &*key {
                "name" => &mut self.name,
                "type" => &mut self.kind,
                "format" => &mut self.format,
                "description" => &mut self.description,
                "priority" => {
                    self.priority = json::whole(json::raw(&mut object)?).unwrap_or(0);
                    continue;
                }
                _ => {
                    json::skip(&mut object)?;
                    continue;
                }
            };
            if let Some(said) = json::owned(&mut object, 4 * row::NAME)? {
                *text = said;
            }
        }
        Ok(())
    }
}

struct Items<'a>(&'a mut Vec<Item>);

impl<'de> Take<'de> for Items<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        loop {
            let mut metadata = Metadata::default();
            if list.next_element_seed(Given(Inside("metadata", &mut metadata)))?.is_none() {
                return Ok(());
            }
            if metadata.item.name.is_some() {
                self.0.push(metadata.item);
            }
        }
    }
}

/// What is under one key of an object, for whom it is.
struct Inside<'a, T>(&'static str, &'a mut T);

impl<'de, T> Take<'de> for Inside<'_, T>
where
    for<'b> &'b mut T: Take<'de>,
{
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            if key == self.0 {
                object.next_value_seed(Given(&mut *self.1))?;
            } else {
                json::skip(&mut object)?;
            }
        }
        Ok(())
    }
}

struct Rows<'r, 'a, 'de>(&'r mut Reading<'a, 'de>);

impl<'de> Take<'de> for Rows<'_, '_, 'de> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        while list.next_element_seed(Given(OneRow(self.0)))?.is_some() {}
        Ok(())
    }
}

struct OneRow<'r, 'a, 'de>(&'r mut Reading<'a, 'de>);

impl<'de> Take<'de> for OneRow<'_, '_, 'de> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        let read = self.0;
        let columns = &read.columns;
        let mut beside = Beside::default();
        read.maker.begin();
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "cells" => {
                    read.maker.begin();
                    let careful = read.reader.known == Known::FluxSource;
                    object.next_value_seed(Given(Cells {
                        maker: &mut read.maker,
                        columns,
                        careful,
                    }))?;
                }
                "object" => {
                    beside = Beside::default();
                    object.next_value_seed(Given(Embedded {
                        beside: &mut beside,
                        ends_first_list: &mut read.ends_first_list,
                        keep: read.reader.keep,
                    }))?;
                }
                _ => json::skip(&mut object)?,
            }
        }
        // Who it is comes from what the server keeps, its metadata, then from
        // where it was asked for. A column called Namespace is only a column:
        // a custom resource may have one that says something else.
        let column = columns.namespace.filter(|at| *at != columns.name);
        let namespace = match (&beside.namespace, &read.reader.namespace) {
            _ if !read.reader.namespaced => None,
            (Some(said), _) | (None, Some(said)) => Some(Cow::Borrowed(&**said)),
            _ => column.map(|at| Cow::Owned(read.maker.text(at).to_owned())),
        };
        read.rows.extend(read.maker.finish(columns.name, namespace.as_deref(), &beside));
        Ok(())
    }
}

struct Cells<'a> {
    maker: &'a mut Maker,
    columns: &'a Columns,
    careful: bool,
}

impl<'de> Take<'de> for Cells<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        let Columns { name, address, .. } = *self.columns;
        let mut at = 0;
        while let Some(raw) = list.next_element::<&RawValue>()? {
            self.maker.cell(raw, at == name, self.careful, address == Some(at));
            at += 1;
        }
        Ok(())
    }
}

/// A row's object: its metadata, or all of it where the list was asked for so.
struct Embedded<'a> {
    beside: &'a mut Beside,
    ends_first_list: &'a mut bool,
    keep: Option<Keep>,
}

impl<'de> Take<'de> for Embedded<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "metadata" => {
                    let metadata = Given(EmbeddedMetadata(self.beside, self.ends_first_list));
                    let Some(keep) = self.keep else {
                        object.next_value_seed(metadata)?;
                        continue;
                    };
                    let raw = json::raw(&mut object)?;
                    let read =
                        metadata.deserialize(&mut serde_json::Deserializer::from_str(raw.get()));
                    read.map_err(serde::de::Error::custom)?;
                    self.beside.kept = keep(raw);
                }
                "status" => object.next_value_seed(Given(Inside(
                    "conditions",
                    &mut Conditions(&mut self.beside.conditions),
                )))?,
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

struct EmbeddedMetadata<'a>(&'a mut Beside, &'a mut bool);

impl<'de> Take<'de> for EmbeddedMetadata<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        let beside = self.0;
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "namespace" => {
                    beside.namespace =
                        json::owned(&mut object, row::NAME)?.filter(|n| !n.is_empty())
                }
                "creationTimestamp" => {
                    beside.created =
                        json::text(json::raw(&mut object)?).and_then(|text| time::parse(&text));
                }
                "labels" => object.next_value_seed(Given(Labels(beside)))?,
                "annotations" => object.next_value_seed(Given(Annotations(beside, self.1)))?,
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

/// The labels every application has, which an application is grouped by. The
/// others are not kept.
const APPLICATION: &str = "app.kubernetes.io/";

struct Labels<'a>(&'a mut Beside);

impl<'de> Take<'de> for Labels<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            self.0.argo_marked |= key == "argocd.argoproj.io/instance";
            if key.starts_with(APPLICATION) && self.0.labels.len() < row::LABELS {
                if let Some(value) = json::owned(&mut object, row::NAME)? {
                    self.0.labels.push((json::cut(&key, row::NAME).to_owned(), value));
                }
            } else {
                json::skip(&mut object)?;
            }
        }
        // The server gives them in the order of their names; said here, a row
        // is the same bytes whoever sent it.
        self.0.labels.sort();
        Ok(())
    }
}

/// Only their names are looked at. `kubectl` keeps a whole copy of the object
/// in one, a Secret's values with it.
struct Annotations<'a>(&'a mut Beside, &'a mut bool);

impl<'de> Take<'de> for Annotations<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            self.0.argo_marked |= key == "argocd.argoproj.io/tracking-id";
            if key == FIRST_LIST_ENDS {
                *self.1 |= json::text(json::raw(&mut object)?).as_deref() == Some("true");
            } else {
                json::skip(&mut object)?;
            }
        }
        Ok(())
    }
}

struct Conditions<'a>(&'a mut Vec<(String, String, Option<String>)>);

impl<'de> Take<'de> for &mut Conditions<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        loop {
            let mut one = OneCondition::default();
            if list.next_element_seed(Given(&mut one))?.is_none() {
                return Ok(());
            }
            if let OneCondition(Some(kind), Some(status), reason) = one
                && self.0.len() < row::CONDITIONS
            {
                self.0.push((kind, status, reason));
            }
        }
    }
}

#[derive(Default)]
struct OneCondition(Option<String>, Option<String>, Option<String>);

impl<'de> Take<'de> for &mut OneCondition {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "type" => self.0 = json::owned(&mut object, row::NAME)?,
                "status" => self.1 = json::owned(&mut object, row::NAME)?,
                "reason" => self.2 = json::owned(&mut object, row::NAME)?,
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}
