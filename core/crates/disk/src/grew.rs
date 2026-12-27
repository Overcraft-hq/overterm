//! What grew since an earlier moment: checkpoints of the sizes by checkout and
//! class, tool and agent, and the lines between two of them.
//!
//! A checkpoint is made of readings that were made anyway; nothing is walked
//! for it. It has no folder's name below a class. A line says two readings of
//! the same thing, never why.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp, ToSpan, ZonedDateTime};
use serde_json::{Map, Value, json};

use crate::agents::PARTS;
use crate::caches::{Clean, List, Row};
use crate::checkout::{Checkout, Figures};
use crate::files;
use crate::history::{self, KEPT_FOR, THRESHOLD};
use crate::rules::Class;
use crate::space::Space;
use crate::text;

/// In the folder that Disk keeps its files in.
pub const FILE: &str = "checkpoints.json";
/// One an hour at most: a newer one within it takes the last one's place.
pub const EVERY: SignedDuration = SignedDuration::from_hours(1);
/// After so long only the last one of each day stays.
const HOURLY_FOR: SignedDuration = SignedDuration::from_hours(48);
/// 48 hours and 88 days fit.
const MOST: usize = 150;
/// So many checkouts, tools, agents of one are kept, the largest.
const MOST_CHECKOUTS: usize = 200;
const MOST_PARTS: usize = 100;

/// The classes of a checkpoint, by the names they are written with.
const CLASSES: [(Class, &str, &str); 5] = [
    (Class::Build, "build", "Build output"),
    (Class::Dependencies, "dependencies", "Dependencies"),
    (Class::Cache, "cache", "Cache"),
    (Class::Source, "source", "Source and git"),
    (Class::NotRecognised, "other", "Other"),
];

fn title(class: Class) -> &'static str {
    CLASSES.iter().find(|one| one.0 == class).map_or(class.title(), |one| one.2)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sizes {
    pub path: PathBuf,
    /// `repository · branch`, as a list says it.
    pub name: String,
    pub by_class: BTreeMap<Class, u64>,
    pub total: u64,
}

/// A tool's or an agent's, by its row's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub at: Timestamp,
    pub checkouts: Vec<Sizes>,
    /// `None`: they weren't all measured then.
    pub tools: Option<Vec<Part>>,
    pub agents: Option<Vec<Part>>,
    /// What is used and isn't listed; `None`: not everything was read.
    pub elsewhere: Option<u64>,
}

impl Checkpoint {
    /// Of the checkouts that were read whole and didn't change since; of `only`
    /// those where it is given. The rest is set by who measured it.
    pub fn of(
        known: &[Checkout],
        figures: &HashMap<PathBuf, Figures>,
        only: Option<&HashSet<PathBuf>>,
        at: Timestamp,
    ) -> Self {
        let sizes = |checkout: &Checkout| {
            let figures = figures.get(&checkout.path)?;
            // One cut short would read as shrinking.
            let is_whole = !figures.is_partial && !figures.is_stale && figures.kept.is_none();
            let (repository, name) = (checkout.repository_name(), checkout.name());
            is_whole.then(|| Sizes {
                path: checkout.path.clone(),
                name: if repository == name { name } else { format!("{repository} · {name}") },
                by_class: figures.by_class.clone(),
                total: figures.size,
            })
        };
        let wanted = known.iter().filter(|one| only.is_none_or(|only| only.contains(&one.path)));
        Self {
            at,
            checkouts: wanted.filter_map(sizes).collect(),
            tools: None,
            agents: None,
            elsewhere: None,
        }
    }

    /// With the tools' caches, once all are measured. One of which only a part
    /// was read, or that couldn't be, has no line: it would seem to shrink.
    #[must_use]
    pub fn with_tools(mut self, list: &List) -> Self {
        let is_told = |row: &&Row| row.is_whole() && !matches!(row.cache.clean, Clean::Look(_));
        let part = |row: &Row| {
            let (id, name) = (row.cache.id.clone(), row.cache.name.clone());
            row.size.map(|size| Part { id, name, size })
        };
        self.tools = Some(list.rows().iter().filter(is_told).filter_map(part).collect());
        self
    }

    /// With what each agent keeps, in one sum: nothing says whose transcripts
    /// grew. Not where one of them wasn't read whole.
    #[must_use]
    pub fn with_agents(mut self, list: &List) -> Self {
        let mut parts = Vec::new();
        for (id, name) in PARTS {
            let is_its = |row: &&Row| row.cache.id.strip_prefix(id).is_some_and(is_after_colon);
            let mut rows = list.rows().iter().filter(is_its).peekable();
            if rows.peek().is_none() {
                continue;
            }
            let sum = rows.map(|row| row.size.filter(|_| row.is_whole())).sum::<Option<u64>>();
            let Some(size) = sum else { return self };
            parts.push(Part { id: id.to_owned(), name: name.to_owned(), size });
        }
        self.agents = Some(parts);
        self
    }

    /// With what else is used on the disk: known only once the tools and every
    /// checkout, of which there are `known`, are in it.
    #[must_use]
    pub fn with_rest(mut self, space: &Space, tools: &List, known: usize) -> Self {
        if self.tools.is_some() && known > 0 && self.checkouts.len() == known {
            let checkouts: u64 = self.checkouts.iter().map(|one| one.total).sum();
            self.elsewhere = Some(space.elsewhere(checkouts + tools.listed()));
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.checkouts.is_empty()
            && self.tools.is_none()
            && self.agents.is_none()
            && self.elsewhere.is_none()
    }

    /// `newer` laid over this one: what it didn't read stays.
    fn with(&self, newer: Self) -> Self {
        let read: HashSet<PathBuf> = newer.checkouts.iter().map(|one| one.path.clone()).collect();
        let old = self.checkouts.iter().filter(|one| !read.contains(&one.path)).cloned();
        Self {
            at: newer.at,
            checkouts: newer.checkouts.into_iter().chain(old).collect(),
            tools: newer.tools.or_else(|| self.tools.clone()),
            agents: newer.agents.or_else(|| self.agents.clone()),
            elsewhere: newer.elsewhere.or(self.elsewhere),
        }
    }

    fn bounded(mut self) -> Self {
        if self.checkouts.len() > MOST_CHECKOUTS {
            self.checkouts.sort_by_key(|one| Reverse(one.total));
            self.checkouts.truncate(MOST_CHECKOUTS);
        }
        for parts in [&mut self.tools, &mut self.agents].into_iter().flatten() {
            if parts.len() > MOST_PARTS {
                parts.sort_by_key(|one| Reverse(one.size));
                parts.truncate(MOST_PARTS);
            }
        }
        self
    }

    fn json(&self) -> Value {
        let checkout = |one: &Sizes| {
            let sizes = CLASSES.iter().map(|(class, key, _)| {
                ((*key).to_owned(), one.by_class.get(class).copied().unwrap_or(0).into())
            });
            let sizes: Map<String, Value> = sizes.collect();
            let path = one.path.to_str()?;
            Some(json!({"path": path, "name": one.name, "classes": sizes, "total": one.total}))
        };
        let part = |one: &Part| json!({"id": one.id, "name": one.name, "bytes": one.size});
        let checkouts: Vec<Value> = self.checkouts.iter().filter_map(checkout).collect();
        let mut all = Map::new();
        all.insert("date".into(), files::time(self.at));
        all.insert("checkouts".into(), checkouts.into());
        for (key, parts) in [("tools", &self.tools), ("agents", &self.agents)] {
            if let Some(parts) = parts {
                all.insert(key.into(), parts.iter().map(part).collect::<Vec<_>>().into());
            }
        }
        if let Some(size) = self.elsewhere {
            all.insert("elsewhere".into(), size.into());
        }
        all.into()
    }

    fn read(json: &Value) -> Option<Self> {
        let text = |json: &Value, key: &str| Some(json.get(key)?.as_str()?.to_owned());
        let checkout = |json: &Value| {
            let sizes = json.get("classes")?;
            let sizes = CLASSES
                .iter()
                .filter_map(|(class, key, _)| Some((*class, sizes.get(key)?.as_u64()?)));
            Some(Sizes {
                path: text(json, "path")?.into(),
                name: text(json, "name")?,
                by_class: sizes.filter(|(_, size)| *size > 0).collect(),
                total: json.get("total")?.as_u64()?,
            })
        };
        let part = |json: &Value| {
            let size = json.get("bytes")?.as_u64()?;
            Some(Part { id: text(json, "id")?, name: text(json, "name")?, size })
        };
        let parts = |key: &str| Some(json.get(key)?.as_array()?.iter().filter_map(part).collect());
        Some(Self {
            at: files::time_of(json.get("date")?)?,
            checkouts: json.get("checkouts")?.as_array()?.iter().filter_map(checkout).collect(),
            tools: parts("tools"),
            agents: parts("agents"),
            elsewhere: json.get("elsewhere").and_then(Value::as_u64),
        })
    }
}

fn is_after_colon(rest: &str) -> bool {
    rest.starts_with(':')
}

/// Those that are kept, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checkpoints {
    list: Vec<Checkpoint>,
}

impl Checkpoints {
    pub fn load(folder: &Path, now: &ZonedDateTime) -> Self {
        let mut list = files::list(&folder.join(FILE), Checkpoint::read);
        list.sort_by_key(|one| one.at);
        let mut all = Self { list };
        all.prune(now);
        all
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        files::write(&folder.join(FILE), self.list.iter().map(Checkpoint::json).collect())
    }

    /// The person doesn't want them kept: the file goes.
    pub fn forget(folder: &Path) -> io::Result<()> {
        files::remove(&folder.join(FILE))
    }

    pub fn list(&self) -> &[Checkpoint] {
        &self.list
    }

    /// Adds one, or lays it over the last where that is less than an hour old.
    /// Whether there is something new to save. The days are those of `now`'s
    /// time zone.
    pub fn add(&mut self, new: Checkpoint, now: &ZonedDateTime) -> bool {
        if new.is_empty() {
            return false;
        }
        let new = new.bounded();
        match self.list.last_mut().filter(|last| new.at.duration_since(last.at) < EVERY) {
            Some(last) => {
                let both = last.with(new);
                if (Checkpoint { at: last.at, ..both.clone() }) == *last {
                    return false;
                }
                *last = both;
            }
            None => self.list.push(new),
        }
        self.list.sort_by_key(|one| one.at);
        self.prune(now);
        true
    }

    fn prune(&mut self, now: &ZonedDateTime) {
        let mut days = HashSet::new();
        let mut left = Vec::new();
        for one in std::mem::take(&mut self.list).into_iter().rev() {
            let age = now.timestamp().duration_since(one.at);
            let day = one.at.to_zoned_datetime(now.time_zone().clone()).date();
            if age <= HOURLY_FOR || (age <= KEPT_FOR && days.insert(day)) {
                left.push(one);
            }
        }
        left.truncate(MOST);
        left.reverse();
        self.list = left;
    }

    /// The one that is compared with where the person picked none.
    pub fn baseline(&self, now: Timestamp) -> Option<&Checkpoint> {
        let until = self.list.partition_point(|one| one.at <= now);
        history::baseline(&self.list[..until], |one| one.at, now)
    }

    /// The one before or after `at`, or why there is none.
    pub fn step(&self, at: Timestamp, is_later: bool) -> Result<&Checkpoint, &'static str> {
        let place = self.list.iter().position(|one| one.at == at).ok_or(NONE)?;
        let next = if is_later { place.checked_add(1) } else { place.checked_sub(1) };
        next.and_then(|next| self.list.get(next)).ok_or(if is_later {
            "Already the latest checkpoint"
        } else {
            "Already the earliest checkpoint kept"
        })
    }
}

pub const NONE: &str = "No checkpoint yet: one is kept when the page closes after reading your \
                        checkouts — sizes by checkout and class, at most one an hour, for 90 days.";

/// What a line is about, and where it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// `None`: all of it, which wasn't listed before.
    Checkout {
        path: PathBuf,
        class: Option<Class>,
    },
    Tool(String),
    Agent(String),
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub subject: Subject,
    /// `app · main — Build output`, `Docker build cache`.
    pub name: String,
    /// `None`: it wasn't listed then.
    pub before: Option<u64>,
    pub now: u64,
}

impl Line {
    pub fn delta(&self) -> Option<i64> {
        let before = self.before?;
        Some(self.now.cast_signed().saturating_sub(before.cast_signed()))
    }

    /// As it is copied.
    pub fn copied(&self) -> String {
        let change = self.delta().map_or_else(|| "not listed then".to_owned(), text::change);
        format!("{}\t{change}", self.name)
    }

    fn if_moved(self) -> Option<Self> {
        self.delta().is_some_and(|delta| delta.unsigned_abs() >= THRESHOLD).then_some(self)
    }
}

/// The lines between two checkpoints: what moved, the largest growth first;
/// then what is listed now and wasn't then, with its size alone. What isn't
/// listed now is left out: it may be there all the same.
pub fn lines(now: &Checkpoint, then: &Checkpoint) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut unlisted = Vec::new();
    let mut unlist = |subject, name: &str, now| {
        if now >= THRESHOLD {
            unlisted.push(Line { subject, name: name.to_owned(), before: None, now });
        }
    };
    let before: HashMap<&Path, &Sizes> =
        then.checkouts.iter().map(|one| (one.path.as_path(), one)).collect();
    for one in &now.checkouts {
        let Some(old) = before.get(one.path.as_path()) else {
            let subject = Subject::Checkout { path: one.path.clone(), class: None };
            unlist(subject, &one.name, one.total);
            continue;
        };
        let size = |sizes: &Sizes, class| sizes.by_class.get(&class).copied().unwrap_or(0);
        lines.extend(CLASSES.iter().filter_map(|(class, _, title)| {
            let line = Line {
                subject: Subject::Checkout { path: one.path.clone(), class: Some(*class) },
                name: format!("{} — {title}", one.name),
                before: Some(size(old, *class)),
                now: size(one, *class),
            };
            line.if_moved()
        }));
    }
    for is_tool in [true, false] {
        let (now, then) =
            if is_tool { (&now.tools, &then.tools) } else { (&now.agents, &then.agents) };
        let (Some(now), Some(then)) = (now, then) else { continue };
        for one in now {
            let id = one.id.clone();
            let subject = if is_tool { Subject::Tool(id) } else { Subject::Agent(id) };
            let Some(old) = then.iter().find(|old| old.id == one.id) else {
                unlist(subject, &one.name, one.size);
                continue;
            };
            let before = Some(old.size);
            let line = Line { subject, name: one.name.clone(), before, now: one.size };
            lines.extend(line.if_moved());
        }
    }
    if let (Some(now), Some(before)) = (now.elsewhere, then.elsewhere) {
        let name = "Elsewhere — not read".to_owned();
        let line = Line { subject: Subject::Elsewhere, name, before: Some(before), now };
        lines.extend(line.if_moved());
    }
    lines.sort_by(|a, b| b.delta().cmp(&a.delta()).then_with(|| a.name.cmp(&b.name)));
    unlisted.sort_by_key(|line| Reverse(line.now));
    lines.append(&mut unlisted);
    lines
}

/// `since yesterday`, `since today 09:12`, `since Dec 1`; in `now`'s time zone.
pub fn since(at: Timestamp, now: &ZonedDateTime) -> String {
    let at = at.to_zoned_datetime(now.time_zone().clone());
    if at.date() == now.date() {
        return format!("since today {}", at.strftime("%H:%M"));
    }
    if now.date().checked_sub(1.day()).is_ok_and(|yesterday| at.date() == yesterday) {
        return "since yesterday".to_owned();
    }
    format!("since {}", day(&at))
}

/// `Dec 1`.
pub fn day(at: &ZonedDateTime) -> String {
    at.strftime("%b %-d").to_string()
}

/// One sentence of all lines: the class that grew most over all checkouts,
/// `+9.1 GB of build output since yesterday`; else the tool or agent that did;
/// else that nothing did.
pub fn summary(lines: &[Line], since_when: Timestamp, now: &ZonedDateTime) -> String {
    let when = since(since_when, now);
    let least = THRESHOLD.cast_signed();
    let mut classes: BTreeMap<Class, i64> = BTreeMap::new();
    let mut other: Option<(i64, &str)> = None;
    for line in lines {
        let Some(delta) = line.delta() else { continue };
        match &line.subject {
            Subject::Checkout { class: Some(class), .. } => {
                *classes.entry(*class).or_default() += delta;
            }
            _ if other.is_none_or(|(most, _)| delta > most) => other = Some((delta, &line.name)),
            _ => {}
        }
    }
    let other = other.filter(|(delta, _)| *delta >= least);
    let class = classes
        .into_iter()
        .filter(|(_, delta)| *delta >= least)
        .max_by_key(|(class, delta)| (*delta, Reverse(*class)));
    match (class, other) {
        (Some((class, delta)), other) if other.is_none_or(|(most, _)| delta >= most) => {
            let class = title(class).to_lowercase();
            format!("{} of {class} {when}", text::change(delta))
        }
        (_, Some((delta, name))) => format!("{name} {} {when}", text::change(delta)),
        _ => {
            let least = text::size(THRESHOLD);
            if lines.iter().any(|line| line.delta().is_some()) {
                format!("Nothing grew by {least} or more {when} — some shrank")
            } else {
                format!("Nothing grew or shrank by {least} or more {when}")
            }
        }
    }
}

#[cfg(test)]
mod tests;
