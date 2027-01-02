//! What stands under the tree, as Obsidian has it beside a note: what links to
//! it and what it links to, its headings, the vault's tags, and tasks. All of it
//! is the index's: nothing is read for it.

use std::collections::HashSet;

use jiff::civil::Date;
use overterm_notes::index::Index;
use overterm_notes::names::{self, Order};
use overterm_notes::parser::Task;
use overterm_notes::tasks::{self, Dates};
use overterm_notes::vault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Links,
    Outline,
    Tags,
    Tasks,
}

impl Side {
    pub const ALL: [Self; 4] = [Self::Links, Self::Outline, Self::Tags, Self::Tasks];

    pub fn name(self) -> &'static str {
        match self {
            Self::Links => "Backlinks",
            Self::Outline => "Outline",
            Self::Tags => "Tags",
            Self::Tasks => "Tasks",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SideLine {
    /// The note it is about, when that isn't the one in front.
    Subject(String),
    Title(&'static str),
    Says(&'static str),
    /// A note that links here, and the line that does.
    From {
        path: String,
        title: String,
        says: String,
        line: usize,
    },
    To {
        path: String,
        title: String,
    },
    /// A name that no note has yet.
    Unwritten(String),
    Heading {
        text: String,
        depth: usize,
        line: usize,
    },
    Tag {
        tag: String,
        depth: usize,
        count: usize,
        is_picked: bool,
    },
    /// A note with open tasks.
    Group {
        path: String,
        title: String,
        folder: String,
        count: usize,
        is_open: bool,
    },
    Task(TaskLine),
    More(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskLine {
    pub path: String,
    pub line: usize,
    /// As the note has it: the line may be another by the time it is ticked.
    pub words: String,
    /// Without its dates.
    pub text: String,
    pub date: Option<String>,
    pub is_overdue: bool,
    pub is_done: bool,
}

/// What the lines are about, and how the person has them.
#[derive(Clone, Debug, Default)]
pub struct Asked<'a> {
    /// The note in front, else the last one that was.
    pub subject: Option<&'a str>,
    pub is_in_front: bool,
    pub tag: Option<&'a str>,
    /// The vault's tasks, not the note's.
    pub is_vaults: bool,
    pub query: &'a str,
    pub folded: Option<&'a HashSet<String>>,
    /// Every note with tasks, however many.
    pub all: bool,
}

pub fn lines(side: Side, index: &Index, asked: &Asked<'_>, today: Date) -> Vec<SideLine> {
    // One that went from the vault since is nobody's.
    let subject = asked.subject.filter(|it| asked.is_in_front || index.note(it).is_some());
    let mut lines = Vec::new();
    let is_about_one =
        matches!(side, Side::Links | Side::Outline) || (side == Side::Tasks && !asked.is_vaults);
    if let Some(path) = subject.filter(|_| is_about_one && !asked.is_in_front) {
        lines.push(SideLine::Subject(path.to_owned()));
    }
    match side {
        Side::Links => links(index, subject, &mut lines),
        Side::Outline => outline(index, subject, &mut lines),
        Side::Tags => tags(index, asked.tag, &mut lines),
        Side::Tasks => match subject.filter(|_| !asked.is_vaults) {
            Some(path) => {
                let all = index.note(path).map(|it| it.tasks.as_slice()).unwrap_or_default();
                if all.is_empty() {
                    lines.push(SideLine::Says("No tasks in this note"));
                }
                lines.extend(all.iter().map(|it| task(path, it, today)));
            }
            None => {
                if !asked.is_vaults {
                    lines.push(SideLine::Says("No note open — the vault’s open tasks"));
                }
                vaults(index, asked, today, &mut lines);
            }
        },
    }
    lines
}

fn links(index: &Index, subject: Option<&str>, lines: &mut Vec<SideLine>) {
    let Some(path) = subject else {
        return lines.push(SideLine::Says("Open a note to see what links to it"));
    };
    let from = index.backlinks(path);
    if from.is_empty() {
        lines.push(SideLine::Says("No links to this note"));
    } else {
        lines.push(SideLine::Title("Linked from"));
        // Two links on one line are one line.
        let mut seen = HashSet::new();
        let from = from.iter().filter(|it| seen.insert((it.source, it.link.line)));
        lines.extend(from.map(|it| SideLine::From {
            path: it.source.to_owned(),
            title: vault::title(it.source).to_owned(),
            says: it.link.context.trim().to_owned(),
            line: it.link.line,
        }));
    }
    let to = index.outgoing(path);
    if !to.written.is_empty() || !to.unwritten.is_empty() {
        lines.push(SideLine::Title("Links to"));
        let written = to
            .written
            .iter()
            .map(|it| SideLine::To { path: (*it).to_owned(), title: vault::title(it).to_owned() });
        lines.extend(written);
        lines.extend(to.unwritten.iter().map(|it| SideLine::Unwritten((*it).to_owned())));
    }
}

fn outline(index: &Index, subject: Option<&str>, lines: &mut Vec<SideLine>) {
    let Some(note) = subject.and_then(|it| index.note(it)) else {
        return lines.push(SideLine::Says("Open a note to see its outline"));
    };
    let Some(top) = note.headings.iter().map(|it| it.level).min() else {
        return lines.push(SideLine::Says("No headings"));
    };
    lines.extend(note.headings.iter().map(|it| SideLine::Heading {
        text: it.text.clone(),
        depth: it.level - top,
        line: it.line,
    }));
}

fn tags(index: &Index, picked: Option<&str>, lines: &mut Vec<SideLine>) {
    let mut all = index.tags();
    if all.is_empty() {
        return lines.push(SideLine::Says("No tags in this vault"));
    }
    all.sort_by_cached_key(|(tag, _)| Order::of(tag));
    let picked = picked.map(names::key);
    lines.extend(all.into_iter().map(|(tag, count)| SideLine::Tag {
        depth: tag.matches('/').count(),
        is_picked: picked.as_deref() == Some(&*names::key(&tag)),
        tag,
        count,
    }));
}

fn vaults(index: &Index, asked: &Asked<'_>, today: Date, lines: &mut Vec<SideLine>) {
    let every = tasks::filtered(&tasks::open(index), asked.query);
    let shown = if asked.all { every.len() } else { every.len().min(tasks::SHOWN) };
    if every.is_empty() {
        let is_all = asked.query.trim().is_empty();
        let says = if is_all { "No open tasks" } else { "No open tasks match" };
        lines.push(SideLine::Says(says));
    }
    for group in &every[..shown] {
        let is_open = !asked.folded.is_some_and(|it| it.contains(group.path));
        lines.push(SideLine::Group {
            path: group.path.to_owned(),
            title: group.title.to_owned(),
            folder: names::folder(group.path).to_owned(),
            count: group.tasks.len(),
            is_open,
        });
        if is_open {
            lines.extend(group.tasks.iter().map(|it| task(group.path, it, today)));
        }
    }
    lines.extend(tasks::more(shown, every.len()).map(SideLine::More));
}

fn task(path: &str, task: &Task, today: Date) -> SideLine {
    let dates = Dates::of(&task.text);
    let is_done = task.is_done();
    SideLine::Task(TaskLine {
        path: path.to_owned(),
        line: task.line,
        words: task.text.clone(),
        date: dates.label(is_done, today),
        is_overdue: !is_done && dates.is_overdue(today),
        text: dates.text,
        is_done,
    })
}
