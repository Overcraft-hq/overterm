//! The newest errors of a log, and lines that are held above it while it goes on.

use gpui::accesskit::Role;
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use overterm_kube_detail::detail::{Detail, Logs};
use overterm_logs::errors::{self, AROUND, Entry, Pin};
use overterm_logs::feed::LogFeed;
use overterm_window::{ChromeTheme, Icon, button, color, status, tip};

use super::lines::DRAWN;
use crate::page::Page;

/// The lines of either, one container's or of many.
pub fn feed(detail: &mut Detail) -> Option<&LogFeed> {
    match detail.logs() {
        Logs::None => None,
        Logs::One(log) => Some(&log.feed.feed),
        Logs::Many(merged) => Some(&merged.feed.feed),
    }
}

fn cut(line: &str) -> String {
    line.chars().take(DRAWN).collect()
}

impl Page {
    pub fn pin(&mut self, pin: Option<Pin>, cx: &mut Context<Self>) {
        let (Some(pin), Some(opened)) = (pin, self.opened_detail_mut()) else { return };
        opened.pins = errors::adding(pin, &opened.pins);
        cx.notify();
    }

    /// With the lines around it, as they are now.
    fn pin_error(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        let pin = self.opened_detail().and_then(|opened| {
            opened.kept.read(|it| errors::pin(entry, feed(it)?.lines(), AROUND))
        });
        self.pin(pin, cx);
    }

    pub(super) fn errors_drawn(&self, all: &[Entry], cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let strip = div().flex_none().border_b_1().border_color(theme.border);
        if all.is_empty() {
            let none = "No error-level lines in what is kept of the log.";
            let none = div().px(px(12.0)).py(px(6.0)).text_size(px(11.0)).child(none);
            return strip.child(none.text_color(theme.text3));
        }
        let red = color(status::FAILED);
        let each = all.iter().enumerate().map(|(at, entry)| {
            let (label, of) = (entry.label(), entry.clone());
            let label = (!label.is_empty()).then(|| {
                let label = div().text_size(px(10.0)).text_color(red).child(label);
                label.font_weight(FontWeight::SEMIBOLD)
            });
            let id = SharedString::from(format!("error {at}"));
            let words = div().truncate().font_family(overterm_fonts::TEXT);
            let words = words.text_size(px(11.0)).text_color(theme.text);
            div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .role(Role::Button)
                .flex_none()
                .max_w(px(260.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(red.opacity(0.1))
                .hover(move |it| it.bg(red.opacity(0.2)))
                .tooltip(tip("Pin it above the log, with the lines around it", theme))
                .on_click(cx.listener(move |this, _, _, cx| this.pin_error(&of, cx)))
                .children(label)
                .child(words.child(cut(&entry.line.message).replace('\n', " ")))
        });
        let row = div().id("errors").flex().gap(px(6.0)).px(px(12.0)).py(px(6.0));
        strip.child(row.overflow_x_scroll().children(each))
    }

    pub(super) fn pins_drawn(&self, pins: &[Pin], cx: &mut Context<Self>) -> Vec<Div> {
        let theme = &self.theme;
        let pin = |(at, pin): (usize, &Pin)| {
            let title = div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD);
            let title = title.text_color(theme.text2).child(pin.title.clone());
            let id = SharedString::from(format!("unpin {at}"));
            let gone = button(id, Icon::CLOSE, px(18.0), "Unpin", theme);
            let gone = gone.on_click(cx.listener(move |this, _, _, cx| {
                if let Some(opened) = this.opened_detail_mut()
                    && at < opened.pins.len()
                {
                    opened.pins.remove(at);
                }
                cx.notify();
            }));
            let lines = div().id(("pinned", at)).max_h(px(120.0)).overflow_y_scroll();
            let lines = lines.children(
                pin.lines
                    .iter()
                    .enumerate()
                    .map(|(line, it)| pinned(it, pin.marked == Some(line), theme)),
            );
            let head = div().flex().items_center().child(title).child(div().flex_1()).child(gone);
            let pin = div().flex_none().flex().flex_col().gap(px(3.0)).px(px(12.0)).py(px(6.0));
            pin.border_b_1().border_color(theme.border).child(head).child(lines)
        };
        pins.iter().enumerate().map(pin).collect()
    }
}

fn pinned(line: &str, is_marked: bool, theme: &ChromeTheme) -> Div {
    let row = div().font_family(overterm_fonts::TEXT).text_size(px(11.0));
    let row = row.line_height(px(16.0)).child(cut(line));
    match is_marked {
        true => row.text_color(theme.text).bg(color(status::FAILED).opacity(0.1)),
        false => row.text_color(theme.text2),
    }
}
