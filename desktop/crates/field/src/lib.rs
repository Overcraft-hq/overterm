//! One line of text to type in: a search, a name; or a few lines ([`Field::area`]). What is put on the clipboard
//! and taken from it is the owner's to do, and so are the keys that mean
//! something to the owner.

use gpui::{
    App, Bounds, Context, CursorStyle, Div, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Render, ScrollEvent, ShapedLine, SharedString, Stateful,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, accesskit, canvas, div, fill,
    point, prelude::*, px, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation as _;

mod area;
pub mod chosen;
pub mod edit;
pub mod here;
pub mod keyboard;
mod past;

use area::{Area, Rows};
use past::Past;

/// The text, where the cursor is, and what an input method is still making.
/// Places are bytes, always between two characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Line {
    text: String,
    /// The selection's fixed end, and the one that moves.
    anchor: usize,
    head: usize,
    composing: Option<Range<usize>>,
    /// Whether it may have breaks in it.
    has_breaks: bool,
}

impl Line {
    fn selected(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether the cursor is there, with nothing selected.
    fn is_at(&self, at: usize) -> bool {
        (self.anchor, self.head) == (at, at)
    }

    fn select(&mut self, range: Range<usize>) {
        (self.anchor, self.head) = (range.start, range.end);
    }

    /// Moves the cursor; `selecting` leaves the other end where it was.
    fn go(&mut self, to: usize, selecting: bool) {
        self.head = to;
        if !selecting {
            self.anchor = to;
        }
    }

    /// Puts text over a range: else over what is being composed, else over the
    /// selection. Where one line is all there is, a break becomes a blank.
    fn put(&mut self, range: Option<Range<usize>>, new: &str) -> Range<usize> {
        let range = range.or_else(|| self.composing.take()).unwrap_or_else(|| self.selected());
        self.composing = None;
        let new = match self.has_breaks {
            true => new.replace("\r\n", "\n").replace('\r', "\n"),
            false => new.trim_end_matches(['\r', '\n']).replace("\r\n", " "),
        };
        let is_kept = |char: char| !char.is_control() || self.has_breaks && char == '\n';
        let new: String = new.chars().map(|char| if is_kept(char) { char } else { ' ' }).collect();
        self.text.replace_range(range.clone(), &new);
        let end = range.start + new.len();
        self.select(end..end);
        range.start..end
    }

    fn compose(&mut self, range: Option<Range<usize>>, new: &str, selected: Option<Range<usize>>) {
        let put = self.put(range, new);
        if let Some(selected) = selected {
            let within = |units| put.start + bytes(&self.text[put.clone()], units);
            self.select(within(selected.start)..within(selected.end));
        }
        self.composing = Some(put).filter(|put| !put.is_empty());
    }

    fn before(&self, at: usize) -> usize {
        self.text[..at].grapheme_indices(true).next_back().map_or(0, |(start, _)| start)
    }

    fn after(&self, at: usize) -> usize {
        self.text[at..].graphemes(true).next().map_or(at, |next| at + next.len())
    }

    fn word_before(&self, at: usize) -> usize {
        self.text[..at].unicode_word_indices().next_back().map_or(0, |(start, _)| start)
    }

    fn word_after(&self, at: usize) -> usize {
        let next = self.text[at..].unicode_word_indices().next();
        next.map_or(self.text.len(), |(start, word)| at + start + word.len())
    }

    /// Takes the selection out, or what `other` gives from the cursor on.
    fn erase(&mut self, other: impl FnOnce(&Self, usize) -> usize) {
        if self.anchor == self.head {
            self.head = other(self, self.head);
        }
        self.put(None, "");
    }

    fn units(&self, range: &Range<usize>) -> Range<usize> {
        let units = |at: usize| self.text[..at].encode_utf16().count();
        units(range.start)..units(range.end)
    }

    fn range(&self, units: &Range<usize>) -> Range<usize> {
        let start = bytes(&self.text, units.start);
        start..bytes(&self.text, units.end).max(start)
    }
}

/// How many bytes of a text so many UTF-16 units are, as input methods count.
fn bytes(text: &str, units: usize) -> usize {
    let mut seen = 0;
    let end = text.char_indices().find(|(_, char)| {
        let past = seen >= units;
        seen += char.len_utf16();
        past
    });
    end.map_or(text.len(), |(at, _)| at)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldEvent {
    Changed,
    /// Return, and whether with Shift.
    Entered(bool),
    Escaped,
    Copied(String),
    Pasted,
}

/// How it looks: the owner's colours.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldColors {
    pub text: Hsla,
    pub dim: Hsla,
    pub selection: Hsla,
}

pub struct Field {
    line: Line,
    past: Past,
    placeholder: SharedString,
    pub colors: FieldColors,
    focus: FocusHandle,
    /// As last drawn: the text, and how much of it is past the left edge.
    drawn: Option<(ShapedLine, Bounds<Pixels>)>,
    /// Of one with several lines, how high it may be, and as last drawn.
    rows: Option<Rows>,
    area: Option<Area>,
    scrolled: Pixels,
    /// The cursor was moved: it is to be in sight.
    follows: bool,
    /// How far to the right the cursor was when it began to go up or down.
    aims: Option<Pixels>,
    dragging: bool,
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Field {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            line: Line::default(),
            past: Past::default(),
            placeholder: placeholder.into(),
            colors: FieldColors::default(),
            focus: cx.focus_handle(),
            drawn: None,
            rows: None,
            area: None,
            scrolled: px(0.),
            follows: true,
            aims: None,
            dragging: false,
        }
    }

    /// One of several lines: as high as they are, from `least` rows to `most`. Return is the
    /// owner's as in any other; with Shift or Alt it begins a new line.
    pub fn area(
        placeholder: impl Into<SharedString>,
        least: usize,
        most: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = Self::new(placeholder, cx);
        (field.rows, field.line.has_breaks) = (Some(Rows { least, most }), true);
        field
    }

    /// The Tab key stops at it.
    pub fn stops(mut self) -> Self {
        self.focus = self.focus.tab_index(0).tab_stop(true);
        self
    }

    pub fn text(&self) -> &str {
        &self.line.text
    }

    /// Whether an input method is making text in it.
    pub fn is_composing(&self) -> bool {
        self.line.composing.is_some()
    }

    /// Another text, the cursor after it. It isn't told of: the owner knows.
    /// What was typed before is gone with it.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let has_breaks = self.rows.is_some();
        (self.line, self.past) = (Line { has_breaks, ..Line::default() }, Past::default());
        self.follows = true;
        self.line.put(None, text);
        cx.notify();
    }

    /// Selects a part of it, in bytes: a file's name without its ending.
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let within = |at: usize| (0..=at.min(self.line.text.len())).rev();
        let whole = |at: usize| within(at).find(|at| self.line.text.is_char_boundary(*at));
        let range = whole(range.start).unwrap_or(0)..whole(range.end).unwrap_or(0);
        self.line.select(range);
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.line.select(0..self.line.text.len());
        cx.notify();
    }

    /// Text pasted.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |line| {
            line.put(None, text);
        });
    }

    fn edit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Line)) {
        let before = self.line.clone();
        (self.follows, self.aims) = (true, None);
        edit(&mut self.line);
        if self.line.text != before.text {
            self.past.changed(before, &self.line);
            cx.emit(FieldEvent::Changed);
        }
        cx.notify();
    }

    /// To what it was, or forward again.
    fn go_through(
        &mut self,
        to: impl FnOnce(&mut Past, &mut Line) -> bool,
        cx: &mut Context<Self>,
    ) {
        (self.follows, self.aims) = (true, None);
        if to(&mut self.past, &mut self.line) {
            cx.emit(FieldEvent::Changed);
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let selected = self.line.selected();
        if !selected.is_empty() {
            cx.emit(FieldEvent::Copied(self.line.text[selected].to_owned()));
        }
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.edit(cx, |line| line.erase(|_, at| at));
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // The input method's, until it is done.
        if self.line.composing.is_some() {
            return;
        }
        let held = event.keystroke.modifiers;
        let mac = cfg!(target_os = "macos");
        let command = held.secondary(cx);
        let by_word = if mac { held.alt } else { held.control };
        let shift = held.shift;
        if self.area_key(event, shift, cx) {
            cx.stop_propagation();
            return;
        }
        let line = &self.line;
        let (at, end) = (line.head, line.text.len());
        let to_start = mac && command;
        let go = match event.keystroke.key.as_str() {
            "home" | "up" => Some(0),
            "end" | "down" => Some(end),
            "left" if to_start => Some(0),
            "right" if to_start => Some(end),
            "left" if by_word => Some(line.word_before(at)),
            "right" if by_word => Some(line.word_after(at)),
            // From a selection, to its end on that side.
            "left" if !shift && !line.selected().is_empty() => Some(line.selected().start),
            "right" if !shift && !line.selected().is_empty() => Some(line.selected().end),
            "left" => Some(line.before(at)),
            "right" => Some(line.after(at)),
            _ => None,
        };
        if let Some(to) = go {
            (self.follows, self.aims) = (true, None);
            self.line.go(to, shift);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => cx.emit(FieldEvent::Entered(shift)),
            "escape" => cx.emit(FieldEvent::Escaped),
            "backspace" if to_start => self.edit(cx, |line| line.erase(|_, _| 0)),
            "backspace" if by_word => self.edit(cx, |line| line.erase(Line::word_before)),
            "backspace" => self.edit(cx, |line| line.erase(Line::before)),
            "delete" if by_word => self.edit(cx, |line| line.erase(Line::word_after)),
            "delete" => self.edit(cx, |line| line.erase(Line::after)),
            "a" if command => self.select_all(cx),
            "v" if command => cx.emit(FieldEvent::Pasted),
            "c" if command => self.copy(cx),
            "x" if command => self.cut(cx),
            "z" if command && !shift => self.go_through(Past::undo, cx),
            "z" if command => self.go_through(Past::redo, cx),
            "y" if command && !mac => self.go_through(Past::redo, cx),
            // Letters come through the input handler.
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A key that is another one in a field with several lines.
    fn area_key(&mut self, event: &KeyDownEvent, shift: bool, cx: &mut Context<Self>) -> bool {
        let held = event.keystroke.modifiers;
        let is_far = held.secondary(cx);
        let (Some(_), key) = (self.rows, event.keystroke.key.as_str()) else { return false };
        if key == "enter" && (shift || held.alt) {
            self.edit(cx, |line| {
                line.put(None, "\n");
            });
            return true;
        }
        let Some(area) = &self.area else { return false };
        let (at, end) = (self.line.head, self.line.text.len());
        let row = area.around(at);
        let is_mac = cfg!(target_os = "macos");
        let x = self.aims.unwrap_or_else(|| area.x(at));
        let (to, aims) = match key {
            // To the ends of all of it: those of every field.
            "up" | "down" if is_far => return false,
            "home" | "end" if is_far && !is_mac => return false,
            "up" => (area.moved(at, -1, x).unwrap_or(0), Some(x)),
            "down" => (area.moved(at, 1, x).unwrap_or(end), Some(x)),
            "home" => (row.start, None),
            "end" => (row.end, None),
            "left" if is_mac && is_far => (row.start, None),
            "right" if is_mac && is_far => (row.end, None),
            "backspace"
                if is_mac && is_far && self.line.selected().is_empty() && row.start < at =>
            {
                self.edit(cx, |line| line.erase(|_, _| row.start));
                return true;
            }
            _ => return false,
        };
        self.line.go(to, shift);
        (self.follows, self.aims) = (true, aims);
        cx.notify();
        true
    }

    /// What the Edit menu can have of it now.
    fn answers(&self, field: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        // The input method's, until it is done.
        if self.is_composing() {
            return field;
        }
        let is_selected = !self.line.selected().is_empty();
        field
            .when(self.past.can_undo(), |it| {
                it.on_action(cx.listener(|it, _: &edit::Undo, _, cx| {
                    it.go_through(Past::undo, cx);
                }))
            })
            .when(self.past.can_redo(), |it| {
                it.on_action(cx.listener(|it, _: &edit::Redo, _, cx| {
                    it.go_through(Past::redo, cx);
                }))
            })
            .when(is_selected, |it| {
                it.on_action(cx.listener(|it, _: &edit::Cut, _, cx| it.cut(cx)))
                    .on_action(cx.listener(|it, _: &edit::Copy, _, cx| it.copy(cx)))
            })
            .on_action(cx.listener(|_, _: &edit::Paste, _, cx| cx.emit(FieldEvent::Pasted)))
            .when(!self.line.text.is_empty(), |it| {
                it.on_action(cx.listener(|it, _: &edit::SelectAll, _, cx| it.select_all(cx)))
            })
    }

    fn at(&self, place: Point<Pixels>) -> usize {
        if let Some(area) = &self.area {
            let at = if self.line.text.is_empty() { 0 } else { area.at(place, self.scrolled) };
            return at.min(self.line.text.len());
        }
        let Some((line, bounds)) = &self.drawn else { return 0 };
        if self.line.text.is_empty() {
            return 0;
        }
        line.closest_index_for_x(place.x - bounds.left() + self.scrolled).min(self.line.text.len())
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        if event.click_count > 1 {
            self.select_all(cx);
            return;
        }
        self.dragging = true;
        (self.follows, self.aims) = (true, None);
        self.line.go(self.at(event.position), event.modifiers.shift);
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dragging &= event.pressed_button == Some(MouseButton::Left);
        if self.dragging {
            self.follows = true;
            self.line.go(self.at(event.position), true);
            cx.notify();
        }
    }

    /// Scrolls what is higher than the field, and leaves the rest to what it stands in.
    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(area) = &self.area else { return };
        let by = event.delta.pixel_delta(area.high()).y;
        let to = (self.scrolled - by).clamp(px(0.), area.most_scrolled());
        if to != self.scrolled {
            (self.scrolled, self.follows) = (to, false);
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Where it was drawn last.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.area.as_ref().map(|it| it.bounds).or(self.drawn.as_ref().map(|it| it.1))
    }

    /// How high it is in rows, as wide as it was drawn last.
    fn rows(&self, window: &Window) -> Option<usize> {
        let rows = self.rows?;
        let bounds = self.area.as_ref().map(|it| it.bounds);
        let laid = bounds.map_or(0, |bounds| {
            let (text, size, runs) = self.shaped(window);
            Area::new(text, size, &runs, bounds, window).rows()
        });
        Some(rows.of(laid))
    }

    /// What is written there, and how it looks.
    fn shaped(&self, window: &Window) -> (SharedString, Pixels, Vec<TextRun>) {
        let empty = self.line.text.is_empty();
        let text: SharedString =
            if empty { self.placeholder.clone() } else { self.line.text.clone().into() };
        let style = window.text_style();
        let run = |len: usize, composing: bool| TextRun {
            len,
            font: style.font(),
            color: if empty { self.colors.dim } else { self.colors.text },
            background_color: None,
            underline: composing.then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(self.colors.text),
                wavy: false,
            }),
            strikethrough: None,
        };
        let composing = self.line.composing.clone().unwrap_or(0..0);
        let mut runs = vec![
            run(composing.start, false),
            run(composing.len(), true),
            run(text.len() - composing.end, false),
        ];
        runs.retain(|run| run.len > 0);
        (text, style.font_size.to_pixels(window.rem_size()), runs)
    }

    /// Lays the text out and scrolls it so that the cursor is in sight.
    fn lay(&mut self, bounds: Bounds<Pixels>, window: &Window) {
        let empty = self.line.text.is_empty();
        let (text, size, runs) = self.shaped(window);
        if self.rows.is_some() {
            let area = Area::new(text, size, &runs, bounds, window);
            self.scrolled = match self.follows {
                true => area.scrolled_to(self.line.head, self.scrolled),
                false => self.scrolled.min(area.most_scrolled()),
            };
            self.area = Some(area);
            return;
        }
        let line = window.text_system().shape_line(text, size, &runs, None);
        let cursor = if empty { px(0.) } else { line.x_for_index(self.line.head) };
        let room = bounds.size.width - px(2.);
        self.scrolled = self.scrolled.min(cursor).max(cursor - room).max(px(0.));
        self.drawn = Some((line, bounds));
    }

    fn paint_area(&self, area: &Area, window: &mut Window, cx: &mut App) {
        let selected = self.line.selected();
        for behind in area.boxes(&selected, self.scrolled) {
            window.paint_quad(fill(behind, self.colors.selection));
        }
        area.paint(self.scrolled, window, cx);
        if selected.is_empty() && self.focus.is_focused(window) {
            let at = if self.line.text.is_empty() { 0 } else { self.line.head };
            let cursor = Bounds::new(area.point(at, self.scrolled), size(px(1.5), area.high()));
            window.paint_quad(fill(cursor, self.colors.text));
        }
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        if let Some(area) = &self.area {
            return self.paint_area(area, window, cx);
        }
        let Some((line, bounds)) = &self.drawn else { return };
        let x = |at: usize| bounds.left() - self.scrolled + line.x_for_index(at);
        let selected = self.line.selected();
        let bar = |from: Pixels, to: Pixels| {
            Bounds::from_corners(point(from, bounds.top()), point(to, bounds.bottom()))
        };
        if !selected.is_empty() {
            window.paint_quad(fill(bar(x(selected.start), x(selected.end)), self.colors.selection));
        }
        let origin = point(bounds.left() - self.scrolled, bounds.top());
        let _ = line.paint(origin, bounds.size.height, TextAlign::Left, None, window, cx);
        if selected.is_empty() && self.focus.is_focused(window) {
            let at = if self.line.text.is_empty() { bounds.left() } else { x(self.line.head) };
            window.paint_quad(fill(bar(at, at + px(1.5)), self.colors.text));
        }
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (laid, painted) = (cx.entity(), cx.entity());
        let high = window.line_height() * self.rows(window).unwrap_or(1);
        let role = match self.rows {
            Some(_) => accesskit::Role::MultilineTextInput,
            None => accesskit::Role::SearchInput,
        };
        div()
            .id("field")
            .map(|it| match self.rows {
                // As high as its lines, whatever room there is.
                Some(_) => it.w_full().h(high).flex_none(),
                None => it.size_full(),
            })
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus)
            .role(role)
            .aria_label(self.placeholder.clone())
            .on_key_down(cx.listener(Self::key_down))
            .map(|field| self.answers(field, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .when(self.rows.is_some(), |it| it.on_scroll(cx.listener(Self::wheel)))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        laid.update(cx, |field, _| field.lay(bounds, window));
                    },
                    move |bounds, (), window, cx| paint(&painted, bounds, window, cx),
                )
                .size_full()
                // What it is in may have no height but this one's.
                .min_h(high),
            )
    }
}

fn paint(field: &Entity<Field>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let focus = field.read(cx).focus.clone();
    window.handle_input(&focus, ElementInputHandler::new(bounds, field.clone()), cx);
    field.update(cx, |field, cx| field.paint(window, cx));
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        units: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.line.range(&units);
        *adjusted = Some(self.line.units(&range));
        Some(self.line.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.line.units(&self.line.selected());
        Some(UTF16Selection { range, reversed: self.line.head < self.line.anchor })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.line.composing.as_ref().map(|range| self.line.units(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.line.composing = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        units: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = units.map(|units| self.line.range(&units));
        self.edit(cx, |line| {
            line.put(range, text);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        units: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = units.map(|units| self.line.range(&units));
        self.edit(cx, |line| line.compose(range, text, selected));
    }

    fn bounds_for_range(
        &mut self,
        units: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.line.range(&units);
        if let Some(area) = &self.area {
            let start = area.point(range.start, self.scrolled);
            let end = area.point(range.end, self.scrolled);
            // Of one that goes over several rows, its beginning.
            let right = if end.y == start.y { end.x } else { area.bounds.right() };
            return Some(Bounds::from_corners(start, point(right, start.y + area.high())));
        }
        let (line, bounds) = self.drawn.as_ref()?;
        let x = |at: usize| bounds.left() - self.scrolled + line.x_for_index(at);
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        place: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.at(place);
        Some(self.line.units(&(0..at)).end)
    }
}

#[cfg(test)]
mod tests {
    use gpui::AvailableSpace;

    use super::*;

    fn line(text: &str) -> Line {
        let mut line = Line::default();
        line.put(None, text);
        line
    }

    #[test]
    fn what_a_person_sees_as_one_character_is_one() {
        let mut line = line("aş👩‍💻e\u{301}");
        line.erase(Line::before);
        assert_eq!(line.text, "aş👩‍💻");
        line.erase(Line::before);
        assert_eq!((line.text.as_str(), line.head), ("aş", 3));
        line.go(0, false);
        line.go(line.after(0), true);
        assert_eq!(line.selected(), 0..1);
        line.erase(Line::after);
        assert_eq!(line.text, "ş");
        line.erase(Line::after);
        line.erase(Line::after);
        assert_eq!(line, Line::default());
    }

    #[test]
    fn words_are_gone_over_whole() {
        let mut line = line("one, iki üç");
        assert_eq!(line.word_before(line.head), 9);
        assert_eq!((line.word_after(0), line.word_after(3)), (3, 8));
        line.erase(Line::word_before);
        assert_eq!(line.text, "one, iki ");
    }

    #[test]
    fn a_paste_is_one_line() {
        assert_eq!(line("one\r\ntwo\nthree\tx\r\n").text, "one two three x");
    }

    #[test]
    fn composed_text_is_replaced_until_it_is_done() {
        let mut line = line("a😀b");
        line.go(5, false);
        line.compose(None, "に", Some(1..1));
        line.compose(None, "にほ", Some(1..2));
        assert_eq!(line.text, "a😀にほb");
        assert_eq!((line.composing.clone(), line.selected()), (Some(5..11), 8..11));
        // An input method counts in UTF-16.
        assert_eq!(line.units(&(5..11)), 3..5);
        assert_eq!(line.range(&(3..5)), 5..11);
        line.put(None, "日");
        assert_eq!((line.text.as_str(), line.head, &line.composing), ("a😀日b", 8, &None));
        line.compose(None, "x", None);
        line.compose(None, "", None);
        assert_eq!((line.text.as_str(), &line.composing), ("a😀日b", &None));
    }

    #[test]
    fn units_out_of_place_are_the_ends() {
        assert_eq!([bytes("a😀b", 0), bytes("a😀b", 1), bytes("a😀b", 9)], [0, 1, 6]);
        // In the middle of a pair: after it.
        assert_eq!(bytes("a😀b", 2), 5);
        assert_eq!(line("abc").range(&Range { start: 2, end: 1 }), 2..2);
    }

    /// In a row that has no height of its own there is a line's room for it.
    #[gpui::test]
    fn it_is_as_high_as_its_line(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        let field = cx.update(|_, cx| cx.new(|cx| Field::new("Name", cx)));
        let row = field.clone();
        cx.draw(
            Point::default(),
            size(px(200.), px(100.)).map(AvailableSpace::Definite),
            |_, _| {
                div().flex().items_center().line_height(px(16.)).child(div().w(px(90.)).child(row))
            },
        );
        let drawn = |field: &Field, _: &App| field.drawn.as_ref().unwrap().1.size;
        assert_eq!(field.read_with(cx, drawn), size(px(90.), px(16.)));
    }

    #[test]
    fn an_area_keeps_its_lines() {
        let mut area = Line { has_breaks: true, ..Line::default() };
        area.put(None, "one\r\ntwo\rthree\tx\u{1b}[201~\n");
        assert_eq!(area.text, "one\ntwo\nthree x [201~\n");
    }

    /// Return is the owner's; with Shift it is a line. Up and down go by rows and keep how
    /// far to the right they were.
    #[gpui::test]
    fn keys_in_an_area(cx: &mut gpui::TestAppContext) {
        struct Around(Entity<Field>);
        impl Render for Around {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().w(px(300.)).line_height(px(16.)).child(self.0.clone())
            }
        }
        let mut made = None;
        let window = cx.add_window(|_, cx| {
            let field = cx.new(|cx| Field::area("Task", 2, 3, cx));
            made = Some(field.clone());
            Around(field)
        });
        let field = made.unwrap();
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let tells = heard.clone();
        let _heard = cx.update(|cx| {
            cx.subscribe(&field, move |_, event: &FieldEvent, _| {
                if *event != FieldEvent::Changed {
                    tells.borrow_mut().push(event.clone());
                }
            })
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            window.activate_window();
            window.focus(&field.focus_handle(cx), cx);
        });
        let high = |cx: &gpui::VisualTestContext| {
            field.read_with(cx, |it, _| it.bounds().unwrap().size.height)
        };
        cx.run_until_parked();
        assert_eq!(high(&cx), px(32.));
        cx.simulate_input("abcd");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("x");
        cx.simulate_keystrokes("alt-enter");
        cx.simulate_input("abcdef");
        let stands = |cx: &gpui::VisualTestContext| {
            field.read_with(cx, |it, _| (it.text().to_owned(), it.line.head))
        };
        assert_eq!(stands(&cx), ("abcd\nx\nabcdef".into(), 13));
        assert_eq!(high(&cx), px(48.));
        for (keys, at) in [
            ("left left left", 10),
            ("up", 6),
            ("up", 3),
            ("up", 0),
            ("end", 4),
            ("down", 6),
            ("down", 11),
            ("down", 13),
            ("home", 7),
        ] {
            cx.simulate_keystrokes(keys);
            assert_eq!(stands(&cx).1, at, "{keys}");
        }
        // It grows no further, and what is typed is in sight.
        cx.simulate_keystrokes("end shift-enter shift-enter");
        assert_eq!(high(&cx), px(48.));
        field.read_with(&cx, |it, _| assert_eq!(it.scrolled, px(32.)));
        assert_eq!(*heard.borrow(), []);
        cx.simulate_keystrokes("enter");
        assert_eq!(*heard.borrow(), [FieldEvent::Entered(false)]);
    }
}
