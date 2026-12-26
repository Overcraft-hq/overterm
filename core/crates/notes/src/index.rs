//! What the vault says, read once and kept: every note's links, tags,
//! headings and tasks, so that backlinks, the tags and the tasks are looked
//! up, not read.
//!
//! The disk is read into an [`Update`] on a thread of its own, and the
//! [`Index`] takes it in moments wherever it lives:
//!
//! ```no_run
//! # use overterm_notes::{index::{Index, Update}, vault::Vault};
//! # let vault = Vault::new("/notes");
//! let mut index = Index::default();
//! index.take(Update::all(&vault, &index.known()));
//! // A watcher says that Plan.md changed:
//! index.take(Update::of(&vault, &["Plan.md"], &index.known()));
//! ```
//!
//! A change costs what the changed notes hold, and what names them; not what
//! the vault does.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::canvas;
use crate::links::Resolver;
use crate::names::{self, Order};
use crate::parser::{self, Link, Note, Task};
use crate::vault::{self, Facts, Item, Kind, Vault};

#[derive(Debug, Clone, Default)]
pub struct Index {
    files: HashMap<Arc<str>, Facts>,
    resolver: Arc<Resolver>,
    /// Notes, drawings kept in Markdown, and canvases.
    sources: HashMap<Arc<str>, Arc<Source>>,
    /// Which file each of a source's links is; None for one not written yet.
    targets: HashMap<Arc<str>, Vec<Option<Arc<str>>>>,
    /// Who links to a file.
    incoming: HashMap<Arc<str>, BTreeSet<Arc<str>>>,
    /// Who has a link that a file of this name could answer.
    waiting: HashMap<String, HashSet<Arc<str>>>,
    /// The notes, in the Finder's order.
    notes: Vec<Arc<str>>,
}

/// What a note or a canvas says. Of a canvas only its links are known.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub note: Note,
    /// The first of a canvas's links are its cards, whose paths are from the
    /// vault's folder.
    cards: usize,
    is_canvas: bool,
}

/// A link into a file, from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlink<'a> {
    pub source: &'a str,
    pub link: &'a Link,
}

/// Where a note's own links go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outgoing<'a> {
    /// The notes they reach, each once, in the order written.
    pub written: Vec<&'a str>,
    /// The names they give that no note has yet.
    pub unwritten: Vec<&'a str>,
}

/// What of the files is known, for reading only what changed.
#[derive(Debug, Clone, Default)]
pub struct Known(HashMap<Arc<str>, Facts>);

/// What was found on the disk. Made off the interface's thread.
#[derive(Debug, Default)]
pub struct Update {
    found: Vec<(Arc<str>, Facts, Reading)>,
    /// What isn't found is gone: all else, or only what is in these places.
    is_whole: bool,
    places: Vec<String>,
}

#[derive(Debug)]
enum Reading {
    /// As it was: not read again.
    Same,
    /// Nothing links from it.
    Nothing,
    Read(Arc<Source>),
}

impl Update {
    /// The whole vault, of which only the notes that changed are read.
    pub fn all(vault: &Vault, known: &Known) -> Self {
        Self::of_tree(vault, &vault.tree().root, known)
    }

    /// The same of a tree that was walked already, for a panel.
    pub fn of_tree(vault: &Vault, root: &Item, known: &Known) -> Self {
        Self { found: read(vault, &root.files(), known), is_whole: true, places: Vec::new() }
    }

    /// What is at `places` now: files and folders that a watcher told of,
    /// whether they came, changed or went.
    pub fn of<T: AsRef<str>>(vault: &Vault, places: &[T], known: &Known) -> Self {
        let items: Vec<Item> =
            places.iter().filter_map(|place| vault.item(place.as_ref())).collect();
        let files: Vec<&Item> = items.iter().flat_map(Item::files).collect();
        Self {
            found: read(vault, &files, known),
            is_whole: false,
            places: places.iter().map(|place| place.as_ref().to_owned()).collect(),
        }
    }
}

/// Reads what isn't known, on several threads: a first index is mostly
/// waiting for the disk and reading Markdown.
fn read(vault: &Vault, files: &[&Item], known: &Known) -> Vec<(Arc<str>, Facts, Reading)> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(item) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((Arc::from(&*item.path), item.facts, reading(vault, item, known)));
        }
        done
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8);
    if files.len() < 32 || threads < 2 {
        return work();
    }
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let done = running
            .into_iter()
            .map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        done.flatten().collect()
    })
}

fn reading(vault: &Vault, item: &Item, known: &Known) -> Reading {
    let is_canvas = item.kind == Kind::Canvas;
    if !is_canvas && !Kind::is_markdown(&item.path) {
        return Reading::Nothing;
    }
    let before = known.0.get(&*item.path);
    // One the system put away still says what it said when it was here.
    if before.is_some_and(|before| *before == item.facts || item.facts.is_away) {
        return Reading::Same;
    }
    let is_too_big = is_canvas && item.facts.size.is_some_and(|size| size > canvas::MAX_BYTES);
    let text = if item.facts.is_away || is_too_big {
        None
    } else {
        vault.place(&item.path).ok().and_then(|place| vault::text_of(&place).ok().flatten())
    };
    match text {
        Some(text) if is_canvas => {
            Source::canvas(&text).map_or(Reading::Nothing, |canvas| Reading::Read(Arc::new(canvas)))
        }
        None if is_canvas => Reading::Nothing,
        // A note that can't be read is known by its name.
        text => Reading::Read(Arc::new(Source::note(&text.unwrap_or_default()))),
    }
}

impl Source {
    fn note(text: &str) -> Self {
        let mut note = parser::parse(text);
        // Only of use beside the text.
        note.code = Vec::new();
        note.links.shrink_to_fit();
        note.tasks.shrink_to_fit();
        note.headings.shrink_to_fit();
        note.tags.shrink_to_fit();
        Self { note, cards: 0, is_canvas: false }
    }

    fn canvas(text: &str) -> Option<Self> {
        let (links, cards) = canvas::links_of(text)?;
        Some(Self { note: Note { links, ..Note::default() }, cards, is_canvas: true })
    }
}

impl Index {
    /// Takes what was read; true when anything here changed by it.
    pub fn take(&mut self, update: Update) -> bool {
        let mut is_changed = false;
        let gone: Vec<Arc<str>> = {
            let found: HashSet<&str> = update.found.iter().map(|(path, ..)| &**path).collect();
            let is_looked_at = |path: &str| {
                update.is_whole || update.places.iter().any(|place| names::is_within(path, place))
            };
            let known = self.files.keys();
            known.filter(|path| !found.contains(&***path) && is_looked_at(path)).cloned().collect()
        };
        for path in gone {
            is_changed |= self.remove(&path);
        }
        let mut notes = Vec::new();
        for (path, facts, reading) in update.found {
            let before = self.files.insert(path.clone(), facts);
            is_changed |= before != Some(facts);
            if before.is_none() {
                Arc::make_mut(&mut self.resolver).add(path.clone());
                // Links written before their file was.
                self.look_again(&path);
            }
            match reading {
                Reading::Same => {}
                Reading::Nothing => self.forget(&path),
                Reading::Read(source) => {
                    self.forget(&path);
                    if !source.is_canvas {
                        notes.push(path.clone());
                    }
                    self.remember(path, source);
                }
            }
        }
        self.list(notes);
        is_changed
    }

    /// What a note says now, from an editor's own text or a test's.
    pub fn set(&mut self, path: &str, text: &str, facts: Facts) {
        let is_canvas = Kind::of(path) == Kind::Canvas;
        let reading = if !is_canvas {
            Reading::Read(Arc::new(Source::note(text)))
        } else if let Some(canvas) = Source::canvas(text) {
            Reading::Read(Arc::new(canvas))
        } else {
            Reading::Nothing
        };
        let found = vec![(Arc::from(path), facts, reading)];
        self.take(Update { found, ..Update::default() });
    }

    /// A file that only has a name: a picture, a PDF.
    pub fn set_file(&mut self, path: &str, facts: Facts) {
        let found = vec![(Arc::from(path), facts, Reading::Nothing)];
        self.take(Update { found, ..Update::default() });
    }

    /// False when there was no such file.
    pub fn remove(&mut self, path: &str) -> bool {
        let Some((path, _)) = self.files.remove_entry(path) else { return false };
        self.forget(&path);
        Arc::make_mut(&mut self.resolver).remove(&path);
        self.look_again(&path);
        true
    }

    /// Everything's dates and sizes, to read only what changed since.
    pub fn known(&self) -> Known {
        Known(self.files.clone())
    }

    fn remember(&mut self, path: Arc<str>, source: Arc<Source>) {
        for link in &source.note.links {
            for name in names_wanted(&link.target) {
                self.waiting.entry(name).or_default().insert(path.clone());
            }
        }
        self.sources.insert(path.clone(), source);
        self.point(&path);
    }

    /// The links from `path`, taken back.
    fn forget(&mut self, path: &str) {
        let Some((path, source)) = self.sources.remove_entry(path) else { return };
        for name in source.note.links.iter().flat_map(|link| names_wanted(&link.target)) {
            if let Some(waiting) = self.waiting.get_mut(&name) {
                waiting.remove(&path);
                if waiting.is_empty() {
                    self.waiting.remove(&name);
                }
            }
        }
        self.unpoint(&path);
        if !source.is_canvas
            && let Ok(at) = self.place_in_notes(&path)
        {
            self.notes.remove(at);
        }
    }

    /// `path` came or went: who names it may mean another file now.
    fn look_again(&mut self, path: &str) {
        let sources: Vec<Arc<str>> = self.waiting(path).cloned().collect();
        for source in sources {
            self.unpoint(&source);
            self.point(&source);
        }
    }

    fn waiting(&self, path: &str) -> impl Iterator<Item = &Arc<str>> {
        let name = names::key(names::without_md(names::name(path)));
        self.waiting.get(&name).into_iter().flatten()
    }

    /// Who has a link of `path`'s name, whether it means it or not.
    pub(crate) fn naming(&self, path: &str) -> impl Iterator<Item = &str> {
        self.waiting(path).map(|source| &**source)
    }

    fn point(&mut self, path: &Arc<str>) {
        let Some(source) = self.sources.get(path) else { return };
        let targets: Vec<Option<Arc<str>>> = source
            .note
            .links
            .iter()
            .enumerate()
            .map(|(at, link)| {
                let from = if at < source.cards { "" } else { path };
                self.resolver.resolve(&link.target, from).cloned()
            })
            .collect();
        for target in targets.iter().flatten() {
            self.incoming.entry(target.clone()).or_default().insert(path.clone());
        }
        if !targets.is_empty() {
            self.targets.insert(path.clone(), targets);
        }
    }

    fn unpoint(&mut self, path: &str) {
        for target in self.targets.remove(path).into_iter().flatten().flatten() {
            if let Some(sources) = self.incoming.get_mut(&target) {
                sources.remove(path);
                if sources.is_empty() {
                    self.incoming.remove(&target);
                }
            }
        }
    }

    /// Puts notes in their places in the list.
    fn list(&mut self, mut notes: Vec<Arc<str>>) {
        if notes.len() > 8 {
            self.notes.append(&mut notes);
            names::sort_paths(&mut self.notes);
            return;
        }
        for note in notes {
            if let Err(at) = self.place_in_notes(&note) {
                self.notes.insert(at, note);
            }
        }
    }

    fn place_in_notes(&self, path: &str) -> Result<usize, usize> {
        let order = Order::of(path);
        self.notes.binary_search_by(|note| Order::of(note).cmp(&order))
    }

    // Looking up

    /// The notes' paths, in the Finder's order.
    pub fn notes(&self) -> impl ExactSizeIterator<Item = &str> {
        self.notes.iter().map(|path| &**path)
    }

    /// What a note says; None for a canvas and for what isn't a note.
    pub fn note(&self, path: &str) -> Option<&Note> {
        let source = self.sources.get(path)?;
        (!source.is_canvas).then_some(&source.note)
    }

    /// Every file of the vault, notes too, in no order.
    pub fn files(&self) -> impl ExactSizeIterator<Item = (&str, &Facts)> {
        self.files.iter().map(|(path, facts)| (&**path, facts))
    }

    pub fn facts(&self, path: &str) -> Option<&Facts> {
        self.files.get(path)
    }

    /// To keep, too: it stays as it is when the index changes.
    pub fn resolver(&self) -> &Arc<Resolver> {
        &self.resolver
    }

    /// The links of a note or a canvas, each with the file it means.
    pub fn links(&self, path: &str) -> impl Iterator<Item = (&Link, Option<&str>)> {
        let links = self.sources.get(path).map(|source| &*source.note.links).unwrap_or_default();
        let targets = self.targets.get(path).map(Vec::as_slice).unwrap_or_default();
        links.iter().zip(targets.iter().map(Option::as_deref))
    }

    /// Notes and canvases that have links, in no order.
    pub fn sources(&self) -> impl Iterator<Item = &str> {
        self.targets.keys().map(|path| &**path)
    }

    /// Every link into `path` from another file, by the files' names, then
    /// their places.
    pub fn backlinks(&self, path: &str) -> Vec<Backlink<'_>> {
        let sources = self.incoming.get(path).into_iter().flatten();
        let links = sources.filter(|source| ***source != *path).flat_map(|source| {
            let links = self.links(source).filter(|(_, target)| *target == Some(path));
            links.map(|(link, _)| Backlink { source, link })
        });
        links.collect()
    }

    /// The files that link to `path`, itself left out.
    pub fn linking(&self, path: &str) -> impl Iterator<Item = &str> {
        let sources = self.incoming.get(path).into_iter().flatten();
        sources.map(|source| &**source).filter(move |source| *source != path)
    }

    /// Links to notes not written yet, by what they name.
    pub fn unresolved(&self) -> BTreeMap<&str, Vec<Backlink<'_>>> {
        let mut unresolved: BTreeMap<&str, Vec<Backlink<'_>>> = BTreeMap::new();
        for source in self.sources() {
            let cards = self.sources.get(source).map_or(0, |source| source.cards);
            for (link, _) in self.links(source).skip(cards).filter(|(_, target)| target.is_none()) {
                unresolved.entry(&link.target).or_default().push(Backlink { source, link });
            }
        }
        for links in unresolved.values_mut() {
            links.sort_by_key(|it| (it.source, it.link.range.start));
        }
        unresolved
    }

    /// Where a note's own links go. Left out are itself, files that aren't
    /// notes, and names with another ending than a note's: none of them is a
    /// note to write.
    pub fn outgoing(&self, path: &str) -> Outgoing<'_> {
        let mut outgoing = Outgoing::default();
        let mut seen = HashSet::new();
        for (link, target) in self.links(path).filter(|(link, _)| !link.target.is_empty()) {
            if let Some(target) = target {
                if *target != *path && self.note(target).is_some() && seen.insert(target.to_owned())
                {
                    outgoing.written.push(target);
                }
            } else if matches!(&*names::extension(&link.target), "" | "md")
                && seen.insert(names::key(&link.target))
            {
                outgoing.unwritten.push(&link.target);
            }
        }
        outgoing
    }

    /// Every tag with how many notes have it, or one under it, as Obsidian's
    /// tag pane counts them. Of a tag's spellings the first in the notes'
    /// order is given.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for note in self.notes().filter_map(|path| self.note(path)) {
            let mut seen = HashSet::new();
            for tag in note.all_tags() {
                let ends = tag.match_indices('/').map(|(at, _)| at).chain([tag.len()]);
                for name in ends.map(|end| &tag[..end]).filter(|name| !name.is_empty()) {
                    let key = names::key(name);
                    if seen.insert(key.clone()) {
                        counts.entry(key).or_insert_with(|| (name.to_owned(), 0)).1 += 1;
                    }
                }
            }
        }
        counts.into_values().collect()
    }

    /// The notes that have `tag`, or one under it.
    pub fn tagged(&self, tag: &str) -> Vec<&str> {
        let wanted = names::key(tag.trim_start_matches('#'));
        let has = |note: &Note| {
            note.tags.iter().any(|tag| names::is_within(&names::key(&tag.name), &wanted))
        };
        self.notes().filter(|path| self.note(path).is_some_and(has)).collect()
    }

    /// Every property's name, with how many notes have it.
    pub fn property_names(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for note in self.sources.values() {
            for (name, _) in &note.note.properties {
                *counts.entry(&**name).or_default() += 1;
            }
        }
        counts
    }

    pub fn tasks(&self) -> impl Iterator<Item = (&str, &Task)> {
        self.notes().flat_map(|path| {
            self.note(path)
                .into_iter()
                .flat_map(move |note| note.tasks.iter().map(move |it| (path, it)))
        })
    }

    /// Notes with `query` in their name, an alias or their path, case and
    /// accents aside. Names that begin with it come first.
    pub fn find(&self, query: &str, most: usize) -> Vec<&str> {
        let query = names::plain(query.trim());
        if query.is_empty() {
            return self.notes().take(most).collect();
        }
        let mut ranked: [Vec<&str>; 4] = Default::default();
        for path in self.notes() {
            let plain = names::plain(names::without_md(path));
            let name = names::name(&plain);
            let has_alias = || {
                let aliases = self.note(path).map(|note| &*note.aliases).unwrap_or_default();
                aliases.iter().any(|alias| names::plain(alias).contains(&query))
            };
            let rank = if name.starts_with(&query) {
                0
            } else if name.contains(&query) {
                1
            } else if has_alias() {
                2
            } else if names::plain(path).contains(&query) {
                3
            } else {
                continue;
            };
            ranked[rank].push(path);
        }
        ranked.into_iter().flatten().take(most).collect()
    }

    /// What moving a note or a folder to the trash breaks: the notes that go,
    /// and those left that link to them.
    pub fn trashed(&self, path: &str) -> (Vec<&str>, Vec<&str>) {
        let going: Vec<&str> = self.notes().filter(|note| names::is_within(note, path)).collect();
        let linking: BTreeSet<&str> = going.iter().flat_map(|note| self.linking(note)).collect();
        let mut linking: Vec<&str> =
            linking.into_iter().filter(|source| !names::is_within(source, path)).collect();
        names::sort_paths(&mut linking);
        (going, linking)
    }

    /// That as a question's sentence, naming up to `most`; None when nothing
    /// links there and a folder holds no note.
    pub fn trash_warning(&self, path: &str, most: usize) -> Option<String> {
        let is_folder = !self.files.contains_key(path);
        let (going, linking) = self.trashed(path);
        let mut said = Vec::new();
        if is_folder && !going.is_empty() {
            said.push(format!("It holds {}.", count(going.len(), "note")));
        }
        if !linking.is_empty() {
            let mut names: Vec<String> =
                linking.iter().take(most).map(|it| format!("“{}”", vault::title(it))).collect();
            if linking.len() > most {
                names.push(format!("{} more", linking.len() - most));
            }
            said.push(format!(
                "{} {} {} — {} — and those links will break.",
                count(linking.len(), "note"),
                if linking.len() == 1 { "links" } else { "link" },
                if is_folder { "into it" } else { "to it" },
                joined(&names),
            ));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// The names a file may have to answer `target`: with and without `.md`.
fn names_wanted(target: &str) -> impl Iterator<Item = String> {
    let name = names::key(names::name(target.trim()));
    let short = names::without(&name, ".md").map(str::to_owned);
    [Some(name).filter(|name| !name.is_empty()), short].into_iter().flatten()
}

fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

/// "A", "A and B", "A, B and C".
pub(crate) fn joined(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
