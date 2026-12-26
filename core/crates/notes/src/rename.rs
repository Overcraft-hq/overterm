//! Another name or folder for a file, with the links to it kept: Obsidian's
//! "Automatically update internal links".
//!
//! Only a link that would mean something else, or nothing, is written again,
//! and of it only the target: `[[Plan]]` stays when `Plan.md` moves to
//! another folder and is still the closest of its name.
//!
//! ```no_run
//! # use overterm_notes::{index::Index, rename::Rename, vault::Vault};
//! # let (vault, index) = (Vault::new("/notes"), Index::default());
//! let rename = Rename::new(&index, "Plan.md", "Work/Roadmap.md", vault.settings().link_format);
//! // For each note that is open with edits, `rename.changes(path, its text)`;
//! // the others are written on a thread of their own:
//! let done = rename.run(&vault, &["Open.md"])?;
//! # Ok::<(), overterm_notes::vault::Problem>(())
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use overterm_text::Change;

use crate::index::Index;
use crate::links::Resolver;
use crate::obsidian::LinkFormat;
use crate::parser::{self, Link};
use crate::vault::{Problem, Vault};
use crate::{names, threads};

#[derive(Debug, Clone)]
pub struct Rename {
    from: String,
    to: String,
    moves: BTreeMap<Arc<str>, Arc<str>>,
    before: Arc<Resolver>,
    after: Resolver,
    format: LinkFormat,
    sources: Vec<Arc<str>>,
    canvases: Vec<Arc<str>>,
}

/// What a rename did to the notes that link to what moved.
#[derive(Debug, Default)]
pub struct Renamed {
    pub written: Vec<Rewritten>,
    /// The notes whose links are left broken, by where they are now, and why.
    pub failed: Vec<(String, Problem)>,
}

/// A closed note that was written again, for putting it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewritten {
    /// Where it is now.
    pub path: String,
    pub before: String,
    pub after: String,
}

impl Rename {
    /// What moving `from`, a file or a folder, to `to` asks for. Reads no
    /// file.
    pub fn new(index: &Index, from: &str, to: &str, format: LinkFormat) -> Self {
        let moved = index.files().map(|(path, _)| path).filter(|path| names::is_within(path, from));
        let moves: BTreeMap<Arc<str>, Arc<str>> = moved
            .map(|path| (path.into(), format!("{to}{}", &path[from.len()..]).into()))
            .collect();
        let before = index.resolver().clone();
        let mut after = Resolver::clone(&before);
        for path in moves.keys() {
            after.remove(path);
        }
        for path in moves.values() {
            after.add(path.clone());
        }
        let mut rename = Self {
            from: from.to_owned(),
            to: to.to_owned(),
            moves,
            before,
            after,
            format,
            sources: Vec::new(),
            canvases: Vec::new(),
        };
        // Who links to what moves, what moves itself, and who names it by the
        // name it gets.
        let mut near: BTreeSet<&str> = BTreeSet::new();
        for (old, new) in &rename.moves {
            near.extend(index.linking(old));
            near.extend(index.naming(new));
            near.insert(old);
        }
        let (mut sources, mut canvases) = (Vec::new(), Vec::new());
        for path in near {
            if index.note(path).is_some() {
                let mut links = index.links(path);
                if links.any(|(link, _)| rename.target(link, path).is_some()) {
                    sources.push(path.into());
                }
            } else if index
                .links(path)
                .any(|(_, to)| to.is_some_and(|to| rename.moves.contains_key(to)))
            {
                canvases.push(path.into());
            }
        }
        rename.sources = sources;
        rename.canvases = canvases;
        rename
    }

    /// The notes with links to write again, by where they are before it.
    pub fn sources(&self) -> impl ExactSizeIterator<Item = &str> {
        self.sources.iter().map(|path| &**path)
    }

    /// Canvases that show what moves. Overterm writes no canvas: their cards
    /// lose it, until Obsidian or the person says where it went.
    pub fn canvases(&self) -> impl ExactSizeIterator<Item = &str> {
        self.canvases.iter().map(|path| &**path)
    }

    /// Where a file is after it.
    pub fn place<'a>(&'a self, path: &'a str) -> &'a str {
        self.moves.get(path).map_or(path, |to| to)
    }

    /// The links to write again in a note, as its text is now: with edits not
    /// saved, or changed since it was indexed. `source` is where it is before
    /// the rename.
    pub fn changes(&self, source: &str, text: &str) -> Vec<Change> {
        let links = parser::parse(text).links;
        let changed = |link: Link| {
            let target = self.target(&link, source)?;
            let before = &text[..link.target_range.start];
            let line = before.rsplit('\n').next().unwrap_or_default();
            let target = match parser::quote_open(line).filter(|_| link.is_property) {
                Some('\'') => target.replace('\'', "''"),
                Some(_) => target.replace('\\', "\\\\").replace('"', "\\\""),
                // `<My Plan.md>`: what is between them may have spaces.
                None if link.is_markdown && before.ends_with('<') => target.replace("%20", " "),
                None => target,
            };
            Some(Change::new(link.target_range, target))
        };
        let mut changes: Vec<Change> = links.into_iter().filter_map(changed).collect();
        changes.sort_by_key(|change| change.range.start);
        changes
    }

    /// The target a link must have to mean what it did; None when it does.
    fn target(&self, link: &Link, source: &str) -> Option<String> {
        if link.target.is_empty() {
            return None;
        }
        let file = self.before.resolve(&link.target, source)?;
        let (file, source) = (self.place(file), self.place(source));
        let is_it =
            |target: &str| self.after.resolve(target, source).is_some_and(|it| **it == *file);
        if is_it(&link.target) {
            return None;
        }
        let relative = || names::relative(file, names::folder(source));
        if link.is_markdown {
            let first =
                if self.format == LinkFormat::Relative { relative() } else { file.to_owned() };
            let mut ways = [first, relative(), format!("/{file}")].into_iter();
            return Some(escaped(&ways.find(|way| is_it(way))?));
        }
        // `[[Plan.md]]` was written with its ending, and keeps it.
        let has_ending = names::without(&link.target, ".md").is_some();
        let short = |way: String| match names::without(&way, ".md") {
            Some(short) if !has_ending => short.to_owned(),
            _ => way,
        };
        let mut first = self.after.link_text(file, source, self.format);
        if has_ending && names::without(&first, ".md").is_none() {
            first += ".md";
        }
        let mut ways =
            [first, short(file.to_owned()), short(format!("/{file}")), format!("/{file}")]
                .into_iter();
        // Signs that a link can't say: it is left as it is.
        ways.find(|way| is_it(way) && !way.contains(['#', '|', '[', ']', '\n']))
    }

    /// Moves the file or folder, then writes the links of the notes again,
    /// each as it says now and only if nothing else writes it meanwhile.
    /// `open` are the notes an editor holds with edits: they are its to
    /// change. An error means that nothing was moved.
    pub fn run(&self, vault: &Vault, open: &[&str]) -> Result<Renamed, Problem> {
        vault.rename(&self.from, &self.to)?;
        let sources: Vec<&str> = self.sources().filter(|it| !open.contains(it)).collect();
        let edited = threads::map(&sources, |source| {
            vault.edit(self.place(source), |text| {
                Ok::<_, std::convert::Infallible>(applied(text, &self.changes(source, text)))
            })
        });
        let mut done = Renamed::default();
        for (source, edited) in sources.into_iter().zip(edited) {
            let path = self.place(source);
            match edited {
                Ok(Ok((before, after))) if before != after => {
                    done.written.push(Rewritten { path: path.to_owned(), before, after });
                }
                Ok(_) => {}
                Err(problem) => done.failed.push((path.to_owned(), problem)),
            }
        }
        Ok(done)
    }
}

/// `text` with changes that are in its order, none over another.
pub fn applied(text: &str, changes: &[Change]) -> String {
    let mut new = String::with_capacity(text.len());
    let mut at = 0;
    for change in changes {
        new += &text[at..change.range.start];
        new += &change.text;
        at = change.range.end;
    }
    new + &text[at..]
}

/// A path as a Markdown link's destination says it.
pub(crate) fn escaped(path: &str) -> String {
    let mut open = 0usize;
    let is_even = path.chars().all(|char| {
        match char {
            '(' => open += 1,
            ')' if open == 0 => return false,
            ')' => open -= 1,
            _ => {}
        }
        true
    }) && open == 0;
    let mut said = String::with_capacity(path.len());
    for char in path.chars() {
        match char {
            '%' => said += "%25",
            '#' => said += "%23",
            '<' => said += "%3C",
            '>' => said += "%3E",
            '\\' => said += "%5C",
            '(' if !is_even => said += "%28",
            ')' if !is_even => said += "%29",
            char if char.is_whitespace() || char.is_control() => {
                for byte in char.encode_utf8(&mut [0; 4]).bytes() {
                    said += &format!("%{byte:02X}");
                }
            }
            char => said.push(char),
        }
    }
    said
}

/// Where a file or folder dropped on a folder goes; None when it can't: onto
/// itself, into a folder of its own, or where it is.
pub fn dropped(path: &str, folder: &str) -> Option<String> {
    let is_vault = path.is_empty();
    if is_vault || names::is_within(folder, path) || names::folder(path) == folder {
        return None;
    }
    let name = names::name(path);
    Some(if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") })
}
