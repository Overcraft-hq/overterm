//! The vault's open tasks by note, and the dates a task says.

use std::time::SystemTime;

use jiff::civil::Date;

use crate::dates;
use crate::index::Index;
use crate::names;
use crate::parser::Task;

/// The days a task names, as the Tasks plugin writes them (`📅 2026-03-07`)
/// or Dataview (`[due:: 2026-03-07]`), and its text without them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dates {
    pub due: Option<Date>,
    pub scheduled: Option<Date>,
    pub start: Option<Date>,
    pub done: Option<Date>,
    pub text: String,
}

impl Dates {
    pub fn of(task: &str) -> Self {
        let mut out = Self { text: task.to_owned(), ..Self::default() };
        let Self { due, scheduled, start, done, text } = &mut out;
        let fields = [
            ('📅', "due", due),
            ('⏳', "scheduled", scheduled),
            ('🛫', "start", start),
            ('✅', "completion", done),
        ];
        for (sign, name, date) in fields {
            for found in [signed(text, sign), named(text, name)].into_iter().flatten() {
                *date = date.or(Some(found.date));
            }
            // From the end, so that the first's place stays.
            let places = [signed(text, sign), named(text, name)];
            let mut places: Vec<_> = places.into_iter().flatten().collect();
            places.sort_by_key(|found| std::cmp::Reverse(found.start));
            for found in places {
                text.replace_range(found.start..found.end, "");
            }
        }
        out.text = out.text.trim().to_owned();
        out
    }

    /// Of an open task: its day is over.
    pub fn is_overdue(&self, today: Date) -> bool {
        self.due.is_some_and(|due| due < today)
    }

    /// What its row says: `done Mar 6`, `due today`, `scheduled Jan 2, 2027`.
    pub fn label(&self, is_done: bool, today: Date) -> Option<String> {
        let (word, date) = None
            .or(self.done.filter(|_| is_done).map(|date| ("done", date)))
            .or(self.due.map(|date| ("due", date)))
            .or(self.scheduled.map(|date| ("scheduled", date)))?;
        Some(format!("{word} {}", dates::short(date, today)))
    }
}

/// A date said in a task, with the spaces before it.
struct Said {
    start: usize,
    end: usize,
    date: Date,
}

impl Said {
    fn new(text: &str, start: usize, end: usize, date: Date) -> Self {
        Self { start: text[..start].trim_end().len(), end, date }
    }
}

/// `📅 2026-03-07`.
fn signed(text: &str, sign: char) -> Option<Said> {
    text.match_indices(sign).find_map(|(at, sign)| {
        let after = &text[at + sign.len()..];
        let date = after.trim_start_matches('\u{fe0f}').trim_start();
        let end = text.len() - date.len() + 10;
        Some(Said::new(text, at, end, day(date.get(..10)?)?))
    })
}

/// `[due:: 2026-03-07]`, or in round brackets, where Dataview hides the name.
fn named(text: &str, name: &str) -> Option<Said> {
    text.match_indices(['[', '(']).find_map(|(at, _)| {
        let inside = &text[at + 1..];
        let head = inside.get(..name.len()).filter(|head| head.eq_ignore_ascii_case(name))?;
        let date = inside[head.len()..].strip_prefix("::")?.trim_start();
        let after = date.get(10..)?.trim_start();
        let end = text.len() - after.strip_prefix([']', ')'])?.len();
        Some(Said::new(text, at, end, day(&date[..10])?))
    })
}

fn day(text: &str) -> Option<Date> {
    dates::day(text, "YYYY-MM-DD")
}

/// A note with open tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<'a> {
    pub path: &'a str,
    /// Its first heading, else its name.
    pub title: &'a str,
    pub modified: SystemTime,
    pub tasks: Vec<&'a Task>,
}

/// How many notes a list shows before it is asked for all.
pub const SHOWN: usize = 60;

/// Every note with an open task, the last changed first. A task crossed out,
/// `- [-]`, is not open.
pub fn open(index: &Index) -> Vec<Group<'_>> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    for path in index.notes() {
        let Some(note) = index.note(path) else { continue };
        let is_open = |task: &&Task| !task.is_done() && task.status != '-';
        let tasks: Vec<&Task> = note.tasks.iter().filter(is_open).collect();
        if !tasks.is_empty() {
            let title = note.title().unwrap_or_else(|| names::stem(path));
            let modified = index.facts(path).map_or(SystemTime::UNIX_EPOCH, |it| it.modified);
            groups.push(Group { path, title, modified, tasks });
        }
    }
    groups.sort_by(|one, other| {
        other.modified.cmp(&one.modified).then_with(|| one.path.cmp(other.path))
    });
    groups
}

/// The tasks that have every word of `query`; all of a note that has them in
/// its title or path. Case and accents aside.
pub fn filtered<'a>(groups: &[Group<'a>], query: &str) -> Vec<Group<'a>> {
    let words: Vec<String> = query.split_whitespace().map(names::plain).collect();
    let holds = |text: &str| {
        let text = names::plain(text);
        words.iter().all(|word| text.contains(word))
    };
    let narrowed = groups.iter().filter_map(|group| {
        let mut group = group.clone();
        if !holds(&format!("{} {}", group.title, group.path)) {
            group.tasks.retain(|task| holds(&task.text));
        }
        (!group.tasks.is_empty()).then_some(group)
    });
    narrowed.collect()
}

/// What a list of `shown` notes says of the others.
pub fn more(shown: usize, all: usize) -> Option<String> {
    match all.checked_sub(shown)? {
        0 => None,
        1 => Some("1 more note with open tasks".to_owned()),
        rest => Some(format!("{rest} more notes with open tasks")),
    }
}
