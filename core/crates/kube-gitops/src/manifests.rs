//! What the manifests of a checkout name: of each document its `apiVersion`, `kind`,
//! `metadata.name` and `metadata.namespace`, the four things that a mark says of the
//! object it is on. Nothing else of them is kept.
//!
//! Only the files that git has are read ([`git::manifests`](crate::git::manifests)), and
//! none through a link, which may lead anywhere. What can't be compared is counted and
//! said: a Helm template says what it names only once it is rendered, and a
//! kustomization may build other names than its files have.
//!
//! It reads files, so it isn't for a thread that draws.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use saphyr_parser::{Event, Parser, ScalarStyle, ScanError, StrInput};

use crate::binding;
use crate::health::Kind;
use crate::tracking::{is_kind, is_label, is_name};

/// How many files are read, how long each may be, and all of them together.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub files: usize,
    pub longest: usize,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { files: 2_000, longest: 256 << 10, bytes: 32 << 20 }
    }
}

/// What is in these is for trying something out, or somebody else's.
const PASSED_OVER: [&str; 6] = ["test", "tests", "testdata", "examples", "fixtures", "vendor"];
/// What is right under these is called as what it deploys.
const HOMES: [&str; 5] = ["apps", "deploy", "k8s", "charts", "manifests"];

/// An object as a document names it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Named {
    /// Empty for the core group.
    pub group: String,
    pub kind: String,
    /// `None` where the document says none: kustomize gives it one, or Argo CD.
    pub namespace: Option<String>,
    pub name: String,
}

/// `Deployment shop/api`.
impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ", self.kind)?;
        if let Some(namespace) = &self.namespace {
            write!(f, "{namespace}/")?;
        }
        f.write_str(&self.name)
    }
}

/// What was read, and what couldn't be.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifests {
    /// Each object, and the files that name it.
    objects: BTreeMap<Named, Vec<String>>,
    /// The folders that are called as what they deploy.
    folders: BTreeSet<String>,
    /// How many files git has, and how many documents named an object.
    files: usize,
    documents: usize,
    templates: usize,
    renamed: usize,
    /// What a person is offered to bind: see [`Guess`].
    /// Each with the folder it is in.
    charts: Vec<(String, String)>,
    placed: BTreeSet<String>,
    parts_of: BTreeMap<String, usize>,
    bindable: usize,
    passed_over: usize,
    links: usize,
    unread: usize,
    /// What ended the reading early.
    cut: Option<String>,
}

impl Manifests {
    /// Reads `paths` in the checkout at `root`, from its top and with `/` as git writes
    /// them, in their order.
    pub fn read<'a>(root: &Path, paths: impl Iterator<Item = &'a str>, limits: Limits) -> Self {
        let mut read = Self::default();
        let mut folders = Folders { root, are_real: HashMap::new() };
        let (mut taken, mut bytes) = (0, 0);
        for path in paths {
            read.files += 1;
            let parts: Vec<&str> = path.split('/').collect();
            let (name, above) = parts.split_last().expect("a split has a part");
            if read.cut.is_some() {
                continue;
            }
            if above.iter().any(|part| PASSED_OVER.iter().any(|it| part.eq_ignore_ascii_case(it))) {
                read.passed_over += 1;
                continue;
            }
            if taken == limits.files {
                read.cut = Some(format!("only {taken} files read"));
                continue;
            }
            taken += 1;
            for pair in above.windows(2) {
                if HOMES.iter().any(|home| pair[0].eq_ignore_ascii_case(home)) {
                    read.folders.insert(pair[1].to_lowercase());
                }
            }
            let text = match folders.open(path, limits.longest) {
                Ok(text) => text,
                Err(Unread::Link) => {
                    read.links += 1;
                    continue;
                }
                Err(Unread::No) => {
                    read.unread += 1;
                    continue;
                }
            };
            bytes += text.len();
            if bytes > limits.bytes {
                read.cut = Some(format!("only {} MB of them read", limits.bytes >> 20));
                continue;
            }
            let is_kustomizes = ["kustomization.yaml", "kustomization.yml"]
                .iter()
                .any(|its| name.eq_ignore_ascii_case(its));
            read.take(path, &text, is_kustomizes);
        }
        read
    }

    /// The objects they name.
    pub fn objects(&self) -> impl Iterator<Item = &Named> {
        self.objects.keys()
    }

    /// The files that name `object`.
    pub fn files_of(&self, object: &Named) -> &[String] {
        self.objects.get(object).map_or(&[], Vec::as_slice)
    }

    /// The files that name `object`, which says its namespace: those that say none too, where
    /// the checkout goes to that one. Kustomize or Argo CD gives it to them.
    pub fn naming(&self, object: &Named, home: &str) -> Vec<&str> {
        let is_home = object.namespace.as_deref() == Some(home);
        let bare = Named { namespace: None, ..object.clone() };
        let bare = if is_home { self.files_of(&bare) } else { &[] };
        let mut files: Vec<&str> =
            bare.iter().chain(self.files_of(object)).map(|it| &**it).collect();
        files.sort_unstable();
        files.dedup();
        files
    }

    /// The folder, from the checkout's top, of the chart that installs `release`: the one that
    /// is called so, else the only one there is.
    pub fn chart_of(&self, release: &str) -> Option<&str> {
        let named = self.charts.iter().find(|it| it.0 == release);
        let only = self.charts.first().filter(|_| self.charts.len() == 1);
        named.or(only).map(|it| &*it.1)
    }

    /// Whether a folder is called `name` in which there is what is to be deployed.
    pub(crate) fn has_folder(&self, name: &str) -> bool {
        self.folders.contains(name)
    }

    /// `412 manifests compared`.
    pub fn compared(&self) -> String {
        match (self.files, self.documents) {
            (0, _) => "no manifest in this checkout".into(),
            (_, 1) => "1 manifest compared".into(),
            (_, count) => format!("{count} manifests compared"),
        }
    }

    /// What they say of where the checkout goes: something to offer a person, who is asked.
    pub fn guess(&self) -> Guess {
        // What a kustomization says holds for all that is under it.
        let named = self.objects().filter_map(|it| it.namespace.clone());
        let namespaces = if self.placed.is_empty() { named.collect() } else { self.placed.clone() };
        let release = self.charts.first().filter(|_| self.charts.len() == 1);
        let release = release.map(|it| it.0.clone());
        // One that only some of them have would hide the others.
        let part_of = self.parts_of.iter().find(|it| *it.1 == self.bindable);
        let selector = match (part_of, &release) {
            (Some((name, _)), _) => Some(format!("app.kubernetes.io/part-of={name}")),
            (None, Some(release)) => Some(format!("app.kubernetes.io/instance={release}")),
            (None, None) => None,
        };
        let of = |it: &Named| binding::workload(&Kind::of(&it.group, &it.kind), &it.name);
        let workloads: BTreeSet<String> = self.objects().filter_map(of).collect();
        let counts = [
            (self.charts.len(), "chart", "charts"),
            (self.placed.len(), "kustomization's namespace", "kustomizations' namespaces"),
            (self.documents, "manifest", "manifests"),
        ];
        let said = counts.into_iter().filter(|it| it.0 > 0);
        let said = said
            .map(|(count, one, many)| format!("{count} {}", if count == 1 { one } else { many }));
        Guess {
            namespaces: namespaces.into_iter().collect(),
            release,
            selector,
            workloads: workloads.into_iter().collect(),
            from: said.collect::<Vec<_>>().join(", "),
        }
    }

    /// What wasn't compared, a sentence's part each: `37 Helm templates not rendered`.
    pub fn unread(&self) -> Vec<String> {
        let counts = [
            (self.templates, "Helm template", "Helm templates", "not rendered"),
            (
                self.renamed,
                "kustomization",
                "kustomizations",
                "whose namePrefix or nameSuffix isn't applied",
            ),
            (self.passed_over, "file", "files", "under test or example folders passed over"),
            (self.links, "link", "links", "not followed"),
            (self.unread, "file", "files", "not read as YAML"),
        ];
        let said = counts.into_iter().filter(|(count, ..)| *count > 0);
        let said = said.map(|(count, one, many, what)| {
            format!("{count} {} {what}", if count == 1 { one } else { many })
        });
        said.chain(self.cut.clone()).collect()
    }

    fn take(&mut self, path: &str, text: &str, is_kustomizes: bool) {
        // Read first: a template in a quoted text, an alert's words say, is YAML.
        let Ok(documents) = documents(text) else {
            let count = if has_template(text) { &mut self.templates } else { &mut self.unread };
            *count += 1;
            return;
        };
        self.templates += usize::from(documents.iter().any(|it| it.is_template));
        for document in documents.into_iter().filter(|it| !it.is_template) {
            if path.rsplit('/').next() == Some("Chart.yaml") {
                let folder = path.rsplit_once('/').map_or("", |it| it.0);
                let title = document.title.filter(|it| is_label(it));
                self.charts.extend(title.map(|it| (it, folder.to_owned())));
                continue;
            }
            let of_kustomize = |version: &str| version.starts_with("kustomize.config.k8s.io/");
            if is_kustomizes || document.version.as_deref().is_some_and(of_kustomize) {
                self.renamed += usize::from(document.renames);
                self.placed.extend(document.place.filter(|it| is_label(it)));
                continue;
            }
            let part_of = document.part_of.clone().filter(|it| is_label(it));
            let Some(object) = document.object() else { continue };
            if binding::workload(&Kind::of(&object.group, &object.kind), &object.name).is_some() {
                self.bindable += 1;
                part_of.into_iter().for_each(|it| *self.parts_of.entry(it).or_default() += 1);
            }
            self.documents += 1;
            let files = self.objects.entry(object).or_default();
            if files.last().is_none_or(|last| last != path) {
                files.push(path.into());
            }
        }
    }
}

/// What the files of a checkout say of where it goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guess {
    pub namespaces: Vec<String>,
    /// The name of the only chart there is.
    pub release: Option<String>,
    pub selector: Option<String>,
    /// As a [`Binding`](crate::binding::Binding) has them.
    pub workloads: Vec<String>,
    /// `1 chart, 2 manifests`; empty where nothing was found.
    pub from: String,
}

enum Unread {
    Link,
    /// It is gone, too long, or no file.
    No,
}

/// The folders of a checkout, and which of them are links.
struct Folders<'a> {
    root: &'a Path,
    are_real: HashMap<PathBuf, bool>,
}

impl Folders<'_> {
    fn open(&mut self, path: &str, longest: usize) -> Result<String, Unread> {
        let is_plain = |part: &str| {
            let mut parts = Path::new(part).components();
            matches!(parts.next(), Some(std::path::Component::Normal(it)) if it == part)
                && parts.next().is_none()
        };
        if !path.split('/').all(is_plain) {
            return Err(Unread::No);
        }
        let mut at = self.root.to_owned();
        for part in path.split('/') {
            let is_real = *self.are_real.entry(at.clone()).or_insert_with(|| {
                // The checkout's own folder may be reached by one.
                at == self.root || !fs::symlink_metadata(&at).is_ok_and(|it| it.is_symlink())
            });
            if !is_real {
                return Err(Unread::Link);
            }
            at.push(part);
        }
        let facts = fs::symlink_metadata(&at).map_err(|_| Unread::No)?;
        if facts.is_symlink() {
            return Err(Unread::Link);
        }
        // Nothing but a file: a pipe would never end.
        if !facts.is_file() || facts.len() > longest as u64 {
            return Err(Unread::No);
        }
        let mut bytes = Vec::with_capacity(facts.len() as usize);
        let file = fs::File::open(&at).map_err(|_| Unread::No)?;
        file.take(longest as u64 + 1).read_to_end(&mut bytes).map_err(|_| Unread::No)?;
        if bytes.len() > longest {
            return Err(Unread::No);
        }
        String::from_utf8(bytes).map_err(|_| Unread::No)
    }
}

/// What a document says of the object it is.
#[derive(Debug, Default, PartialEq, Eq)]
struct Document {
    version: Option<String>,
    kind: Option<String>,
    name: Option<String>,
    namespace: Option<String>,
    /// A chart's name, and where a kustomization puts what it makes.
    title: Option<String>,
    place: Option<String>,
    /// `app.kubernetes.io/part-of`.
    part_of: Option<String>,
    /// A kustomization that gives its objects other names.
    renames: bool,
    /// One of these is a template's: what it names is known once it is rendered.
    is_template: bool,
}

impl Document {
    fn object(self) -> Option<Named> {
        let (version, kind, name) = (self.version?, self.kind?, self.name?);
        let group = version.split_once('/').map_or("", |(group, _)| group);
        let is_one = kind != "List"
            && is_kind(&kind)
            && is_name(&name)
            && (group.is_empty() || is_name(group))
            && self.namespace.as_deref().is_none_or(is_label);
        let group = group.into();
        is_one.then_some(Named { group, kind, namespace: self.namespace, name })
    }
}

/// Every document of `text`; an error where not all of it is YAML.
fn documents(text: &str) -> Result<Vec<Document>, ScanError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut events = Events(Parser::new_from_str(text));
    let mut documents = Vec::new();
    loop {
        match events.next()? {
            Event::StreamEnd => return Ok(documents),
            Event::DocumentStart(_) => {
                let root = events.next()?;
                documents.push(events.document(root)?);
            }
            _ => {}
        }
    }
}

/// The `resources` and `components` of a kustomization. `None` for what is no YAML.
pub(crate) fn named_by_kustomization(text: &str) -> Option<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut events = Events(Parser::new_from_str(text));
    loop {
        match events.next().ok()? {
            Event::DocumentStart(_) => break,
            Event::StreamEnd => return Some(Vec::new()),
            _ => {}
        }
    }
    let mut names = Vec::new();
    let root = events.next().ok()?;
    let read = events.fields(root, |events, key, value| {
        let is_list = matches!(value, Event::SequenceStart(..));
        if !is_list || !matches!(key, "resources" | "components") {
            return events.value(value).map(drop);
        }
        loop {
            match events.next()? {
                Event::SequenceEnd | Event::StreamEnd => return Ok(()),
                name => names.extend(events.value(name)?.text(&mut false)),
            }
        }
    });
    read.ok().map(|_| names)
}

/// A value as far as it is of interest.
enum Value {
    Text(String),
    Template,
    Other,
}

impl Value {
    fn text(self, is_template: &mut bool) -> Option<String> {
        *is_template |= matches!(self, Self::Template);
        if let Self::Text(text) = self { Some(text) } else { None }
    }
}

/// A file's YAML as it goes by. What isn't asked for is passed over, however deep it
/// is.
struct Events<'a>(Parser<'a, StrInput<'a>>);

impl<'a> Events<'a> {
    fn next(&mut self) -> Result<Event<'a>, ScanError> {
        Ok(self.0.next_event().transpose()?.map_or(Event::StreamEnd, |(event, _)| event))
    }

    fn document(&mut self, root: Event<'a>) -> Result<Document, ScanError> {
        let mut document = Document::default();
        let is_template = self.fields(root, |events, key, value| {
            let is_template = &mut document.is_template;
            match key {
                "apiVersion" => document.version = events.value(value)?.text(is_template),
                "kind" => document.kind = events.value(value)?.text(is_template),
                "name" => document.title = events.value(value)?.text(is_template),
                "namespace" => document.place = events.value(value)?.text(is_template),
                "namePrefix" | "nameSuffix" => {
                    document.renames |=
                        events.value(value)?.text(is_template).is_some_and(|it| !it.is_empty());
                }
                "metadata" => {
                    let (name, namespace) = (&mut document.name, &mut document.namespace);
                    let part_of = &mut document.part_of;
                    let is_whole = events.fields(value, |events, key, value| {
                        match key {
                            "name" => *name = events.value(value)?.text(is_template),
                            "namespace" => *namespace = events.value(value)?.text(is_template),
                            "labels" => {
                                // One that a template writes says nothing here, and leaves
                                // the object's name what it is.
                                events.fields(value, |events, key, value| {
                                    let text = events.value(value)?.text(&mut false);
                                    if key == "app.kubernetes.io/part-of" {
                                        *part_of = text;
                                    }
                                    Ok(())
                                })?;
                            }
                            _ => drop(events.value(value)?),
                        }
                        Ok(())
                    })?;
                    *is_template |= is_whole;
                }
                _ => drop(events.value(value)?),
            }
            Ok(())
        })?;
        document.is_template |= is_template;
        Ok(document)
    }

    /// Hands `read` each key of a mapping and what its value begins with, all of which
    /// it has to take. Whether what is there is a template instead: `{{ … }}`, to YAML
    /// a mapping whose first key is a mapping.
    fn fields(
        &mut self,
        event: Event<'a>,
        mut read: impl FnMut(&mut Self, &str, Event<'a>) -> Result<(), ScanError>,
    ) -> Result<bool, ScanError> {
        if !matches!(event, Event::MappingStart(..)) {
            return Ok(matches!(self.value(event)?, Value::Template));
        }
        let (mut is_first, mut is_template) = (true, false);
        loop {
            let key = match self.next()? {
                Event::MappingEnd | Event::StreamEnd => return Ok(is_template),
                Event::Scalar(key, ..) => Some(key),
                other => {
                    is_template |= is_first && matches!(other, Event::MappingStart(..));
                    self.value(other)?;
                    None
                }
            };
            is_first = false;
            let value = self.next()?;
            match key {
                Some(key) => read(self, &key, value)?,
                None => drop(self.value(value)?),
            }
        }
    }

    /// Takes all that begins with `event`.
    fn value(&mut self, event: Event<'a>) -> Result<Value, ScanError> {
        if let Event::Scalar(text, style, ..) = event {
            let is_nothing = text.is_empty() || style == ScalarStyle::Plain && is_null(&text);
            return Ok(match text {
                text if has_template(&text) => Value::Template,
                _ if is_nothing => Value::Other,
                text => Value::Text(Cow::into_owned(text)),
            });
        }
        let is_mapping = |event: &Event| matches!(event, Event::MappingStart(..));
        let mut event = event;
        // `{{`.
        let (mut is_first, mut is_template) = (is_mapping(&event), false);
        let mut depth = 0;
        loop {
            match event {
                Event::MappingStart(..) | Event::SequenceStart(..) => depth += 1,
                Event::MappingEnd | Event::SequenceEnd => depth -= 1,
                Event::StreamEnd => break,
                _ => {}
            }
            if depth <= 0 {
                break;
            }
            event = self.next()?;
            is_template |= std::mem::take(&mut is_first) && is_mapping(&event);
        }
        Ok(if is_template { Value::Template } else { Value::Other })
    }
}

/// Whether a Helm template's braces are in it. Those with a `$` right before them are a
/// GitHub workflow's.
fn has_template(text: &str) -> bool {
    let text = text.as_bytes();
    let mut pairs = text.windows(2).enumerate().filter(|(_, pair)| pair == b"{{");
    pairs.any(|(at, _)| at == 0 || text[at - 1] != b'$')
}

fn is_null(text: &str) -> bool {
    matches!(text, "~" | "null" | "Null" | "NULL")
}

#[cfg(test)]
mod tests;
