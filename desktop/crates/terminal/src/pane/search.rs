//! Finding text in the pane: the bar to type it in, and the matches marked.
//!
//! The looking is Ghostty's own, over the screen and every line held; it is
//! done beside the interface, in steps of a millisecond of the terminal.
//! Case is Ghostty's too: a to z in either, every other letter as it is
//! written. ı and İ are then never taken for i.

use super::{TerminalPane, cell_color};
use crate::element;
use crate::ink::color;
use ghostty_config::CellColor;
use ghostty_vt::{Clipboard, Frame, Key, Matches, Selection, Terminal};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, BoxShadow, Context, Entity, Focusable as _, Hsla,
    MouseButton, Pixels, SharedString, Subscription, Task, Window, div, point, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One or two letters are found everywhere: they wait for the next.
const SHORT: usize = 3;
const SETTLE: Duration = Duration::from_millis(300);
/// Between two counts shown while the lines are read.
const BATCH: Duration = Duration::from_millis(30);

pub(super) struct Search {
    field: Entity<Field>,
    /// What is looked for now; the field may be ahead of it.
    text: String,
    matches: Matches,
    /// The frame last read to its end.
    read: Option<Arc<Frame>>,
    looking: Option<Task<()>>,
    marks: Vec<Mark>,
    _events: Subscription,
}

/// Cells of a match, on one of the frame's rows: -1 is the one above them.
pub(super) struct Mark {
    pub row: i32,
    pub cols: Range<u16>,
    pub chosen: bool,
}

/// "3/12", counted from the newest as Ghostty does; "3/10240+" when there are
/// more above that were not read; "…" until any is found or all is read.
fn count(matches: &Matches) -> String {
    let more = if matches.more { "+" } else { "" };
    match (matches.chosen, matches.found) {
        (Some(chosen), found) => format!("{}/{found}{more}", chosen + 1),
        (None, 0) if !matches.complete => "…".into(),
        (None, found) => format!("–/{found}{more}"),
    }
}

impl TerminalPane {
    /// Opens the find bar, or goes back to it with its text selected.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return self.find_in_copy_mode(window, cx);
        }
        if self.search.is_none() {
            let field = cx.new(|cx| Field::new("Find", cx));
            let events = here::subscribe(&field, window, cx, Self::field_said);
            self.search = Some(Search {
                field,
                text: String::new(),
                matches: Matches::default(),
                read: None,
                looking: None,
                marks: Vec::new(),
                _events: events,
            });
        }
        if let Some(Search { field, .. }) = &self.search {
            window.focus(&field.focus_handle(cx), cx);
            field.update(cx, Field::select_all);
        }
        cx.notify();
    }

    /// The bar is in this window from now on, with what is in it.
    pub(super) fn search_arrives(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search._events = here::subscribe(&search.field, window, cx, Self::field_said);
        }
    }

    /// The bar, from its field to the pane's right edge.
    pub(super) fn bar_at(&self, right: Pixels, cx: &App) -> Option<Bounds<Pixels>> {
        let field = self.search.as_ref()?.field.read(cx).bounds()?;
        let corner = point(right.max(field.right()), field.bottom());
        Some(Bounds::from_corners(field.origin, corner).dilate(px(8.0)))
    }

    /// Opens it with a text to look for.
    pub fn find_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.end_copy_mode(cx);
        self.find(window, cx);
        if let Some(Search { field, .. }) = &self.search {
            field.update(cx, |field, cx| {
                field.insert(text, cx);
                // To be typed over.
                field.select_all(cx);
            });
        }
    }

    /// Closes it, and the pane has the keyboard again. False when it wasn't
    /// open.
    pub fn stop_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.search.take().is_none() {
            return false;
        }
        self.terminal.with(|terminal| terminal.find("").ok());
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    pub(super) fn is_composing_in_bar(&self, cx: &App) -> bool {
        self.search.as_ref().is_some_and(|search| search.field.read(cx).is_composing())
    }

    /// How far the search has come, while there is one.
    pub fn matches(&self) -> Option<Matches> {
        self.search.as_ref().map(|search| search.matches)
    }

    /// Types into the bar, for the app's checks of itself.
    #[cfg(any(test, feature = "diagnose"))]
    pub fn look_for(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(search) = &self.search {
            search.field.update(cx, |field, cx| {
                field.select_all(cx);
                field.insert(text, cx);
            });
        }
    }

    fn field_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.search_for(text, cx);
            }
            FieldEvent::Entered(back) => self.choose(!back, cx),
            FieldEvent::Escaped => {
                self.stop_finding(window, cx);
                self.swallow_after_bar(Key::Escape);
            }
            FieldEvent::Copied(text) => {
                self.clipboards.write(Clipboard::Standard, text.clone(), cx);
            }
            FieldEvent::Pasted => {
                if let Some(text) = self.clipboards.read(Clipboard::Standard, cx) {
                    field.update(cx, |field, cx| field.insert(&text, cx));
                }
            }
        }
    }

    fn search_for(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        if text == search.text {
            // Typed and taken back before it was looked for.
            search.looking = None;
            search.read = None;
            cx.notify();
            return;
        }
        let short = !text.is_empty() && text.chars().count() < SHORT;
        search.looking = Some(cx.spawn(async move |pane, cx| {
            if short {
                cx.background_executor().timer(SETTLE).await;
            }
            let _ = pane.update(cx, |pane, cx| pane.begin(text, cx));
        }));
    }

    fn begin(&mut self, text: String, cx: &mut Context<Self>) {
        let asked = self.terminal.with(|terminal| terminal.find(&text).is_ok());
        let Some(search) = &mut self.search else { return };
        search.text = if asked { text } else { String::new() };
        search.matches = Matches::default();
        search.read = None;
        search.looking = None;
        // The next frame reads, and marks what there is.
        cx.notify();
    }

    /// Reads what a frame has that was not read yet, beside the interface. A
    /// pane that isn't drawn looks for nothing.
    fn read_on(&mut self, frame: &Arc<Frame>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let read = search.read.as_ref().is_some_and(|read| Arc::ptr_eq(read, frame));
        if search.text.is_empty() || search.looking.is_some() || read {
            return;
        }
        let (terminal, frame) = (self.terminal.clone(), Arc::clone(frame));
        search.looking = Some(cx.spawn(async move |pane, cx| {
            loop {
                let terminal = terminal.clone();
                let steps = cx.background_executor().spawn(async move {
                    let begun = Instant::now();
                    loop {
                        // Let go of between two steps, for whoever waits.
                        let matches = terminal.with(Terminal::find_more);
                        if matches.complete || begun.elapsed() > BATCH {
                            return matches;
                        }
                    }
                });
                let matches = steps.await;
                let more = pane.update(cx, |pane, cx| {
                    let Some(search) = &mut pane.search else { return false };
                    if search.matches != matches {
                        search.matches = matches;
                        cx.notify();
                    }
                    if matches.complete {
                        search.read = Some(Arc::clone(&frame));
                        search.looking = None;
                        // What came meanwhile is the next frame's.
                        if !Arc::ptr_eq(&frame, &pane.frame) {
                            cx.notify();
                        }
                    }
                    !matches.complete
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// The next match, up the lines from the newest, or the one before it.
    pub(super) fn choose(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        // Return is not made to wait for a short text to settle.
        let text = search.field.read(cx).text().to_owned();
        if text != search.text {
            self.begin(text, cx);
        }
        let Some(search) = &mut self.search else { return };
        search.matches = self.terminal.with(|terminal| {
            let _ = if next { terminal.choose_older() } else { terminal.choose_newer() };
            terminal.matches()
        });
        self.rest();
        self.look(cx);
        cx.notify();
    }

    /// The newest frame, with the matches in it marked.
    pub(super) fn take_frame(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else {
            self.frame = self.newest();
            return;
        };
        let (frame, (chosen, matches)) = self
            .terminal
            .frame_with(|terminal| (terminal.chosen_start(), terminal.matches_in_view()));
        search.marks.clear();
        for place in &matches {
            let chosen = Some(place.start) == chosen;
            search.marks.extend(on_rows(place, &frame).map(|(row, cols)| Mark {
                row,
                cols,
                chosen,
            }));
        }
        // The chosen one over what it overlaps.
        search.marks.sort_by_key(|mark| mark.chosen);
        self.read_on(&frame, cx);
        self.frame = frame;
    }

    /// The matches in a frame, in their colours: cell by cell where those are
    /// the cells' own.
    pub(super) fn marks(&self, frame: &Frame) -> Vec<element::Mark> {
        let mut marks: Vec<element::Mark> = Vec::new();
        let found = self.search.iter().flat_map(|search| &search.marks);
        let found = found.chain(self.copy_mode.iter().flat_map(|mode| &mode.marks));
        for Mark { row, cols, chosen } in found {
            let (behind, text) = if *chosen { self.settings.chosen } else { self.settings.found };
            let content = match usize::try_from(*row) {
                Ok(row) => frame.rows.get(row),
                Err(_) => self.above.as_ref(),
            };
            let content = content.map(|row| &*row.content);
            let fixed = |color| matches!(color, CellColor::Color(_));
            let step = if fixed(behind) && fixed(text) { cols.len().max(1) } else { 1 };
            let from = marks.len();
            for col in cols.clone().step_by(step) {
                let at = content.map(|content| (content, col));
                let one = |color| cell_color(color, at, &frame.colors);
                let (cols, colors) = (col..col + step as u16, (one(behind), one(text)));
                match marks[from..].last_mut() {
                    Some(last) if last.colors == colors => last.cols.end = cols.end,
                    _ => marks.push(element::Mark { row: *row, cols, colors }),
                }
            }
        }
        marks
    }

    /// The bar, over the pane's top right corner.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let colors = &self.frame.colors;
        let (back, text) = (color(colors.background), color(colors.foreground));
        let raised = back.blend(text.opacity(0.08));
        let dim = text.opacity(0.55);
        search.field.update(cx, |field, _| {
            field.colors = FieldColors {
                text,
                dim,
                selection: color(self.selection_colors(&self.frame).0).opacity(0.3),
            };
        });
        let count = if search.text.is_empty() { String::new() } else { count(&search.matches) };
        let count: SharedString = count.into();
        Some(
            div()
                .key_context("TerminalFind")
                .capture_key_down(cx.listener(Self::bound_in_bar))
                .occlude()
                .absolute()
                .top(px(8.))
                .right(px(12.))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(text.opacity(0.18))
                .bg(raised)
                .shadow(vec![BoxShadow {
                    color: gpui::black().opacity(0.25),
                    offset: point(px(0.), px(2.)),
                    blur_radius: px(6.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_size(px(12.))
                .text_color(text)
                .child(div().w(px(190.)).h(px(18.)).child(search.field.clone()))
                .child(div().min_w(px(44.)).text_right().text_color(dim).child(count))
                .child(button("previous", "↑", "Previous match", text, cx, |pane, _, cx| {
                    pane.choose(false, cx);
                }))
                .child(button("next", "↓", "Next match", text, cx, |pane, _, cx| {
                    pane.choose(true, cx);
                }))
                .child(button("close", "×", "Close", text, cx, |pane, window, cx| {
                    pane.stop_finding(window, cx);
                }))
                .into_any_element(),
        )
    }
}

fn button(
    id: &'static str,
    sign: &'static str,
    says: &'static str,
    text: Hsla,
    cx: &mut Context<TerminalPane>,
    press: impl Fn(&mut TerminalPane, &mut Window, &mut Context<TerminalPane>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .role(gpui::accesskit::Role::Button)
        .aria_label(says)
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .hover(|style| style.bg(text.opacity(0.12)))
        // The field keeps the keyboard.
        .on_mouse_down(MouseButton::Left, |_, window: &mut Window, _: &mut App| {
            window.prevent_default();
        })
        .on_click(cx.listener(move |pane, _, window, cx| press(pane, window, cx)))
        .child(sign)
}

/// The columns of a place on each of a frame's rows, and on the one above the
/// first, part of which shows when a line is half scrolled in: row -1.
pub(super) fn on_rows(
    place: &Selection,
    frame: &Frame,
) -> impl Iterator<Item = (i32, Range<u16>)> + use<> {
    let first = i64::try_from(frame.scroll.first).unwrap_or(i64::MAX);
    let (start, end, cols) = (place.start.min(place.end), place.start.max(place.end), frame.cols);
    let row = move |row: u32| i64::from(row) - first;
    let from = row(start.row).max(-1);
    let to = row(end.row).min(frame.rows.len() as i64 - 1);
    (from..=to).map(move |index| {
        let left = if row(start.row) == index { start.col } else { 0 };
        let right = if row(end.row) == index { end.col + 1 } else { cols };
        (index as i32, left..right)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_are_counted_as_far_as_they_are_known() {
        let mut matches = Matches::default();
        assert_eq!(count(&matches), "…");
        matches.found = 12;
        assert_eq!(count(&matches), "–/12");
        matches.chosen = Some(2);
        assert_eq!(count(&matches), "3/12");
        (matches.complete, matches.more) = (true, true);
        assert_eq!(count(&matches), "3/12+");
        assert_eq!(count(&Matches { complete: true, ..Matches::default() }), "–/0");
    }
}
