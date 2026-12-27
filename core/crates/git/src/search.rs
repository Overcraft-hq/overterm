//! Overgit's commit search (Swift's `CommitSearch`), as GitLens's: words in
//! the message, and filters — `author:`, `path:` (or `file:`), `code:` (the
//! change added or removed it), `since:`, `branch:` (or `ref:`) — read from
//! one query: `git log`'s arguments, and a match among commits already read.

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::log::{Commit, FORMAT};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitSearch {
    pub words: Vec<String>,
    pub author: Option<String>,
    pub path: Option<String>,
    pub code: Option<String>,
    pub since: Option<String>,
    pub reference: Option<String>,
}

impl CommitSearch {
    /// `fix login author:ali path:src/auth since:2.weeks` — a value with
    /// spaces in quotes: `author:"Ali Veli"`. A filter with no value is
    /// left out.
    pub fn new(query: &str) -> CommitSearch {
        let mut search = CommitSearch::default();
        for token in tokens(query) {
            let Some(colon) = token.find(':').filter(|it| *it > 0) else {
                search.words.push(token);
                continue;
            };
            let value = token[colon + 1..].to_owned();
            if value.is_empty() {
                continue;
            }
            let slot = match token[..colon].to_lowercase().as_str() {
                "author" | "by" => &mut search.author,
                "path" | "file" | "in" => &mut search.path,
                "code" | "change" => &mut search.code,
                "since" | "after" => &mut search.since,
                "branch" | "ref" | "on" => &mut search.reference,
                _ => {
                    search.words.push(token);
                    continue;
                }
            };
            *slot = Some(value);
        }
        search
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.author.is_none()
            && self.path.is_none()
            && self.code.is_none()
            && self.since.is_none()
            && self.reference.is_none()
    }

    /// Only a word that could be a commit's hash: a hash search, too.
    pub fn possible_sha(&self) -> Option<String> {
        let [word] = self.words.as_slice() else { return None };
        let count = word.chars().count();
        ((4..=40).contains(&count) && word.chars().all(|it| it.is_ascii_hexdigit()))
            .then(|| word.to_lowercase())
    }

    /// `git log` for it: every word in the message (case aside), the
    /// filters as git's own options, the newest `limit`.
    pub fn arguments(&self, limit: usize, all_refs: bool) -> Vec<String> {
        let mut arguments: Vec<String> =
            ["log", "-z", "--no-show-signature", "--date-order", "--decorate=full"]
                .map(str::to_owned)
                .to_vec();
        arguments.push(format!("--max-count={}", limit.max(1)));
        arguments.push(FORMAT.to_owned());
        arguments.push("-i".to_owned());
        if !self.words.is_empty() && self.possible_sha().is_none() {
            arguments.push("--all-match".to_owned());
            arguments.extend(self.words.iter().map(|it| format!("--grep={it}")));
        }
        arguments.extend(self.author.iter().map(|it| format!("--author={it}")));
        arguments.extend(self.code.iter().map(|it| format!("-S{it}")));
        arguments.extend(self.since.iter().map(|it| format!("--since={it}")));
        arguments.push(match &self.reference {
            Some(reference) => reference.clone(),
            None if all_refs => "--all".to_owned(),
            None => "HEAD".to_owned(),
        });
        arguments.push("--".to_owned());
        arguments.extend(self.path.clone());
        arguments
    }

    /// Whether a commit already read answers it — the list filters as you
    /// type, before git does.
    pub fn matches(&self, commit: &Commit) -> bool {
        if self.possible_sha().is_some_and(|sha| commit.sha.starts_with(&sha)) {
            return true;
        }
        if let Some(author) = &self.author {
            let author = author.to_lowercase();
            if !commit.author.to_lowercase().contains(&author)
                && !commit.email.to_lowercase().contains(&author)
            {
                return false;
            }
        }
        // What only git can tell (files, a change's text, a ref) isn't
        // answered here.
        if self.path.is_some()
            || self.code.is_some()
            || self.since.is_some()
            || self.reference.is_some()
        {
            return false;
        }
        let haystack = folded(&format!("{}\n{}\n{}", commit.subject, commit.body, commit.author));
        self.words.iter().all(|word| haystack.contains(&folded(word)))
    }
}

/// Text as a case- and diacritic-insensitive search compares it.
fn folded(text: &str) -> String {
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    nfd.normalize(&text.to_lowercase())
        .chars()
        .filter(|c| {
            !matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
        })
        .collect()
}

/// Words, with "quoted values" kept whole.
pub fn tokens(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in query.chars() {
        if character == '"' {
            quoted = !quoted;
        } else if character.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}
