//! The forwards outside the page: a word in the bar of the terminal that was in front as one
//! began, the same in its tab's info, and their rows in the list of everything.
//!
//! A forward isn't its terminal's: it goes on once that is closed.

use gpui::{App, ClipboardItem, Entity, EntityId, SharedString, Task};
use overterm_window::{Entry, MenuItem, Row, RowKind, Shade, Word, WordIs};

use crate::clusters::Clusters;
use crate::forwards::{Forward, State};
use crate::page::Page;
use crate::switcher::on_page;

impl Forward {
    /// `:8080 → svc/web`.
    fn short(&self) -> SharedString {
        format!(":{} → {}", self.kept.goes.local, self.kept.goes.target).into()
    }

    fn place(&self) -> String {
        let title = self.context.as_ref().map_or(&*self.kept.context, |it| it.title());
        format!("{title} · {}", self.kept.goes.target.namespace)
    }

    fn word(&self) -> Word {
        let shade = match self.state {
            State::Goes(_) => Shade::Good,
            State::Kept | State::Stopped(_) => Shade::Quiet,
            _ => Shade::Waits,
        };
        let says = format!("{} · {} · {}", self.kept.goes.said(), self.place(), self.state.said());
        Word { word: self.short(), says: says.into(), is: WordIs::Pill(shade) }
    }
}

impl Clusters {
    fn forwards_from(&self, terminal: EntityId) -> impl Iterator<Item = &Forward> {
        self.forwards().iter().filter(move |it| it.from == Some(terminal))
    }

    /// Those that were begun while `terminal` was in front, for its bar.
    pub fn forward_words(&self, terminal: EntityId) -> Vec<Word> {
        self.forwards_from(terminal).map(Forward::word).collect()
    }

    /// The same as a line each, for its tab's info.
    pub fn forward_lines(&self, terminal: EntityId) -> Vec<SharedString> {
        self.forwards_from(terminal).map(|it| it.word().says).collect()
    }

    /// The forward that a word in the bar of `terminal` is about.
    pub fn forward_of_word(&self, terminal: EntityId, word: &Word) -> Option<u64> {
        let mut its = self.forwards_from(terminal);
        its.find(|it| it.short() == word.word).map(|it| it.id)
    }
}

/// The menu of the word of one.
pub fn forward_menu(clusters: &Entity<Clusters>, id: u64, cx: &App) -> Vec<Entry> {
    let Some(it) = clusters.read(cx).forward(id) else { return Vec::new() };
    let (url, is_stopped) = (it.kept.goes.url(), it.state.is_stopped());
    let mut lines: Vec<Entry> = Vec::new();
    if matches!(it.state, State::Goes(_)) {
        let url = url.clone();
        let opens = MenuItem::new("Open in Browser", move |_, cx| cx.open_url(&url));
        lines.push(opens.into());
    }
    let copies = MenuItem::new("Copy Address", move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
    });
    lines.push(copies.into());
    let shows = MenuItem::new("Show in Forwards", move |window, cx| {
        on_page(window, cx, move |page, _, cx| page.shows_forward(id, cx));
    });
    lines.push(shows.into());
    lines.push(Entry::Line);
    let clusters = clusters.clone();
    let stop = if is_stopped { "Remove" } else { "Stop Forwarding" };
    let stops = MenuItem::new(stop, move |_, cx| {
        clusters.update(cx, |it, cx| it.stop_forward(id, cx));
    });
    lines.push(stops.into());
    lines
}

/// What the list of everything has of them: each to be opened, or looked at where it isn't
/// there, and to be stopped.
pub fn rows(page: &Entity<Page>, cx: &App) -> Option<Task<Vec<Row>>> {
    let clusters = page.read(cx).clusters.clone();
    let all = clusters.read(cx).forwards();
    let mut rows = Vec::new();
    for it in all {
        let (id, said) = (it.id, it.kept.goes.said());
        let goes = matches!(it.state, State::Goes(_));
        let page = page.clone();
        let opens = move |window: &mut gpui::Window, cx: &mut App| match goes {
            true => page.update(cx, |it, cx| it.opens_forward(id, cx)),
            false => on_page(window, cx, move |page, _, cx| page.shows_forward(id, cx)),
        };
        let detail = format!("{} · {}", it.place(), it.state.said());
        let name = format!("kubernetes.forward.{id}");
        rows.push(Row::new(RowKind::Port, &*name, said.clone(), opens).detail(detail));
        let clusters = clusters.clone();
        let stops = move |_: &mut gpui::Window, cx: &mut App| {
            clusters.update(cx, |it, cx| it.stop_forward(id, cx));
        };
        let stop = if it.state.is_stopped() { "Remove Forward" } else { "Stop Forward" };
        let stop = format!("{stop} {said}");
        let row = Row::new(RowKind::Command, format!("{name}.stop"), stop, stops);
        rows.push(row.detail(it.place()));
    }
    (!rows.is_empty()).then(|| Task::ready(rows))
}
