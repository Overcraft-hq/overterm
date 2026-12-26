//! Which file a link means, as Obsidian decides.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use crate::names::{self, Order};
use crate::obsidian::LinkFormat;

/// The vault's files by path and by name, for finding what `[[Plan]]` is: a
/// path from the note's folder or from the vault's, else whichever `Plan.md`
/// is closest: in the note's own folder, else the one fewest folders down.
/// Neither case nor how an accent is written matters; without an extension a
/// link means a note.
#[derive(Debug, Clone, Default)]
pub struct Resolver {
    /// By [`names::key`]. More than one where the disk tells `a` from `A`.
    paths: HashMap<String, Vec<Arc<str>>>,
    names: HashMap<String, Vec<Arc<str>>>,
}

impl Resolver {
    pub fn new<T: Into<Arc<str>>>(files: impl IntoIterator<Item = T>) -> Self {
        let mut resolver = Self::default();
        for file in files {
            resolver.add(file.into());
        }
        resolver
    }

    /// False when it is known already.
    pub fn add(&mut self, file: Arc<str>) -> bool {
        let paths = self.paths.entry(names::key(&file)).or_default();
        if paths.contains(&file) {
            return false;
        }
        paths.push(file.clone());
        self.names.entry(names::key(names::name(&file))).or_default().push(file);
        true
    }

    pub fn remove(&mut self, file: &str) -> bool {
        let take = |map: &mut HashMap<String, Vec<Arc<str>>>, key: String| {
            let Some(files) = map.get_mut(&key) else { return false };
            let before = files.len();
            files.retain(|it| **it != *file);
            let is_gone = files.len() < before;
            if files.is_empty() {
                map.remove(&key);
            }
            is_gone
        };
        take(&mut self.names, names::key(names::name(file)))
            && take(&mut self.paths, names::key(file))
    }

    /// The file `path` is, however it is spelled.
    pub fn file(&self, path: &str) -> Option<&Arc<str>> {
        let files = self.paths.get(&names::key(path))?;
        files.iter().find(|file| ***file == *path).or(files.first())
    }

    /// The file `target` names from the note at `source`; None when there is
    /// none, as for a note not written yet. No target is the note itself; one
    /// that begins with `/` is from the vault's folder, not the note's.
    pub fn resolve(&self, target: &str, source: &str) -> Option<&Arc<str>> {
        let whole = target.trim();
        let target = whole.strip_prefix('/').unwrap_or(whole);
        if target.is_empty() {
            return self.file(source);
        }
        let note = format!("{target}.md");
        let spellings = [target, &note];
        let folder = names::folder(source);
        if target.len() == whole.len() && (!folder.is_empty() || target.contains("./")) {
            for spelling in spellings {
                let joined = names::standardized(&format!("{folder}/{spelling}"));
                if let Some(file) = joined.and_then(|path| self.file(&path)) {
                    return Some(file);
                }
            }
        }
        if let Some(file) = spellings.iter().find_map(|spelling| self.file(spelling)) {
            return Some(file);
        }
        spellings.iter().find_map(|spelling| {
            let key = names::key(spelling);
            let ending = format!("/{key}");
            let named = self.names.get(names::name(&key))?;
            let answers = named.iter().filter(|file| {
                let path = names::key(file);
                path == key || path.ends_with(&ending)
            });
            closest(answers, folder)
        })
    }

    /// How a new link at `source` names `path`: a note without its `.md`,
    /// anything else whole.
    pub fn link_text(&self, path: &str, source: &str, format: LinkFormat) -> String {
        let shown = names::without_md(path);
        match format {
            LinkFormat::Absolute => shown.to_owned(),
            LinkFormat::Relative => names::relative(shown, names::folder(source)),
            LinkFormat::Shortest => {
                let named = self.names.get(&names::key(names::name(path)));
                let is_only = named.is_none_or(|files| files.len() <= 1);
                if is_only { names::name(shown).to_owned() } else { shown.to_owned() }
            }
        }
    }
}

fn closest<'a>(files: impl Iterator<Item = &'a Arc<str>>, folder: &str) -> Option<&'a Arc<str>> {
    let mut files = files.peekable();
    let first = files.next()?;
    if files.peek().is_none() {
        return Some(first);
    }
    std::iter::once(first).chain(files).min_by_key(|file| {
        let is_here = names::folder(file) == folder;
        (Reverse(is_here), file.matches('/').count(), Order::of(file))
    })
}
