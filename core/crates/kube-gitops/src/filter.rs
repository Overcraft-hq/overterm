//! Which of the section's rows are looked at: what was picked, and the words
//! that were typed.
//!
//! Words apart by spaces, all of which must hold:
//!
//! ```text
//! web                 its name, why it is so, its source or its kind has it
//! is:failed,blocked   either; so does `|`
//! -is:ready           not that
//! kind:ks  tool:flux  repo:acme/fleet  image:web
//! ```
//!
//! One filter is typed over every list of a page, so a key of another list's is
//! nothing here. A value nobody knows is said, and holds of everything.

use crate::ladder::State;
use crate::object::{Role, Tool};
use crate::section::{Row, Section};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Text,
    Is,
    Kind,
    Tool,
    Repository,
    Image,
}

/// A key a filter knows, for the filter and for its help.
#[derive(Debug)]
pub struct Word {
    key: Key,
    /// Its name, then the others it goes by.
    pub names: &'static [&'static str],
    pub takes: &'static str,
    /// The same in few words, for who typed another.
    known: &'static str,
}

/// Every key, in the order of the help.
pub const WORDS: &[Word] = &[
    Word {
        key: Key::Text,
        names: &["name", "n"],
        takes: "text in its name, why, source or kind",
        known: "",
    },
    Word { key: Key::Is, names: &["is", "status", "state"], takes: STATES, known: STATES },
    Word { key: Key::Kind, names: &["kind"], takes: KINDS_SAID, known: KINDS_SAID },
    Word { key: Key::Tool, names: &["tool"], takes: "argo, flux", known: "argo, flux" },
    Word {
        key: Key::Repository,
        names: &["repo"],
        takes: "the repository it is deployed from has it",
        known: "some text",
    },
    Word {
        key: Key::Image,
        names: &["image"],
        takes: "an app read from marks with an image that has it",
        known: "some text",
    },
];

const STATES: &str = "failed, blocked, stuck, drift, progressing, paused, ready, unknown, marks";

const KINDS_SAID: &str = "app, appset, ks, hr, source, git, oci, helmrepo, chart, bucket, marks";

/// What `kind:` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Of(Role),
    /// Any that Flux fetches from.
    Source,
    Marks,
}

const KINDS: &[(&[&str], Kind)] = &[
    (&["app", "apps", "application", "applications"], Kind::Of(Role::Application)),
    (&["appset", "applicationset"], Kind::Of(Role::ApplicationSet)),
    (&["ks", "kustomization", "kustomizations"], Kind::Of(Role::Kustomization)),
    (&["hr", "helmrelease", "helmreleases"], Kind::Of(Role::HelmRelease)),
    (&["source", "sources"], Kind::Source),
    (&["git", "gitrepository"], Kind::Of(Role::GitRepository)),
    (&["oci", "ocirepository"], Kind::Of(Role::OciRepository)),
    (&["helmrepo", "helmrepository"], Kind::Of(Role::HelmRepository)),
    (&["chart", "helmchart"], Kind::Of(Role::HelmChart)),
    (&["bucket"], Kind::Of(Role::Bucket)),
    (&["marks", "marked"], Kind::Marks),
];

/// One choice, ready to be asked of every row. Texts are in small letters.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Test {
    Text(String),
    State(State),
    Kind(Kind),
    Tool(Tool),
    Repository(String),
    Image(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Term {
    is_not: bool,
    any: Vec<Test>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    terms: Vec<Term>,
    /// The words that weren't understood, and the key of each.
    refused: Vec<(String, &'static str, &'static str)>,
}

impl Filter {
    pub fn new(text: &str) -> Self {
        let mut filter = Self::default();
        for word in text.split_whitespace() {
            filter.take(word);
        }
        filter
    }

    fn take(&mut self, word: &str) {
        let bare = word.strip_prefix('-').filter(|rest| !rest.is_empty());
        let (is_not, word) = (bare.is_some(), bare.unwrap_or(word));
        let (known, value) = match word.split_once(':') {
            // It begins with the colon, or has none: a text to look for.
            Some(("", _)) | None => (&WORDS[0], word),
            Some((name, value)) => {
                let is_it =
                    |word: &&Word| word.names.iter().any(|known| name.eq_ignore_ascii_case(known));
                let Some(known) = WORDS.iter().find(is_it) else { return };
                (known, value)
            }
        };
        // A key without a value is one that is still being typed.
        if value.is_empty() {
            return;
        }
        let is_text = known.key == Key::Text;
        let is_between = |c: char| c == '|' || (c == ',' && !is_text);
        let values = value.split(is_between).filter(|value| !value.is_empty());
        let any: Option<Vec<Test>> = values.map(|value| Test::new(known.key, value)).collect();
        match any.filter(|any| !any.is_empty()) {
            Some(any) => self.terms.push(Term { is_not, any }),
            None if is_text => {}
            None => {
                let not = if is_not { "-" } else { "" };
                let name = known.names[0];
                self.refused.push((format!("{not}{name}:{value}"), name, known.known));
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Which words weren't understood, and what the first may be: `Not read:
    /// tool:jenkins — tool: argo, flux`.
    pub fn refusal(&self) -> Option<String> {
        let (_, name, known) = self.refused.first()?;
        let words: Vec<&str> = self.refused.iter().map(|(word, ..)| &**word).collect();
        Some(format!("Not read: {} — {name}: {known}", words.join(" ")))
    }

    /// Whether it asks for some state, which then isn't hidden.
    fn asks_state(&self) -> bool {
        let is_state = |test: &Test| matches!(test, Test::State(_));
        self.terms.iter().any(|term| !term.is_not && term.any.iter().any(is_state))
    }

    pub fn holds(&self, row: &Row) -> bool {
        self.terms.iter().all(|term| term.any.iter().any(|test| test.holds(row)) != term.is_not)
    }
}

impl Test {
    /// `None` for a value the key doesn't take.
    fn new(key: Key, value: &str) -> Option<Self> {
        let value = value.to_lowercase();
        let kind = || KINDS.iter().find(|(names, _)| names.contains(&&*value));
        let is_marks = || kind().is_some_and(|(_, kind)| *kind == Kind::Marks);
        Some(match key {
            Key::Text => Self::Text(value),
            Key::Repository => Self::Repository(value),
            Key::Image => Self::Image(value),
            Key::Is if is_marks() => Self::Kind(Kind::Marks),
            Key::Is if value == "failing" => Self::State(State::Failed),
            Key::Is => {
                let is_it = |state: &State| state.to_string().eq_ignore_ascii_case(&value);
                Self::State(State::ALL.into_iter().find(is_it)?)
            }
            Key::Kind => Self::Kind(kind()?.1),
            Key::Tool => Self::Tool(match &*value {
                "argo" | "argocd" => Tool::ArgoCd,
                "flux" => Tool::Flux,
                _ => return None,
            }),
        })
    }

    fn holds(&self, row: &Row) -> bool {
        let has = |text: &str, part: &str| text.to_lowercase().contains(part);
        let role = row.of.object().map(|key| key.role);
        match self {
            Self::Text(text) => {
                let name = match row.of.namespace() {
                    Some(namespace) => format!("{namespace}/{}", row.of.name()),
                    None => row.of.name().into(),
                };
                [&*name, &row.why, &row.source, row.of.kind()].iter().any(|of| has(of, text))
            }
            Self::State(state) => row.state == *state,
            Self::Kind(Kind::Of(of)) => role == Some(*of),
            Self::Kind(Kind::Source) => role.is_some_and(Role::is_source),
            Self::Kind(Kind::Marks) => role.is_none(),
            Self::Tool(tool) => row.of.tool() == *tool,
            // An app that only marks tell of has its repository in its Application.
            Self::Repository(_) if role.is_none() => false,
            Self::Repository(text) => {
                let repository = row.belongs.repository.as_ref().map(ToString::to_string);
                repository.is_some_and(|of| has(&of, text)) || has(&row.source, text)
            }
            Self::Image(text) => row.images.iter().any(|image| has(image, text)),
        }
    }
}

/// Which part of the section is looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    #[default]
    Rows,
    /// Those of which nobody can tell yet whether they are in the scope.
    Unplaced,
    /// The apps that have no Application here, where others have.
    Beside,
}

/// Above so many rows those that are well are hidden, until they are asked for.
const MANY: usize = 50;

/// What is picked and typed over the section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub part: Part,
    /// One state alone.
    pub state: Option<State>,
    pub tool: Option<Tool>,
    /// Whether those that are well are hidden; `None` to go by how many there are.
    pub hides_ready: Option<bool>,
    pub filter: Filter,
}

impl View {
    pub fn hides_ready(&self, section: &Section) -> bool {
        self.hides_ready.unwrap_or(section.rows.len() > MANY)
    }

    pub fn of<'a>(&self, section: &'a Section) -> Vec<&'a Row> {
        // The last of them may have found its Application while it was looked at.
        let has_beside = section.beside().next().is_some();
        let part = if self.part == Part::Beside && !has_beside { Part::Rows } else { self.part };
        let rows = if part == Part::Unplaced { &section.unplaced } else { &section.rows };
        let is_asked_for = self.state.is_some() || self.filter.asks_state();
        let hides = part == Part::Rows && !is_asked_for && self.hides_ready(section);
        let is_shown = |row: &&Row| {
            (part != Part::Beside || row.beside.is_some())
                && !(hides && row.state == State::Ready)
                && self.state.is_none_or(|state| row.state == state)
                && self.tool.is_none_or(|tool| row.of.tool() == tool)
                && self.filter.holds(row)
        };
        rows.iter().filter(is_shown).collect()
    }
}
