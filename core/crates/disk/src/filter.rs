//! What the filter field means: words that must all hold.
//!
//! ```text
//! feature              a text in its name or path
//! is:idle  -is:merged  what it is, or not that
//! class:build|deps     either; the key counts for each
//! >1gb  <200mb         its size, counted in thousands
//! ```

use std::collections::BTreeSet;

use crate::rules::Class;

/// What a checkout is besides its sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Flag {
    /// No tab, and nothing in it changed for thirty days.
    Idle,
    Merged,
    Running,
    /// Removing it frees less than it holds.
    Shared,
    /// Something in it comes back by itself.
    Regenerable,
    /// Read before what changed since.
    Stale,
    Partial,
}

impl Flag {
    pub const ALL: [Self; 7] = [
        Self::Idle,
        Self::Merged,
        Self::Running,
        Self::Shared,
        Self::Regenerable,
        Self::Stale,
        Self::Partial,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Merged => "merged",
            Self::Running => "running",
            Self::Shared => "shared",
            Self::Regenerable => "regenerable",
            Self::Stale => "stale",
            Self::Partial => "partial",
        }
    }
}

/// A key as the help lists it, and what it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub name: &'static str,
    pub takes: &'static str,
}

pub const WORDS: [Word; 4] = [
    Word { name: "name:", takes: "its name contains it; a word alone is in its name or path" },
    Word {
        name: "is:",
        takes: "idle (no tab, unchanged 30 days), merged, running, shared, regenerable, stale, \
                partial",
    },
    Word { name: "class:", takes: "build, deps, cache, source, other" },
    Word { name: "> <", takes: "its size compared, counted in thousands: >1gb, <500mb" },
];

/// What a row has for the filter to look at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Subject {
    pub name: String,
    pub path: String,
    pub flags: BTreeSet<Flag>,
    pub classes: BTreeSet<Class>,
    /// `None`: not read yet.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
enum Test {
    Text(String),
    Name(String),
    /// `None`: there is no such one, and nothing has it.
    Is(Option<Flag>),
    Holds(Option<Class>),
    Larger(u64),
    Smaller(u64),
}

#[derive(Debug, Clone, PartialEq)]
struct Term {
    is_not: bool,
    any: Vec<Test>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filter {
    terms: Vec<Term>,
}

impl Filter {
    pub fn new(text: &str) -> Self {
        let term = |word: &str| {
            let word = word.to_lowercase();
            let left = word.strip_prefix('-').filter(|rest| !rest.is_empty());
            let mut key = "";
            let read = |one: &str| {
                // `is:idle|merged` is `is:idle|is:merged`.
                key = KEYS.into_iter().find(|key| one.starts_with(key)).unwrap_or(key);
                let is_said = one.is_empty() || one.starts_with(key);
                if is_said { Test::read(one) } else { Test::read(&format!("{key}{one}")) }
            };
            let any: Vec<Test> = left.unwrap_or(&word).split('|').filter_map(read).collect();
            (!any.is_empty()).then_some(Term { is_not: left.is_some(), any })
        };
        Self { terms: text.split_whitespace().filter_map(term).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub fn matches(&self, subject: &Subject) -> bool {
        self.terms.iter().all(|term| term.any.iter().any(|test| test.holds(subject)) != term.is_not)
    }
}

const KEYS: [&str; 3] = ["name:", "is:", "class:"];

fn class(word: &str) -> Option<Class> {
    Some(match word {
        "build" => Class::Build,
        "deps" | "dependencies" => Class::Dependencies,
        "cache" => Class::Cache,
        "source" => Class::Source,
        "other" => Class::NotRecognised,
        _ => return None,
    })
}

impl Test {
    fn read(word: &str) -> Option<Self> {
        // A key without a value yet says nothing.
        let valued = |value: &str| (!value.is_empty()).then(|| value.to_owned());
        if word.is_empty() {
            return None;
        } else if let Some(name) = word.strip_prefix("name:") {
            return valued(name).map(Self::Name);
        } else if let Some(flag) = word.strip_prefix("is:") {
            let flag = valued(flag)?;
            return Some(Self::Is(Flag::ALL.into_iter().find(|one| one.word() == flag)));
        } else if let Some(name) = word.strip_prefix("class:") {
            return Some(Self::Holds(class(&valued(name)?)));
        } else if let Some(size) = word.strip_prefix('>').and_then(size) {
            return Some(Self::Larger(size));
        } else if let Some(size) = word.strip_prefix('<').and_then(size) {
            return Some(Self::Smaller(size));
        }
        Some(Self::Text(word.to_owned()))
    }

    fn holds(&self, subject: &Subject) -> bool {
        let is_in = |text: &str, word: &str| text.to_lowercase().contains(word);
        match self {
            Self::Text(word) => is_in(&subject.name, word) || is_in(&subject.path, word),
            Self::Name(word) => is_in(&subject.name, word),
            Self::Is(flag) => flag.is_some_and(|flag| subject.flags.contains(&flag)),
            Self::Holds(class) => class.is_some_and(|class| subject.classes.contains(&class)),
            Self::Larger(than) => subject.size.is_some_and(|size| size > *than),
            Self::Smaller(than) => subject.size.is_some_and(|size| size < *than),
        }
    }
}

/// `1gb`, `1.5g`, `500k`, `100`: in thousands, as the Finder counts.
pub fn size(text: &str) -> Option<u64> {
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let (digits, unit) = text.split_at(end);
    let unit = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1e3,
        "m" | "mb" => 1e6,
        "g" | "gb" => 1e9,
        "t" | "tb" => 1e12,
        _ => return None,
    };
    Some((digits.parse::<f64>().ok()? * unit) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_hold() {
        let subject = Subject {
            name: "Feature-x app".to_owned(),
            path: "/w/app/.worktrees/feature-x".to_owned(),
            flags: [Flag::Idle, Flag::Merged].into(),
            classes: [Class::Build, Class::NotRecognised].into(),
            size: Some(3_000_000_000),
        };
        for line in include_str!("../tests/data/filter.txt").lines() {
            if line.starts_with('#') {
                continue;
            }
            let (expected, filter) = line.split_once('|').expect(line);
            let is_kept = Filter::new(filter).matches(&subject);
            assert_eq!(is_kept, expected.trim() == "yes", "{line}");
        }
        let unread = Subject::default();
        assert!(!Filter::new("<1gb").matches(&unread) && !Filter::new(">0").matches(&unread));
    }

    #[test]
    fn sizes_are_counted_in_thousands() {
        assert_eq!(size("1gb"), Some(1_000_000_000));
        assert_eq!(size("1.5g"), Some(1_500_000_000));
        assert_eq!((size("500k"), size("100"), size("7b")), (Some(500_000), Some(100), Some(7)));
        assert_eq!((size(""), size("gb"), size("1zb"), size("-1")), (None, None, None, None));
    }

    #[test]
    fn the_help_names_every_flag() {
        assert!(Flag::ALL.iter().all(|flag| WORDS[1].takes.contains(flag.word())));
    }
}
