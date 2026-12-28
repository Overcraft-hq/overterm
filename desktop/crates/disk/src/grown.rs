//! What Grew: now against an earlier checkpoint. One is taken of what the page has
//! read anyway, when it stops looking at it; nothing is walked for it. It says two
//! readings of the same thing, and never why.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{App, ClickEvent, Context, Window, prelude::*};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use overterm_disk::caches::List;
use overterm_disk::checkouts::Id;
use overterm_disk::grew::{self, Checkpoint, Checkpoints, Line, Subject};
use overterm_disk::history::THRESHOLD;
use overterm_disk::meter::Meter;
use overterm_disk::text;
use overterm_resource_list::{self as parts, Cell};
use overterm_window::{Entry, MenuItem};
use serde::{Deserialize, Serialize};

use crate::compared::sweep;
use crate::making::{At, Row};
use crate::page::{DiskPage, Scope};
use crate::rows::Section;

/// What was measured longer ago is no part of a checkpoint of now.
const FRESH: SignedDuration = SignedDuration::from_hours(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum GrewColumn {
    Name,
    Then,
    Now,
    Change,
}

/// The app's checkpoints: read from their file once, by the first who asks.
#[derive(Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<Option<Checkpoints>>>);

impl Kept {
    /// Reads and writes a file.
    fn with<R>(
        &self,
        (folder, keeps): (&Path, bool),
        now: &ZonedDateTime,
        does: impl FnOnce(&mut Checkpoints) -> R,
    ) -> R {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let load = || if keeps { Checkpoints::load(folder, now) } else { Checkpoints::default() };
        does(kept.get_or_insert_with(load))
    }

    /// Whether it is news.
    pub fn take(&self, new: Checkpoint, folder: &Path, keeps: bool) -> bool {
        let now = ZonedDateTime::now();
        self.with((folder, keeps), &now, |all| {
            let is_news = all.add(new, &now);
            // Without the person's wish it lasts as long as this run.
            let _ = match (keeps, is_news) {
                (true, true) => all.save(folder),
                (true, false) => Ok(()),
                (false, _) => Checkpoints::forget(folder),
            };
            sweep(folder, keeps);
            is_news
        })
    }

    pub fn list(&self, folder: &Path, keeps: bool) -> Checkpoints {
        self.with((folder, keeps), &ZonedDateTime::now(), |all| all.clone())
    }
}

/// What the lines are compared with.
#[derive(Clone, Debug)]
pub(crate) struct Grown {
    pub since: Timestamp,
    pub summary: String,
    pub kept: Checkpoints,
}

/// `now` against the one that was picked, else the newest that is a day old, else
/// the oldest. `None`: there is none yet.
pub(crate) fn grown(
    now: &Checkpoint,
    kept: Checkpoints,
    picked: Option<Timestamp>,
) -> Option<(Grown, Vec<Line>)> {
    let picked = kept.list().iter().find(|it| Some(it.at) == picked);
    let then = picked.or_else(|| kept.baseline(now.at))?;
    let lines = grew::lines(now, then);
    let since = then.at;
    let summary = grew::summary(&lines, since, &now.at.to_zoned_datetime(TimeZone::system()));
    Some((Grown { since, summary, kept }, lines))
}

/// `Dec 1 09:12`.
fn day(at: Timestamp) -> String {
    let at = at.to_zoned_datetime(TimeZone::system());
    format!("{} {}", grew::day(&at), at.strftime("%H:%M"))
}

/// What a meter has, where all of it was measured in the last hour.
fn fresh(meter: &Meter, now: Timestamp) -> Option<List> {
    let is_fresh = meter.measured().is_some_and(|at| now.duration_since(at) <= FRESH);
    (is_fresh && !meter.is_measuring()).then(|| meter.list())
}

impl DiskPage {
    /// Keeps what was read whole, before nobody looks at it any more.
    pub(crate) fn take(&self, cx: &mut Context<Self>) {
        let is_followed = matches!(self.section, Section::Checkouts | Section::Grew);
        if !is_followed || self.made().is_none() {
            return;
        }
        let only: HashSet<PathBuf> = self.wanted();
        let (counts, known) = (self.counts(), self.known.clone());
        let now = Timestamp::now();
        let tools = fresh(&self.reads.meter, now);
        let agents = fresh(&self.reads.agents, now);
        let space = self.reads.guard.volumes().first().map(|it| it.space);
        let (checkpoints, folder) = (self.reads.checkpoints.clone(), self.reads.kept.clone());
        let keeps = self.wished.history;
        let taken = cx.background_executor().spawn(async move {
            let figures = counts.iter().map(|(path, it)| (path.clone(), it.figures.clone()));
            let mut new = Checkpoint::of(&known, &figures.collect(), Some(&only), now);
            if let Some(tools) = &tools {
                new = new.with_tools(tools);
                if let Some(space) = &space {
                    new = new.with_rest(space, tools, known.len());
                }
            }
            if let Some(agents) = &agents {
                new = new.with_agents(agents);
            }
            checkpoints.take(new, &folder, keeps)
        });
        // To its end, even where the page goes away meanwhile.
        let taking = cx.spawn(async move |this, cx| {
            if taken.await {
                let _ = this.update(cx, |it, cx| it.make(cx));
            }
        });
        taking.detach();
    }

    pub(crate) fn grown(&self) -> Option<&Grown> {
        self.made()?.grown.as_ref()
    }

    /// `<` and `>`.
    pub(crate) fn step_checkpoint(&mut self, is_later: bool, cx: &mut Context<Self>) {
        if self.section != Section::Grew {
            return self.refuse("< and > pick What Grew’s checkpoint (6)", cx);
        }
        let Some(grown) = self.grown() else { return self.refuse(grew::NONE, cx) };
        match grown.kept.step(grown.since, is_later).map(|it| it.at) {
            Ok(at) => self.compare_with(at, cx),
            Err(why) => self.refuse(why, cx),
        }
    }

    pub(crate) fn compare_with(&mut self, at: Timestamp, cx: &mut Context<Self>) {
        self.since = Some(at);
        self.done = Some(format!("Compared with {}", day(at)));
        self.make(cx);
        cx.notify();
    }

    pub(crate) fn since_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let since = self.grown().map(|it| format!("Since {}", day(it.since)));
        let words = since.unwrap_or_else(|| "No checkpoint".to_owned());
        let open = cx.listener(|this, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let Some(grown) = this.grown() else { return this.refuse(grew::NONE, cx) };
            let page = cx.entity().downgrade();
            let entry = |it: &Checkpoint| {
                let (page, at) = (page.clone(), it.at);
                let does = move |_: &mut Window, cx: &mut App| {
                    let _ = page.update(cx, |it, cx| it.compare_with(at, cx));
                };
                Entry::from(MenuItem::new(day(at), does).checked(at == grown.since))
            };
            let entries: Vec<Entry> = grown.kept.list().iter().rev().map(entry).collect();
            let at = event.position();
            this.with_window(window, cx, move |it, window, cx| {
                it.open_menu(entries, at, window, cx);
            });
        });
        let help = "The checkpoint compared with — < earlier, > later. One is kept when the page \
                    closes, at most one an hour, for 90 days";
        parts::choice("since", words, help, &self.theme).on_click(open)
    }

    /// Where a line is read.
    pub(crate) fn show_subject(&mut self, subject: &Subject, cx: &mut Context<Self>) {
        match subject {
            Subject::Checkout { path, .. } => self.show_checkout(path.clone(), cx),
            Subject::Tool(id) => self.show_row(Section::Tools, At::Tool(id.clone()), cx),
            Subject::Agent(_) => self.go(Section::Agents, cx),
            Subject::Elsewhere => self.go(Section::Volume, cx),
        }
    }

    /// On its own row in Checkouts, whatever hid it there.
    pub(crate) fn show_checkout(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.scope = Scope::Computer;
        self.folded.clear();
        self.show_row(Section::Checkouts, At::Checkout(Id::Checkout { path, group: None }), cx);
    }

    pub(crate) fn show_row(&mut self, section: Section, row: At, cx: &mut Context<Self>) {
        self.go(section, cx);
        self.set_filter("", cx);
        self.choose_next = Some(row);
        self.look(cx);
        cx.notify();
    }

    pub(crate) fn subject_title(subject: &Subject) -> &'static str {
        match subject {
            Subject::Checkout { .. } => "Show in Checkouts",
            Subject::Tool(_) => "Show in Tools",
            Subject::Agent(_) => "Show in Agents",
            Subject::Elsewhere => "Show Volume",
        }
    }

    pub(crate) fn chosen_subject(&self) -> Option<Subject> {
        match self.chosen_rows()[..] {
            [Row::Grew(line)] => Some(line.subject.clone()),
            _ => None,
        }
    }
}

pub(crate) fn words(line: &Line, column: GrewColumn) -> String {
    match column {
        GrewColumn::Name => line.name.clone(),
        GrewColumn::Then => line.before.map_or_else(|| "not listed".to_owned(), text::size),
        GrewColumn::Now => text::size(line.now),
        GrewColumn::Change => line.delta().map_or_else(|| "—".to_owned(), text::change),
    }
}

impl DiskPage {
    pub(crate) fn grew_cell(&self, line: &Line, column: GrewColumn) -> Cell {
        let theme = &self.theme;
        let cell = Cell::words(words(line, column));
        match (column, line.delta()) {
            (GrewColumn::Name, _) => cell.color(theme.text).help(line.name.clone()),
            (GrewColumn::Now, _) => cell.color(theme.text),
            (GrewColumn::Change, None) => {
                let help = "Not listed at the checkpoint: its size now, no change said";
                cell.color(theme.text3).help(help)
            }
            (GrewColumn::Change, Some(delta)) if delta > 0 => cell.color(theme.orange_text),
            (GrewColumn::Then, _) => cell.color(theme.text3),
            _ => cell,
        }
    }
}

pub(crate) fn summary_help() -> String {
    format!(
        "Two readings of the same things — the checkpoint’s and now — never a cause; moves under \
         {} are left out",
        text::size(THRESHOLD)
    )
}
