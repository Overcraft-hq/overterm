//! A release against its chart as `helm template` renders it here: what an upgrade would make,
//! change and delete, with what looks secret masked on both sides together.
//!
//! [`Inputs`] has the values as they are, for that one program's stdin, and is there only
//! while they are compared. What comes out of it is masked.

use std::fmt;

use overterm_masking::names::is_secret;
use overterm_masking::{MASK, excerpt};
use serde_json::{Map, Value};

use super::Storage;
use super::opened::{Chart, Document, Mask, Release, Unread, chart, clean, documents};
use crate::history::compare::{Change, Line, changed};
use crate::yaml;

/// The newest record of a release.
pub struct Inputs(Release);

/// What becomes of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Becomes {
    Made,
    Changed,
    Deleted,
}

/// What another render would change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differs {
    /// Of each object that isn't the same, after its name.
    pub lines: Vec<Line>,
    /// On both sides together.
    pub objects: usize,
    /// How many of them aren't the same.
    pub changes: usize,
    /// Of which kinds, each once: what becomes of it, the group and the name.
    pub kinds: Vec<(Becomes, String, String)>,
    pub secrets: usize,
    /// Documents that couldn't be read whole.
    pub left_out: usize,
}

/// Shorter ones are in many a word.
const SHORTEST: usize = 4;
/// The longest that is said of why it isn't rendered.
const LONG: usize = 400;

impl fmt::Debug for Inputs {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Inputs(v{})", self.revision())
    }
}

impl Inputs {
    /// From an answer to [`Record::ask`](super::Record::ask).
    pub fn read(answer: &[u8], storage: Storage) -> Result<Self, Unread> {
        Release::read(answer, storage).map(Self)
    }

    pub fn revision(&self) -> u32 {
        self.0.revision()
    }

    /// What the person gave, as JSON. **For helm's stdin and nothing else.**
    pub fn values(&self) -> Vec<u8> {
        match &self.0.0["config"] {
            given @ Value::Object(_) => given.to_string().into_bytes(),
            _ => b"{}".to_vec(),
        }
    }

    /// What helm said, without a value of these that looks secret: a template's error may
    /// quote one.
    pub fn hides(&self, said: &str) -> String {
        let mut secrets = Vec::new();
        secrets_of(&self.0.0["config"], false, &mut secrets);
        // The longest first: another may be a part of it.
        secrets.sort_by_key(|it| std::cmp::Reverse(it.len()));
        let hidden = secrets.iter().fold(said.to_owned(), |said, it| said.replace(&**it, MASK));
        excerpt(&clean(&hidden), LONG)
    }

    /// Its manifest against the one that was rendered.
    pub fn against(&self, rendered: &str) -> Differs {
        let (mut old, mut new) = (self.0.manifest(), documents(rendered));
        let mut differs = Differs::default();
        for side in [&mut old, &mut new] {
            differs.left_out += side.iter().filter(|it| it.object.is_none()).count();
            side.retain(|it| it.object.is_some());
            side.sort_by_key(Document::name);
        }
        let same = |all: &[Document], it: &Document| all.iter().any(|one| one.name() == it.name());
        let mut pairs: Vec<(Option<&Document>, Option<&Document>)> = new
            .iter()
            .map(|it| (old.iter().find(|one| one.name() == it.name()), Some(it)))
            .collect();
        pairs.extend(old.iter().filter(|it| !same(&new, it)).map(|it| (Some(it), None)));
        for (was, is) in pairs {
            differs.takes(was, is);
        }
        differs.kinds.sort();
        differs
    }
}

impl Differs {
    fn takes(&mut self, was: Option<&Document>, is: Option<&Document>) {
        self.objects += 1;
        let Some(any) = is.or(was) else { return };
        let nothing = Value::Null;
        let of = |it: Option<&Document>| it.and_then(|it| it.object.clone()).unwrap_or(Value::Null);
        let (before, after) = (of(was), of(is));
        self.secrets += usize::from([&before, &after].iter().any(|it| it["kind"] == "Secret"));
        let becomes = match (was, is) {
            (None, _) => Becomes::Made,
            (_, None) => Becomes::Deleted,
            _ if before == after => return,
            _ => Becomes::Changed,
        };
        self.changes += 1;
        if let Some((group, kind)) = any.kind() {
            let it = (becomes, group, kind);
            if !self.kinds.contains(&it) {
                self.kinds.push(it);
            }
        }
        let [_, kind, namespace, name] = any.name();
        let place = if namespace.is_empty() { name } else { format!("{namespace}/{name}") };
        let text = format!("# {kind} {place}");
        self.lines.push(Line { change: Change::Same, text: clean(&text) });
        let side = |it: &Value, other: &Value, side| match it {
            Value::Null => String::new(),
            _ => yaml::write(&Mask::beside(side, false).over(it, other)),
        };
        let other = if was.is_some() && is.is_some() { [&after, &before] } else { [&nothing; 2] };
        let text = [side(&before, other[0], "before"), side(&after, other[1], "after")];
        self.lines.extend(changed(&text[0], &text[1]));
    }

    /// `2 of 3 objects would change (+12 −3).`
    pub fn said(&self) -> String {
        let count = |change| self.lines.iter().filter(|it| it.change == change).count();
        let changes = match self.changes {
            0 => "Nothing in its objects would change: the chart renders what the release has."
                .to_owned(),
            changes => format!(
                "{changes} of {} object{} would change (+{} −{}).",
                self.objects,
                if self.objects == 1 { "" } else { "s" },
                count(Change::Added),
                count(Change::Removed)
            ),
        };
        match self.left_out {
            0 => changes,
            1 => changes + " 1 document couldn't be read whole and isn't compared.",
            many => {
                format!("{changes} {many} documents couldn't be read whole and aren't compared.")
            }
        }
    }
}

/// What a `Chart.yaml` says of its chart.
pub fn chart_of(text: &str) -> Chart {
    chart(&yaml::read(text).unwrap_or_default())
}

/// Every text that is under a name that looks secret, or beside one.
fn secrets_of<'a>(value: &'a Value, is_hidden: bool, found: &mut Vec<std::borrow::Cow<'a, str>>) {
    match value {
        Value::Object(map) => of_map(map, is_hidden, found),
        Value::Array(list) => list.iter().for_each(|it| secrets_of(it, is_hidden, found)),
        Value::String(text) if is_hidden => {
            // A text of several lines is quoted one by one.
            let lines = text.lines().map(str::trim).filter(|it| it.len() >= SHORTEST);
            found.extend(lines.map(Into::into));
        }
        Value::Number(number) if is_hidden => {
            found.push(number.to_string().into());
            found.retain(|it| it.len() >= SHORTEST);
        }
        _ => {}
    }
}

fn of_map<'a>(
    map: &'a Map<String, Value>,
    is_hidden: bool,
    found: &mut Vec<std::borrow::Cow<'a, str>>,
) {
    let names_one = map.get("name").and_then(Value::as_str).is_some_and(is_secret);
    for (key, value) in map {
        secrets_of(value, is_hidden || is_secret(key) || names_one && key == "value", found);
    }
}
