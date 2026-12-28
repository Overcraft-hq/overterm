//! What became of the object: its revisions, restarts and warnings, newest first.

use gpui::{AnyElement, Context, Div, div, prelude::*, px};
use overterm_kube_detail::history::compare::{Change, Line, compare};
use overterm_kube_detail::history::{Entry, Kind, Source};
use overterm_window::{ChromeTheme, Icon, color, push, status};

use super::events::{ago, counted, entry};
use super::text;
use super::view::{alone, bar};
use crate::clusters::wall;
use crate::page::Page;

fn sign(kind: Kind) -> Icon {
    match kind {
        Kind::Revision => Icon::SHELF,
        Kind::Restart => Icon::REFRESH,
        Kind::Rollback => Icon::BACK_IN_TIME,
        Kind::Scale => Icon::SPLIT_DOWN,
        Kind::Warning => Icon::FAILED,
        Kind::Update => Icon::LIST,
        Kind::Created => Icon::PLUS,
    }
}

/// What is new, green, and what is no more, red.
pub fn line(it: &Line, theme: &ChromeTheme) -> Div {
    let (mark, ground, ink) = match it.change {
        Change::Same => (" ", None, theme.text2),
        Change::Added => ("+", Some(status::DONE), theme.text),
        Change::Removed => ("-", Some(status::FAILED), theme.text),
        Change::Skipped => ("⋯", None, theme.text3),
    };
    let row = text::row().text_color(ink).child(format!("{mark} {}", it.text));
    row.when_some(ground, |row, ground| row.bg(color(ground).opacity(0.14)))
}

fn lines(lines: &[Line], theme: &ChromeTheme) -> Div {
    let frame = div().mt(px(4.0)).py(px(6.0)).rounded(px(6.0)).border_1().overflow_hidden();
    let frame = frame.border_color(theme.border);
    if lines.is_empty() {
        return frame.child(text::row().text_color(theme.text3).child("Nothing in its template."));
    }
    frame.children(lines.iter().map(|it| line(it, theme)))
}

impl Page {
    /// Lays a change open, or folds it.
    pub fn turn_change(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(opened) = self.opened_detail_mut() else { return };
        if opened.change.take_if(|it| it.0 == id).is_some() {
            return cx.notify();
        }
        opened.change = opened.kept.read(|it| {
            let history = it.history()?;
            let number = history.entries.iter().find(|it| it.id == id)?.revision?;
            let new = history.revisions.iter().find(|it| it.number == number)?;
            let older = history.revisions.iter().filter(|it| it.number < number);
            Some((id.to_owned(), compare(older.max_by_key(|it| it.number), new)))
        });
        cx.notify();
    }

    fn change(&self, it: &Entry, now: i64, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let laid = self.opened_detail().and_then(|it| it.change.as_ref());
        let laid = laid.filter(|laid| laid.0 == it.id);
        let when = it.time.map(|at| {
            let after = if it.is_about { "after " } else { "" };
            format!("{after}{}", ago(at, now))
        });
        let diff = it.revision.map(|_| {
            let id = it.id.clone();
            let words = if laid.is_some() { "Hide" } else { "Diff" };
            let press =
                push(words, false, theme).id(gpui::SharedString::from(format!("diff {id}")));
            press.h(px(20.0)).on_click(cx.listener(move |this, _, _, cx| this.turn_change(&id, cx)))
        });
        let beside = div().flex().items_center().gap(px(6.0)).children(when).children(diff);
        let is_warning = it.kind == Kind::Warning;
        let line = entry(sign(it.kind), is_warning, it.title.clone(), it.count, beside, theme);
        let more = it
            .detail
            .clone()
            .map(|it| div().pl(px(19.0)).text_size(px(11.0)).text_color(theme.text2).child(it));
        let laid = laid.map(|it| lines(&it.1, theme));
        div().flex().flex_col().gap(px(2.0)).child(line).children(more).children(laid)
    }

    pub(super) fn history_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, now) = (&self.theme, wall());
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let Some(history) = opened.kept.read(|it| it.history().cloned()) else {
            return alone("Reading its changes…", theme).into_any_element();
        };
        let is_writers = Source::of(&opened.place) == Some(Source::Writers);
        let count = counted(history.entries.len(), "change");
        let words = if is_writers {
            format!(
                "{count}, newest first · each manager's last write: Kubernetes keeps no older ones"
            )
        } else {
            let kept = counted(history.revisions.len(), "revision");
            format!("{count}, newest first · {kept} kept")
        };
        let none = history.entries.is_empty().then(|| {
            let none = if is_writers {
                "No changes kept: no managers' writes or recent events."
            } else {
                "No changes kept: no revisions or recent events."
            };
            div().text_color(theme.text3).child(none)
        });
        let notes = history
            .notes
            .iter()
            .map(|it| div().text_size(px(11.0)).text_color(theme.orange_text).child(it.clone()));
        let rows: Vec<_> = history.entries.iter().map(|it| self.change(it, now, cx)).collect();
        let body = div()
            .id("history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(notes)
            .children(none)
            .children(rows);
        let bar = bar(theme).child(div().min_w_0().truncate().child(words));
        div().size_full().flex().flex_col().child(bar).child(body).into_any_element()
    }
}
