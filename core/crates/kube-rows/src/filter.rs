//! What is typed over a list to have less of it.
//!
//! Words apart by spaces, all of which must hold:
//!
//! ```text
//! api                    the name, the namespace or the status has it
//! status:running         a key and its value
//! -status:exited         not that
//! status:running|paused  either
//! restarts:>3  age:<10m  a number, or a time, compared
//! label:app=web          asked of the server, not of the rows (`selectors`)
//! ```
//!
//! A key nobody knows is no key: `http://x` is a text to look for.

use std::cmp::Ordering;

use crate::health;
use crate::rows::Listed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Text,
    Name,
    Namespace,
    Status,
    Is,
    Restarts,
    Age,
    Label,
    Field,
    Node,
}

impl Key {
    /// Whether the server answers it: a row has no labels and no fields.
    pub fn is_servers(self) -> bool {
        matches!(self, Self::Label | Self::Field | Self::Node)
    }
}

/// A key a filter knows, for the filter and for its help.
pub struct Word {
    pub key: Key,
    /// Its name, then the others it goes by.
    pub names: &'static [&'static str],
    pub takes: &'static str,
}

/// Every key, in the order of the help.
pub const WORDS: &[Word] = &[
    Word { key: Key::Name, names: &["name", "n"], takes: "the object's name" },
    Word {
        key: Key::Namespace,
        names: &["ns", "namespace"],
        takes: "its namespace, whole: ns:shop",
    },
    Word {
        key: Key::Status,
        names: &["status", "state", "s"],
        takes: "its Status (or Type) holding it: crashloopbackoff, running, pending",
    },
    Word {
        key: Key::Is,
        names: &["is"],
        takes: "failing (a pod failing, a workload short of its replicas, a Job failed, a node not Ready); else a status",
    },
    Word {
        key: Key::Restarts,
        names: &["restarts"],
        takes: "a pod's restarts compared: restarts:>3",
    },
    Word { key: Key::Age, names: &["age"], takes: "time since it was made, s m h d: age:<10m" },
    Word {
        key: Key::Label,
        names: &["label", "l"],
        takes: "asked of the server: label:app=web, -label:app",
    },
    Word {
        key: Key::Field,
        names: &["field", "f"],
        takes: "asked of the server: field:status.phase=Running",
    },
    Word {
        key: Key::Node,
        names: &["node"],
        takes: "a pod's node, asked of the server: node:worker-1",
    },
];

/// One word of a filter.
#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    pub key: Key,
    pub negated: bool,
    /// The value as it was typed: what the server is asked is not in one case.
    pub raw: String,
    /// The value's choices, any of which may hold.
    any: Vec<Test>,
}

/// One choice, ready to be asked of ten thousand rows. Texts are in lower case.
#[derive(Clone, Debug, PartialEq)]
enum Test {
    Text(String),
    Name(String),
    Namespace(String),
    Status(String),
    Failing,
    Restarts(Compared),
    Age(Compared),
    /// The server's to answer.
    Holds,
    /// A value that is no number, or no time.
    Never,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    terms: Vec<Term>,
}

impl Filter {
    pub fn new(text: &str) -> Self {
        Self { terms: text.split_whitespace().filter_map(Term::read).collect() }
    }

    pub fn terms(&self) -> &[Term] {
        &self.terms
    }

    /// Whether nothing of it is asked of the rows.
    pub fn is_empty(&self) -> bool {
        self.terms.iter().all(|term| term.key.is_servers())
    }

    /// Whether its answer changes by itself, as time goes by.
    pub fn asks_age(&self) -> bool {
        self.terms.iter().any(|term| term.key == Key::Age)
    }

    /// Whether `row` is among what was asked for, `now` in milliseconds since
    /// 1970.
    pub fn holds(&self, row: Listed<'_>, now: i64) -> bool {
        self.terms.iter().all(|term| {
            term.any.iter().any(|test| test.holds(row, now)) != term.negated
                || term.key.is_servers()
        })
    }
}

impl Term {
    fn read(word: &str) -> Option<Self> {
        let bare = word.strip_prefix('-').filter(|rest| !rest.is_empty());
        let (negated, word) = (bare.is_some(), bare.unwrap_or(word));
        let known = word.split_once(':').and_then(|(name, value)| {
            let is = |known: &str| name.eq_ignore_ascii_case(known);
            Some((WORDS.iter().find(|word| word.names.iter().any(|known| is(known)))?.key, value))
        });
        // A key without a value is one that is still being typed.
        let (key, raw) = known.unwrap_or((Key::Text, word));
        if raw.is_empty() {
            return None;
        }
        let mut choices: Vec<&str> = raw.split('|').filter(|choice| !choice.is_empty()).collect();
        if choices.is_empty() {
            choices.push(raw);
        }
        Some(Self {
            key,
            negated,
            raw: raw.into(),
            any: choices.into_iter().map(|choice| Test::new(key, choice)).collect(),
        })
    }
}

impl Test {
    fn new(key: Key, value: &str) -> Self {
        let value = value.to_lowercase();
        let compared = |read: fn(&str) -> Option<i64>| Compared::read(&value, read);
        match key {
            Key::Text => Self::Text(value),
            Key::Name => Self::Name(value),
            Key::Namespace => Self::Namespace(value),
            Key::Is if matches!(&*value, "failing" | "failed") => Self::Failing,
            Key::Status | Key::Is => Self::Status(value),
            Key::Restarts => compared(whole).map_or(Self::Never, Self::Restarts),
            Key::Age => compared(time).map_or(Self::Never, Self::Age),
            Key::Label | Key::Field | Key::Node => Self::Holds,
        }
    }

    fn holds(&self, row: Listed<'_>, now: i64) -> bool {
        match self {
            Self::Text(text) => {
                let id = row.id();
                has(id.name, text)
                    || id.namespace.is_some_and(|n| has(n, text))
                    || has(&row.status(), text)
            }
            Self::Name(text) => has(row.id().name, text),
            Self::Namespace(text) => folded(row.id().namespace.unwrap_or_default(), text).is_eq(),
            Self::Status(text) => has(&row.status(), text),
            Self::Failing => row.is_wrong(),
            Self::Restarts(compared) => {
                row.pod().and_then(|pod| pod.restarts).is_some_and(|n| compared.holds(n * 1_000))
            }
            Self::Age(compared) => {
                row.born().is_some_and(|born| compared.holds((now - born).max(0)))
            }
            Self::Holds => true,
            Self::Never => false,
        }
    }
}

/// A number compared, in thousandths: `>3`, `<=10m`, `5`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Compared {
    orders: &'static [Ordering],
    thousandths: i64,
}

impl Compared {
    fn read(text: &str, read: fn(&str) -> Option<i64>) -> Option<Self> {
        use Ordering::{Equal, Greater, Less};
        const SIGNS: [(&str, &[Ordering]); 5] = [
            ("<=", &[Less, Equal]),
            (">=", &[Greater, Equal]),
            ("<", &[Less]),
            (">", &[Greater]),
            ("=", &[Equal]),
        ];
        let sign =
            SIGNS.into_iter().find_map(|(sign, orders)| Some((text.strip_prefix(sign)?, orders)));
        let (text, orders) = sign.unwrap_or((text, &[Equal]));
        Some(Self { orders, thousandths: read(text)? })
    }

    fn holds(self, thousandths: i64) -> bool {
        self.orders.contains(&thousandths.cmp(&self.thousandths))
    }
}

fn whole(text: &str) -> Option<i64> {
    health::count(text).filter(|_| text.bytes().all(|b| b.is_ascii_digit()))?.checked_mul(1_000)
}

/// `10m`, `1.5h`, `2d`; a number alone is seconds.
fn time(text: &str) -> Option<i64> {
    let (number, unit) =
        text.split_at(text.find(|c: char| c.is_alphabetic()).unwrap_or(text.len()));
    let unit = match unit {
        "" | "s" => 1_000.0,
        "m" | "min" => 60_000.0,
        "h" => 3_600_000.0,
        "d" => 86_400_000.0,
        _ => return None,
    };
    let number = number
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'.')
        .then(|| number.parse::<f64>().ok())??;
    Some((number * unit) as i64)
}

/// Whether `text` has `part`, which is in lower case, in any case.
fn has(text: &str, part: &str) -> bool {
    if !text.is_ascii() {
        return text.to_lowercase().contains(part);
    }
    let (text, part) = (text.as_bytes(), part.as_bytes());
    part.is_empty() || text.windows(part.len()).any(|window| window.eq_ignore_ascii_case(part))
}

/// The order of two texts as if both were in lower case.
pub(crate) fn folded(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a
            .bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(b.bytes().map(|b| b.to_ascii_lowercase()));
    }
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}
