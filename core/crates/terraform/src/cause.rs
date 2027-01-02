//! Why a plan replaces or destroys something, down to the line that says it: what can't be
//! changed in place, what that reads, and where in the root's files the value is written.
//! With what a branch has changed it says which of those lines it was.
//!
//! ```text
//! ± aws_db_instance.acme   replace (delete, then create)
//!     ← engine                     what can't be changed in place
//!     ← var.engine                 what it reads
//!     ← envs/prod/prod.tfvars:7    changed in this branch
//! ```
//!
//! **Only names and places are kept**, never a value. A value that has to be worked out isn't
//! followed: the line where that is done is the last one.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;

use crate::hcl::{Body, Expression};
use crate::plan::{Action, Plan, ResourceChange};
use crate::roots::is_terraforms;
use crate::said::escaped;
use crate::value::Path;

/// A line of a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    /// From the checkout's top.
    pub file: String,
    /// From 1.
    pub line: usize,
}

/// `envs/prod/prod.tfvars:7`.
impl fmt::Display for Place {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "{}:{}", escaped(&self.file), self.line)
    }
}

/// Where a resource, a data source or a module's call is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub place: Place,
    /// Its last line.
    pub last: usize,
}

/// Where a value is written.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Written {
    place: Place,
    /// Whose value it is, where there is nothing but a name.
    of: Option<Name>,
}

/// `var.name` or `local.name` in the module at this address, the root's own `None`. One of a
/// module and one of the root may have the same name and nothing else in common.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    module: Option<String>,
    name: String,
}

impl Name {
    /// `None` for what is no variable and no local: another resource's attribute.
    fn of(module: Option<&str>, reference: &str) -> Option<Self> {
        let mut words = reference.split(['.', '[']);
        let kind = words.next().filter(|kind| matches!(*kind, "var" | "local"))?;
        let name = words.next().filter(|name| !name.is_empty())?;
        Some(Self { module: module.map(str::to_owned), name: format!("{kind}.{name}") })
    }
}

/// Where a root's variables and locals get their values, and where its blocks are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    /// Counts for more than a default.
    set: BTreeMap<Name, Written>,
    defaults: BTreeMap<Name, Written>,
    blocks: BTreeMap<String, Block>,
}

impl Sources {
    /// `config` are the root's own files, `values` those that set its variables, in the order
    /// in which terraform takes them: the last one counts. Each with its path from the
    /// checkout's top and its text. What is configured as JSON has no lines here.
    pub fn read<'t>(
        config: impl IntoIterator<Item = (&'t str, &'t str)>,
        values: impl IntoIterator<Item = (&'t str, &'t str)>,
    ) -> Self {
        let mut sources = Self::default();
        sources.add(None, config);
        for (file, text) in values {
            let lines = Lines::of(text);
            let mut set = |name: &str, at: usize| {
                let name = Name { module: None, name: format!("var.{name}") };
                let place = Place { file: file.to_owned(), line: lines.at(at) };
                sources.set.insert(name, Written { place, of: None });
            };
            if is_json(file) {
                fields(text).into_iter().for_each(|(name, at)| set(name, at));
                continue;
            }
            let body = Body::read(text);
            for ((name, _), at) in body.attributes.iter().zip(&body.places) {
                set(name, *at);
            }
        }
        sources
    }

    /// The files of the module at `module`, its address without keys: `module.net.module.a`.
    pub fn add_module<'t>(
        &mut self,
        module: &str,
        config: impl IntoIterator<Item = (&'t str, &'t str)>,
    ) {
        self.add(Some(module), config);
    }

    fn add<'t>(
        &mut self,
        module: Option<&str>,
        config: impl IntoIterator<Item = (&'t str, &'t str)>,
    ) {
        /// What a call says of itself, and not to the module.
        const OWN: [&str; 6] =
            ["source", "version", "count", "for_each", "providers", "depends_on"];
        let inside = |address: &str| match module {
            Some(module) => format!("{module}.{address}"),
            None => address.to_owned(),
        };
        let name = |name: String| Name { module: module.map(str::to_owned), name };
        for (file, text) in config.into_iter().filter(|(file, _)| !is_json(file)) {
            let (body, lines) = (Body::read(text), Lines::of(text));
            let place = |at: usize| Place { file: file.to_owned(), line: lines.at(at) };
            let written = |body: &Body, at: usize| {
                let of = match &body.attributes[at].1 {
                    Expression::Name(reference) => Name::of(module, reference),
                    _ => None,
                };
                Written { place: place(body.places[at]), of }
            };
            for block in &body.blocks {
                let labels: Vec<&str> = block.labels.iter().map(|label| &**label).collect();
                let inner = &block.body;
                let address = match (&*block.kind, &labels[..]) {
                    ("variable", [variable]) => {
                        let default =
                            inner.attributes.iter().position(|(name, _)| name == "default");
                        let written = match default {
                            Some(at) => written(inner, at),
                            None => Written { place: place(block.place.start), of: None },
                        };
                        self.defaults.insert(name(format!("var.{variable}")), written);
                        continue;
                    }
                    ("locals", []) => {
                        for (at, (local, _)) in inner.attributes.iter().enumerate() {
                            self.set.insert(name(format!("local.{local}")), written(inner, at));
                        }
                        continue;
                    }
                    ("resource", [kind, name]) => format!("{kind}.{name}"),
                    ("data", [kind, name]) => format!("data.{kind}.{name}"),
                    ("module", [name]) => format!("module.{name}"),
                    _ => continue,
                };
                let address = inside(&address);
                if block.kind == "module" {
                    let given = inner.attributes.iter().enumerate();
                    for (at, (argument, _)) in given.filter(|(_, one)| !OWN.contains(&&*one.0)) {
                        let name = format!("var.{argument}");
                        let name = Name { module: Some(address.clone()), name };
                        self.set.insert(name, written(inner, at));
                    }
                }
                let last = lines.at(block.place.end.saturating_sub(1));
                let place = place(block.place.start);
                self.blocks.entry(address).or_insert(Block { place, last });
            }
        }
    }

    /// Where `change` is written.
    pub fn block(&self, change: &ResourceChange) -> Option<&Block> {
        self.blocks.get(&change.block)
    }

    /// Where each block begins, by its address without keys: where a `moved` or a
    /// `removed` block goes ([`crate::moved`]).
    pub fn places(&self) -> BTreeMap<String, Place> {
        let places =
            self.blocks.iter().map(|(address, block)| (address.clone(), block.place.clone()));
        places.collect()
    }

    fn written(&self, name: &Name) -> Option<&Written> {
        self.set.get(name).or_else(|| self.defaults.get(name))
    }
}

/// What an object in JSON sets, and at which byte: nothing where one of its names has
/// something escaped in it.
fn fields(text: &str) -> Vec<(&str, usize)> {
    use serde::de::IgnoredAny;
    type Fields<'t> = std::collections::HashMap<&'t str, IgnoredAny>;
    let Ok(fields) = serde_json::from_str::<Fields>(text) else { return Vec::new() };
    // Each name is a piece of the text itself.
    let at = |name: &str| name.as_ptr().addr() - text.as_ptr().addr();
    fields.into_keys().map(|name| (name, at(name))).collect()
}

fn is_json(file: &str) -> bool {
    file.ends_with(".json")
}

/// Where a text's lines begin.
struct Lines(Vec<usize>);

impl Lines {
    fn of(text: &str) -> Self {
        // As it is read, without what some editors begin a file with.
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        Self(text.match_indices('\n').map(|(at, _)| at + 1).collect())
    }

    fn at(&self, byte: usize) -> usize {
        1 + self.0.partition_point(|begins| *begins <= byte)
    }
}

/// The lines that a branch has added, by file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedLines(BTreeMap<String, Vec<RangeInclusive<usize>>>);

impl ChangedLines {
    /// What git is asked for: what is other in the root's folder than at `base`, without
    /// lines around it, whatever the person has set for their own diffs.
    pub fn arguments<'b>(base: &'b str, root: &'b str) -> Vec<&'b str> {
        let folder = if root.is_empty() { "." } else { root };
        let ours = ["-c", "core.quotePath=false", "diff", "-U0", "--no-color", "--no-ext-diff"];
        let names = ["--no-renames", "--relative", "--src-prefix=a/", "--dst-prefix=b/"];
        [&ours[..], &names, &[base, "--", folder]].concat()
    }

    /// Reads that answer. Of Terraform's files alone.
    pub fn read(diff: &str) -> Self {
        let mut found = Self::default();
        let mut file: Option<String> = None;
        // Lines of the files that are left in this part: one may look like a head.
        let mut left = 0;
        for line in diff.lines() {
            if left > 0 && line.starts_with(['+', '-']) {
                left -= 1;
                continue;
            }
            left = 0;
            if let Some(path) = line.strip_prefix("+++ ") {
                let path = unquoted(path);
                let path = path.strip_prefix("b/");
                let is_ours = |path: &&str| is_terraforms(path.rsplit('/').next().unwrap_or(path));
                file = path.filter(is_ours).map(str::to_owned);
                continue;
            }
            let Some((gone, new)) = line.strip_prefix("@@ -").and_then(part) else { continue };
            left = gone.1 + new.1;
            if let Some(file) = file.as_ref().filter(|_| new.1 > 0) {
                found.add(file, new.0..=new.0.saturating_add(new.1 - 1));
            }
        }
        found
    }

    pub fn add(&mut self, file: &str, lines: RangeInclusive<usize>) {
        self.0.entry(file.to_owned()).or_default().push(lines);
    }

    /// With those of another reading: what isn't committed yet, say.
    pub fn join(&mut self, others: Self) {
        for (file, lines) in others.0 {
            self.0.entry(file).or_default().extend(lines);
        }
    }

    pub fn has(&self, place: &Place) -> bool {
        self.0.get(&place.file).is_some_and(|all| all.iter().any(|one| one.contains(&place.line)))
    }
}

/// `3,2 +4 @@`: where each side begins, and how many lines it has.
fn part(text: &str) -> Option<((usize, usize), (usize, usize))> {
    let side = |text: &str| {
        let (begins, count) = text.split_once(',').unwrap_or((text, "1"));
        Some((begins.parse().ok()?, count.parse().ok()?))
    };
    let mut words = text.split(' ');
    Some((side(words.next()?)?, side(words.next()?.strip_prefix('+')?)?))
}

/// A path as git writes one with a quote or a backslash in it. One with a character that
/// can't be written is given as it stands, and is no file then.
fn unquoted(path: &str) -> String {
    // After one with a space in it git puts a tab.
    let path = path.strip_suffix('\t').unwrap_or(path);
    match path.strip_prefix('"').and_then(|path| path.strip_suffix('"')) {
        Some(inner) => inner.replace("\\\"", "\"").replace("\\\\", "\\"),
        None => path.to_owned(),
    }
}

/// One step of a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// What can't be changed in place.
    Attribute(Path),
    /// What the one before reads, or is: `var.engine`.
    Reads(String),
    /// Where that is written.
    Line { place: Place, is_changed: bool },
    /// Terraform's reason, where nothing forces it.
    Reason(&'static str),
}

/// `← engine ← var.engine ← prod.tfvars:7  changed in this branch`, one after the other.
pub fn said(links: &[Link]) -> String {
    links.iter().map(|link| format!("← {link}")).collect::<Vec<_>>().join(" ")
}

impl fmt::Display for Link {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Attribute(path) => write!(out, "{path}"),
            Self::Reads(name) => out.write_str(&escaped(name)),
            Self::Line { place, is_changed: false } => write!(out, "{place}"),
            Self::Line { place, is_changed: true } => {
                write!(out, "{place}  changed in this branch")
            }
            Self::Reason(why) => out.write_str(why),
        }
    }
}

/// Why each thing is replaced, destroyed or forgotten, by its place among the plan's changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chains(BTreeMap<usize, Vec<Link>>);

impl Chains {
    pub fn of(plan: &Plan, sources: &Sources, changed: &ChangedLines) -> Self {
        let chains = plan.changes.iter().enumerate().filter_map(|(at, change)| {
            let links = chain(change, plan, sources, changed);
            (!links.is_empty()).then_some((at, links))
        });
        Self(chains.collect())
    }

    /// Of the change at that place in [`Plan::changes`].
    pub fn get(&self, change: usize) -> &[Link] {
        self.0.get(&change).map_or(&[], Vec::as_slice)
    }

    /// Each as one line, by its address: for a summary and for an agent.
    pub fn by_address(&self, plan: &Plan) -> BTreeMap<String, String> {
        let address = |at: usize| plan.changes.get(at).map(|change| change.address.clone());
        self.0.iter().filter_map(|(at, links)| Some((address(*at)?, said(links)))).collect()
    }

    /// The other way round: each line that this branch has changed, and the changes that it
    /// leads to.
    pub fn from_changed_lines(&self) -> BTreeMap<&Place, Vec<usize>> {
        let mut found: BTreeMap<&Place, Vec<usize>> = BTreeMap::new();
        for (at, links) in &self.0 {
            for link in links {
                let Link::Line { place, is_changed: true } = link else { continue };
                let all = found.entry(place).or_default();
                if all.last() != Some(at) {
                    all.push(*at);
                }
            }
        }
        found
    }
}

fn chain(
    change: &ResourceChange,
    plan: &Plan,
    sources: &Sources,
    changed: &ChangedLines,
) -> Vec<Link> {
    /// Of what forces it, of what each reads, and of lines that lead to another.
    const FIRST: usize = 3;
    const HOPS: usize = 8;
    if !change.action.is_risky() || change.action == Action::Unknown {
        return Vec::new();
    }
    let module = change.module.as_deref().map(crate::address::without_keys);
    let reads = plan.references.get(&change.block);
    let mut links = Vec::new();
    for path in change.replace_paths.iter().take(FIRST) {
        links.push(Link::Attribute(path.clone()));
        let all = path.attribute().and_then(|attribute| reads?.get(attribute));
        // After `var.sizes["api"]` terraform names what that is a part of, too.
        let all = all.map(Vec::as_slice).unwrap_or_default();
        let is_part = |of: &str, one: &String| {
            one.strip_prefix(of).is_some_and(|rest| rest.starts_with(['.', '[']))
        };
        let own = all.iter().filter(|of| !all.iter().any(|one| is_part(of, one)));
        for reference in own.take(FIRST) {
            links.push(Link::Reads(reference.clone()));
            let mut name = Name::of(module.as_deref(), reference);
            for _ in 0..HOPS {
                let Some(written) = name.and_then(|name| sources.written(&name)) else { break };
                let place = written.place.clone();
                links.push(Link::Line { is_changed: changed.has(&place), place });
                name = written.of.clone();
                links.extend(name.as_ref().map(|name| Link::Reads(name.name.clone())));
            }
        }
    }
    if links.is_empty() {
        links.extend(change.reason_said().map(Link::Reason));
    }
    links
}

/// `line:prod.tfvars`, `line:prod.tfvars:7` or `line:prod.tfvars:7-9` in a filter: what is
/// caused by such a line, the file by a part of its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtLine {
    file: String,
    lines: Option<RangeInclusive<usize>>,
}

impl AtLine {
    /// What stands after `line:`. `None` without a file.
    pub fn read(text: &str) -> Option<Self> {
        let lines = |text: &str| {
            let (first, last) = text.split_once('-').unwrap_or((text, text));
            let (first, last): (usize, usize) = (first.parse().ok()?, last.parse().ok()?);
            (first <= last).then_some(first..=last)
        };
        let with_lines = text.rsplit_once(':').and_then(|(file, all)| Some((file, lines(all)?)));
        let (file, lines) = with_lines.map_or((text, None), |(file, lines)| (file, Some(lines)));
        (!file.is_empty()).then(|| Self { file: file.to_lowercase(), lines })
    }

    /// The word that a mark beside such a line puts into the filter.
    pub fn word(file: &str, lines: &RangeInclusive<usize>) -> String {
        match (lines.start(), lines.end()) {
            (first, last) if first == last => format!("line:{file}:{first}"),
            (first, last) => format!("line:{file}:{first}-{last}"),
        }
    }

    pub fn is_in(&self, links: &[Link]) -> bool {
        links.iter().any(|link| {
            let Link::Line { place, .. } = link else { return false };
            let is_there = self.lines.as_ref().is_none_or(|lines| lines.contains(&place.line));
            is_there && place.file.to_lowercase().contains(&self.file)
        })
    }
}
