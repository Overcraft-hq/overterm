//! The notes searched by what they say.
//!
//! The question is made beside the index, in moments; the disk is read by
//! [`Search::run`], on a thread of its own:
//!
//! ```no_run
//! # use overterm_notes::{index::Index, search::Search, vault::Vault};
//! # let (index, vault) = (Index::default(), Vault::new("/notes"));
//! let search = Search::new(&index, "retry budget");
//! let found = std::thread::spawn(move || search.run(&vault, 30, &Default::default()));
//! ```

use std::sync::Arc;

use overterm_text::Cancel;

use crate::index::Index;
use crate::names;
use crate::vault::{Vault, name_problem, title};

/// Lines of one note: enough to know it by, and room for the others.
const PER_NOTE: usize = 2;
/// Letters of a line.
const LINE: usize = 200;
/// Notes read before looking whether there are lines enough.
const AT_ONCE: usize = 64;

/// Every word on one line, case and accents aside.
#[derive(Debug, Clone)]
pub struct Search {
    words: Vec<String>,
    notes: Vec<Arc<str>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub lines: Vec<Line>,
    /// Notes that weren't searched: the cloud has them, this disk doesn't. All
    /// of them, however few lines were asked for.
    pub away: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub path: String,
    /// From 0.
    pub line: usize,
    pub text: String,
}

impl Search {
    /// Over every note, in the order they are listed.
    pub fn new(index: &Index, query: &str) -> Self {
        Self::among(index.notes(), query)
    }

    /// Over these notes alone, in this order.
    pub fn among<'a>(notes: impl Iterator<Item = &'a str>, query: &str) -> Self {
        // One letter is on every line.
        let is_enough = query.chars().nth(1).is_some();
        let words = query.split_whitespace().filter(|_| is_enough).map(names::plain);
        Self { words: words.collect(), notes: notes.map(Arc::from).collect() }
    }

    /// Reads the notes that are on this disk, and asks the cloud for none.
    pub fn run(&self, vault: &Vault, most: usize, cancel: &Cancel) -> Found {
        let mut found = Found::default();
        if self.words.is_empty() {
            return found;
        }
        let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8);
        for notes in self.notes.chunks(AT_ONCE * threads) {
            if cancel.is_cancelled() {
                break;
            }
            let is_full = found.lines.len() >= most;
            let look = |notes: &[Arc<str>]| {
                let looked = notes.iter().map(|path| match vault.is_away(path) {
                    true => None,
                    false if is_full || cancel.is_cancelled() => Some(Vec::new()),
                    false => Some(self.lines(vault, path)),
                });
                looked.collect::<Vec<_>>()
            };
            let looked: Vec<Option<Vec<Line>>> = std::thread::scope(|scope| {
                let each = notes.chunks(notes.len().div_ceil(threads).max(1));
                let running: Vec<_> = each.map(|notes| scope.spawn(|| look(notes))).collect();
                let done = running.into_iter().map(|thread| {
                    thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                });
                done.flatten().collect()
            });
            for lines in looked {
                match lines {
                    None => found.away += 1,
                    Some(lines) => found.lines.extend(lines),
                }
            }
            found.lines.truncate(most);
        }
        found
    }

    fn lines(&self, vault: &Vault, path: &str) -> Vec<Line> {
        let Some(text) = vault.read_if_here(path) else { return Vec::new() };
        // The whole first: most notes don't hold every word.
        let plain = names::plain(&text);
        if !self.words.iter().all(|word| plain.contains(&**word)) {
            return Vec::new();
        }
        let lines = text.lines().zip(plain.lines()).enumerate();
        let has_all = |plain: &str| self.words.iter().all(|word| plain.contains(&**word));
        lines
            .filter(|(_, (_, plain))| has_all(plain))
            .take(PER_NOTE)
            .map(|(line, (text, _))| Line {
                path: path.to_owned(),
                line,
                text: names::cut(text.trim(), LINE).to_owned(),
            })
            .collect()
    }
}

/// What a list says of the notes that weren't searched; None for none.
pub fn away_note(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => {
            Some("1 note in iCloud isn't downloaded on this Mac, so it wasn't searched".to_owned())
        }
        _ => Some(format!(
            "{count} notes in iCloud aren't downloaded on this Mac, so they weren't searched"
        )),
    }
}

/// A note offered by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    pub path: &'a str,
    pub title: &'a str,
    /// Its folder, and the alias it was found by when its name doesn't say
    /// what was typed.
    pub subtitle: String,
}

/// The notes a palette offers for `query`, the best first; none before
/// something is typed.
pub fn rows<'a>(index: &'a Index, query: &str, most: usize) -> Vec<Row<'a>> {
    let typed = names::plain(query.trim());
    if typed.is_empty() {
        return Vec::new();
    }
    let holds = |text: &str| names::plain(text).contains(&typed);
    let row = |path| {
        let title = title(path);
        let folder = names::folder(path);
        let mut subtitle = if folder.is_empty() { "Note" } else { folder }.to_owned();
        let aliases = index.note(path).map(|note| &*note.aliases).unwrap_or_default();
        if !holds(title)
            && let Some(alias) = aliases.iter().find(|alias| holds(alias))
        {
            subtitle = format!("alias “{alias}” — {subtitle}");
        }
        Row { path, title, subtitle }
    };
    index.find(query, most).into_iter().map(row).collect()
}

/// The note that what was typed could be the name of: None when it can't be
/// one, or when a note has it.
pub fn new_name<'a>(index: &Index, query: &'a str) -> Option<&'a str> {
    let name = names::without_md(query.trim());
    if name_problem(name, cfg!(windows)).is_some() {
        return None;
    }
    let key = names::key(name);
    let is_taken = index.notes().any(|path| names::key(title(path)) == key);
    (!is_taken).then_some(name)
}
