//! Snippets (Swift's `Snippet`, `SnippetStore`, `RepoSnippetFile`): saved
//! commands, `{{name}}` marking a value asked for when one is used. The
//! person's own are kept in `snippets.json` in the support folder, a file
//! they may edit by hand too ([`Store`]); a repository's own are its
//! `.overterm/snippets.json`, committed and shared ([`repo`]). Run… on a
//! file offers both, `{{file}}`, `{{line}}` and `{{selection}}` filled from
//! where it was chosen ([`on_file`]), beside the checkout's own entry points:
//! its Makefile's targets, package.json's scripts, its justfile's recipes
//! ([`tasks`]).

mod files;
pub mod on_file;
pub mod repo;
mod store;
pub mod tasks;

use icu_normalizer::DecomposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation;

pub use store::{Store, decode, encode, file};

/// A saved command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    /// A UUID as Foundation writes one: upper case.
    pub id: String,
    pub name: String,
    pub command: String,
}

/// A question asked before a change that can't be undone: what the sheet
/// says, its button, and whether that button destroys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteConfirmation {
    pub title: String,
    pub detail: String,
    pub button: String,
    pub destroys: bool,
}

impl Snippet {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        command: impl Into<String>,
    ) -> Snippet {
        Snippet { id: id.into(), name: name.into(), command: command.into() }
    }

    /// Placeholder names in order of first appearance, without repeats.
    pub fn placeholders(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for name in placeholder_names(&self.command) {
            if !seen.contains(&name) {
                seen.push(name);
            }
        }
        seen
    }

    /// The command with each `{{name}}` replaced by its value; missing ones
    /// left as they are.
    pub fn filled(&self, values: &[(String, String)]) -> String {
        let mut result = self.command.clone();
        for (name, value) in values {
            result = result.replace(&format!("{{{{{name}}}}}"), value);
        }
        result
    }

    /// Delete…'s question: the snippet named, its command shown — there is no
    /// undo.
    pub fn delete_question(&self) -> WriteConfirmation {
        WriteConfirmation {
            title: format!("Delete the snippet “{}”?", self.name),
            detail: format!(
                "{}\n\nIt is removed from snippets.json; there is no undo.",
                self.command
            ),
            button: "Delete".into(),
            destroys: true,
        }
    }
}

/// A name between `{{` and `}}`, spaces around it aside: letters, digits,
/// `_` and `-`.
fn placeholder_names(text: &str) -> Vec<String> {
    tokens(text).into_iter().map(|(name, _)| name).collect()
}

/// Each placeholder in `text`, its name and where the whole `{{…}}` stands.
pub(crate) fn tokens(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("{{").map(|it| at + it) {
        let Some(close) = text[open + 2..].find("}}").map(|it| open + 2 + it) else { break };
        let name = text[open + 2..close].trim_matches(is_space);
        let allowed = |grapheme: &str| {
            grapheme
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c.is_numeric() || c == '_' || c == '-')
        };
        if !name.is_empty() && name.graphemes(true).all(allowed) {
            found.push((name.to_string(), open..close + 2));
        }
        at = close + 2;
    }
    found
}

/// Foundation's `CharacterSet.whitespaces`: a tab and the space separators.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What a first run used to be planted with, up to v1.31.1: dropped from the
/// file when it is read, matched name and command, so one edited stays.
pub const PLANTED: [(&str, &str); 5] = [
    ("Validate everything", "mise run validate"),
    ("Deploy a service", "infra/scripts/deploy.sh release {{service}}"),
    ("Rollout status", "infra/scripts/deploy.sh status"),
    ("Open a PR", "gh pr create --fill --draft"),
    ("Worktrees", "git worktree list"),
];

/// `snippets` without the planted ones.
pub fn without_planted(snippets: Vec<Snippet>) -> Vec<Snippet> {
    snippets
        .into_iter()
        .filter(|it| {
            !PLANTED.iter().any(|(name, command)| it.name == *name && it.command == *command)
        })
        .collect()
}

/// Text as `localizedStandardContains` compares it: case and accents aside.
fn folded(text: &str) -> String {
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    nfd.normalize(&text.to_lowercase())
        .chars()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}'))
        .collect()
}

/// Each word of `filter` in the name or the command, case and accents
/// ignored; the order kept.
pub fn matching(snippets: &[Snippet], filter: &str) -> Vec<Snippet> {
    let words: Vec<String> = filter.split_whitespace().map(folded).collect();
    if words.is_empty() {
        return snippets.to_vec();
    }
    snippets
        .iter()
        .filter(|snippet| {
            let (name, command) = (folded(&snippet.name), folded(&snippet.command));
            words.iter().all(|word| name.contains(word.as_str()) || command.contains(word.as_str()))
        })
        .cloned()
        .collect()
}

/// `id` put where `target` stands — a row dropped on another.
pub fn moving(id: &str, target: &str, snippets: &[Snippet]) -> Vec<Snippet> {
    let from = snippets.iter().position(|it| it.id == id);
    let to = snippets.iter().position(|it| it.id == target);
    let (Some(from), Some(to)) = (from, to) else { return snippets.to_vec() };
    if id == target {
        return snippets.to_vec();
    }
    let mut result = snippets.to_vec();
    let moved = result.remove(from);
    result.insert(to, moved);
    result
}

/// A UUID as Foundation reads one, written again as it writes one: five
/// groups of hex digits, upper case.
pub fn uuid(text: &str) -> Option<String> {
    let groups: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    let well_formed = groups.len() == 5
        && groups.iter().zip(lengths).all(|(group, length)| {
            group.len() == length && group.bytes().all(|it| it.is_ascii_hexdigit())
        });
    well_formed.then(|| text.to_ascii_uppercase())
}
