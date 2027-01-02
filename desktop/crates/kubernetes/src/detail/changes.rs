//! A namespace's History: what changed in it lately, each change beside what it is about.

use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, prelude::*, px};
use overterm_kube_detail::changes::{Change, Kind, MOST, Window};
use overterm_window::{Icon, icon, push};

use super::events::{ago, counted};
use super::view::{alone, bar, failed};
use crate::clusters::wall;
use crate::page::Page;

fn sign(kind: Kind) -> Icon {
    match kind {
        Kind::Rollout => Icon::SHELF,
        Kind::Restart | Kind::Ended => Icon::REFRESH,
        Kind::Rollback => Icon::BACK_IN_TIME,
        Kind::Scale => Icon::SPLIT_DOWN,
        Kind::Helm => Icon::KUBERNETES,
        Kind::GitOps => Icon::BRANCH,
        Kind::OutOfMemory | Kind::Warning => Icon::FAILED,
    }
}

impl Page {
    pub fn look_back(&mut self, window: Window, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail_mut() {
            opened.window = window;
        }
        cx.notify();
    }

    fn changed(&self, at: usize, it: &Change, now: i64, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let ink = match it.kind {
            Kind::Warning | Kind::OutOfMemory => theme.orange_text,
            Kind::Rollback => failed(),
            _ => theme.text3,
        };
        let quiet = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
        let subject = div().flex_none().max_w(px(260.0)).truncate();
        let subject = subject.font_weight(FontWeight::SEMIBOLD).child(it.subject.clone());
        let subject = match it.link.clone() {
            None => subject.into_any_element(),
            Some(link) => subject
                .id(SharedString::from(format!("change {at}")))
                .debug_selector(|| format!("change {at}"))
                .text_color(theme.accent_text)
                .hover(|it| it.underline())
                .on_click(cx.listener(move |this, _, _, cx| this.follow_link(&link, cx)))
                .into_any_element(),
        };
        let is_wrong = matches!(it.kind, Kind::Warning | Kind::OutOfMemory);
        let title = div().min_w_0().truncate().when(is_wrong, |it| it.text_color(ink));
        let after = if it.is_about { "after " } else { "" };
        let line = div()
            .flex()
            .gap(px(6.0))
            .child(subject)
            .child(title.child(it.title.clone()))
            .children((it.count > 1).then(|| quiet().child(format!("×{}", it.count))))
            .child(div().flex_1())
            .child(quiet().child(format!("{after}{}", ago(it.time, now))));
        let more = it.detail.as_ref().filter(|it| !it.is_empty()).map(|it| {
            let more = div().text_size(px(11.0)).text_color(theme.text2).line_clamp(4);
            more.child(it.clone())
        });
        let words = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0));
        div()
            .flex()
            .gap(px(8.0))
            .child(div().flex_none().pt(px(3.0)).child(icon(sign(it.kind), px(11.0), ink)))
            .child(words.child(line).children(more))
    }

    pub(super) fn changes_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, now) = (&self.theme, wall());
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let window = opened.window;
        let read = opened.kept.read(|it| {
            let (changes, read) = it.changes()?;
            let (all, more) = changes.within(window, *read);
            Some((all.to_vec(), more, changes.notes.clone()))
        });
        let picks = Window::ALL.map(|it| {
            push(it.said(), it == window, theme)
                .h(px(20.0))
                .on_click(cx.listener(move |this, _, _, cx| this.look_back(it, cx)))
        });
        let again = push("Refresh", false, theme)
            .h(px(20.0))
            .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
        let of = window.said();
        let words = match &read {
            None => format!("What changed in {}, newest first", opened.place.name),
            Some((all, ..)) => {
                format!("{} in the last {of}, newest first", counted(all.len(), "change"))
            }
        };
        let bar = bar(theme)
            .child(div().flex_1().min_w_0().truncate().child(words))
            .children(picks)
            .child(again);
        let whole = div().size_full().flex().flex_col().child(bar);
        let Some((all, more, mut notes)) = read else {
            return whole.child(alone("Reading its changes…", theme)).into_any_element();
        };
        if more > 0 {
            notes.push(format!("Only the newest {MOST} are shown: {more} more."));
        }
        let notes = notes
            .into_iter()
            .map(|it| div().text_size(px(11.0)).text_color(theme.orange_text).child(it));
        let none = all.is_empty().then(|| {
            let none =
                format!("Nothing changed here in the last {of} that the cluster still keeps.");
            div().text_color(theme.text3).child(none)
        });
        let rows: Vec<_> =
            all.iter().enumerate().map(|(at, it)| self.changed(at, it, now, cx)).collect();
        let body = div()
            .id("changes")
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
        whole.child(body).into_any_element()
    }
}
