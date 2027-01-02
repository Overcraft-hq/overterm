//! The vault's tree as lines, one under the other.

use std::collections::HashSet;

use overterm_notes::names::{self, Order};
use overterm_notes::vault::{Item, Kind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub path: String,
    pub kind: Kind,
    pub title: String,
    pub depth: usize,
    pub is_open: bool,
    /// The file is still in the cloud.
    pub is_away: bool,
    /// Where a tag's note is, whose lines stand without their folders; nothing
    /// at the vault's top.
    pub folder: Option<String>,
}

impl Line {
    fn of(item: &Item, depth: usize, is_open: bool) -> Self {
        Self {
            path: item.path.clone(),
            kind: item.kind,
            title: item.title().to_owned(),
            depth,
            is_open,
            is_away: item.facts.is_away,
            folder: None,
        }
    }

    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }

    /// What is said of it to who can't see it.
    pub fn words(&self) -> String {
        let title = &self.title;
        let words = match self.kind {
            Kind::Folder if self.is_open => format!("Folder {title}, expanded"),
            Kind::Folder => format!("Folder {title}, collapsed"),
            Kind::Note if self.is_away => format!("Note {title}, in iCloud"),
            Kind::Note => format!("Note {title}"),
            Kind::Drawing => format!("Drawing {title}"),
            _ => title.clone(),
        };
        match self.folder.as_deref() {
            Some(folder) if !folder.is_empty() => format!("{words}, in {folder}"),
            _ => words,
        }
    }
}

/// The lines of `root`: under an open folder what is in it, and with a `query`
/// every folder that has it open, so that nothing found is hidden. `tagged`: the
/// notes of a tag, by name and without their folders.
pub fn lines(
    root: &Item,
    query: &str,
    open: &HashSet<String>,
    tagged: Option<&HashSet<String>>,
) -> Vec<Line> {
    let query = query.trim();
    if let Some(tagged) = tagged {
        let wanted = names::plain(query);
        let is_it =
            |it: &&Item| tagged.contains(&it.path) && names::plain(it.title()).contains(&wanted);
        let mut notes: Vec<&Item> = root.files().into_iter().filter(is_it).collect();
        notes.sort_by_cached_key(|it| Order::of(it.title()));
        let line = |it: &Item| Line {
            folder: Some(names::folder(&it.path).to_owned()),
            ..Line::of(it, 0, false)
        };
        return notes.into_iter().map(line).collect();
    }
    let shown = root.shown();
    let shown = if query.is_empty() { Some(shown) } else { shown.filtered(query) };
    let mut lines = Vec::new();
    if let Some(shown) = shown {
        walk(&shown.children, 0, open, !query.is_empty(), &mut lines);
    }
    lines
}

fn walk(items: &[Item], depth: usize, open: &HashSet<String>, all: bool, lines: &mut Vec<Line>) {
    for item in items {
        let is_open = item.is_folder() && (all || open.contains(&item.path));
        lines.push(Line::of(item, depth, is_open));
        if is_open {
            walk(&item.children, depth + 1, open, all, lines);
        }
    }
}

/// The folders a path is in, the vault's own aside.
pub fn above(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(at, _)| &path[..at])
}
