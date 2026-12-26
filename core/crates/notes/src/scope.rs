//! Which of the vault agents may reach: the folders the person opened to
//! them, and of those not the notes that say `agents: false`.
//!
//! A path has to be in an open folder as it is written and as the disk has
//! it: a link in an open folder to a note elsewhere is refused.

use std::fs;
use std::path::Path;

use crate::names;
use crate::parser::Note;
use crate::vault::{Vault, resolved};
use crate::yaml::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Everything,
    /// These and what is in them; none is nothing at all.
    Folders(Vec<String>),
}

impl Scope {
    /// As the setting lists them: folders of the vault, `*` for all of it.
    pub fn new<T: AsRef<str>>(entries: &[T]) -> Self {
        let mut folders: Vec<String> = Vec::new();
        for entry in entries.iter().map(|entry| entry.as_ref().trim()) {
            if matches!(entry, "*" | "/") {
                return Self::Everything;
            }
            let Some(folder) = plain(entry) else { continue };
            if !folders.iter().any(|other| names::key(other) == names::key(&folder)) {
                folders.push(folder);
            }
        }
        Self::Folders(folders)
    }

    /// Whether `path`, of a file that is there or of one to be made, is in it.
    pub fn allows(&self, path: &str, vault: &Vault) -> bool {
        let Some(path) = plain(path) else { return false };
        let Ok(place) = vault.place(&path) else { return false };
        let Self::Folders(folders) = self else { return true };
        // A link to what isn't there may lead anywhere once it is.
        let is_broken = |it: &Path| fs::symlink_metadata(it).is_ok() && it.canonicalize().is_err();
        if place.ancestors().any(is_broken) {
            return false;
        }
        // The disk says what is one name and what is two, whatever their case.
        let key = names::key(&path);
        let mut open = folders.iter().filter(|it| names::is_within(&key, &names::key(it)));
        open.any(|folder| {
            vault.place(folder).is_ok_and(|open| resolved(&place).starts_with(resolved(&open)))
        })
    }
}

/// Without a slash at its ends or a `.`; None for nothing, and for a path
/// with `..`, wherever it leads.
fn plain(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
    (!parts.is_empty() && !parts.contains(&"..")).then(|| parts.join("/"))
}

/// Whether a note keeps itself from agents. One whose properties can't be
/// read may say so, and is kept too.
pub fn is_withheld(note: &Note) -> bool {
    let says_no = |value: &Value| match value {
        Value::Bool(value) => !value,
        Value::Text(text) => {
            let text = text.trim();
            ["false", "no", "off"].iter().any(|no| text.eq_ignore_ascii_case(no))
        }
        _ => false,
    };
    let mut properties = note.properties.iter();
    note.front_matter.as_ref().is_some_and(|front| !front.is_readable)
        || properties.any(|(name, value)| name.eq_ignore_ascii_case("agents") && says_no(value))
}
