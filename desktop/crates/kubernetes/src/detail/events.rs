//! What the cluster said of the object.

use gpui::{AnyElement, Context, Div, FontWeight, div, prelude::*, px};
use overterm_kube_detail::events::Event;
use overterm_kube_rows::time;
use overterm_window::{ChromeTheme, Icon, icon};

use super::view::{bar, read_ago, wrong};
use crate::clusters::wall;
use crate::page::Page;

/// `5m ago`, at the end of a line.
pub fn ago(at: i64, now: i64) -> String {
    format!("{} ago", time::said((now - at).max(0) / 1_000))
}

/// A line with a sign in front, what it is, how often and when; and more under it.
pub fn entry(
    sign: Icon,
    is_warning: bool,
    title: String,
    count: i64,
    beside: impl IntoElement,
    theme: &ChromeTheme,
) -> Div {
    let ink = if is_warning { theme.orange_text } else { theme.text3 };
    let small = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
    let title = div()
        .min_w_0()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if is_warning { theme.orange_text } else { theme.text })
        .child(title);
    let line = div()
        .flex()
        .gap(px(6.0))
        .child(title)
        .when(count > 1, |it| it.child(small().child(format!("×{count}"))))
        .child(div().flex_1())
        .child(small().child(beside));
    let sign = div().flex_none().pt(px(3.0)).child(icon(sign, px(11.0), ink));
    div()
        .flex()
        .gap(px(8.0))
        .child(sign)
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(line))
}

pub fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

fn said(all: &[Event], is_more: bool) -> String {
    let warnings = all.iter().filter(|it| it.is_warning).count();
    let more = if is_more { "+" } else { "" };
    let events = if all.len() == 1 && !is_more { "event" } else { "events" };
    let mut said = format!("{}{more} {events}, newest first", all.len());
    if warnings > 0 {
        said += &format!(" · {}", counted(warnings, "warning"));
    }
    said
}

impl Page {
    pub(super) fn events_drawn(&self, _: &mut Context<Self>) -> AnyElement {
        let (theme, now) = (&self.theme, wall());
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let events = opened.kept.read(|it| it.events().clone());
        let words = match events.read {
            None => "Its events, newest first".into(),
            Some(read) => {
                format!("{} · {}", said(&events.all, events.is_more), read_ago(read, now))
            }
        };
        let rows = events.all.iter().map(|it| {
            let sign = if it.is_warning { Icon::FAILED } else { Icon::BELL };
            let when = it.at().map(|at| ago(at, now)).unwrap_or_default();
            let small = div().text_size(px(11.0)).text_color(theme.text3);
            let more = div()
                .pl(px(19.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_color(theme.text2).child(it.message.clone()))
                .when(!it.by.is_empty(), |row| row.child(small.child(it.by.clone())));
            let line = entry(sign, it.is_warning, it.reason.clone(), it.count, when, theme);
            div().flex().flex_col().gap(px(2.0)).child(line).child(more)
        });
        let none = (events.read.is_some() && events.all.is_empty()).then(|| {
            let none = "No events: the cluster keeps them about an hour.";
            div().text_color(theme.text3).child(none)
        });
        let body = div()
            .id("events")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(events.problem.map(wrong))
            .children(none)
            .children(rows);
        let bar = bar(theme).child(div().min_w_0().truncate().child(words));
        div().size_full().flex().flex_col().child(bar).child(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_old_a_reading_is() {
        let of = |seconds: i64| read_ago(0, seconds * 1_000);
        assert_eq!(of(-5), "read just now");
        assert_eq!(of(12), "read 12 s ago");
        assert_eq!(of(119), "read 1 min ago");
        assert_eq!(of(7_300), "read 2 h ago");
        assert_eq!(said(&[], true), "0+ events, newest first");
        assert_eq!(counted(1, "warning"), "1 warning");
    }
}
