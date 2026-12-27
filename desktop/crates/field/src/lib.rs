//! One line of text to type in: a search, a name. What is put on the clipboard
//! and taken from it is the owner's to do, and so are the keys that mean
//! something to the owner.

use gpui::{
    App, Bounds, Context, CursorStyle, Div, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Render, ShapedLine, SharedString, Stateful, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, accesskit, canvas, div, fill, point, prelude::*, px,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation as _;

pub mod chosen;
pub mod edit;
pub mod here;
pub mod keyboard;
mod past;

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
    /// selection. One line is all there is: a break becomes a blank.
    fn put(&mut self, range: Option<Range<usize>>, new: &str) -> Range<usize> {
        let range = range.or_else(|| self.composing.take()).unwrap_or_else(|| self.selected());
        self.composing = None;
        let new = new.trim_end_matches(['\r', '\n']).replace("\r\n", " ");
        let new: String =
            new.chars().map(|char| if char.is_control() { ' ' } else { char }).collect();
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
    scrolled: Pixels,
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
            scrolled: px(0.),
            dragging: false,
        }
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
        (self.line, self.past) = Default::default();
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
        self.line.go(self.at(event.position), event.modifiers.shift);
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dragging &= event.pressed_button == Some(MouseButton::Left);
        if self.dragging {
            self.line.go(self.at(event.position), true);
            cx.notify();
        }
    }

    /// Lays the text out and scrolls it so that the cursor is in sight.
    /// Where it was drawn last.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.drawn.as_ref().map(|it| it.1)
    }

    fn lay(&mut self, bounds: Bounds<Pixels>, window: &Window) {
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
        let size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(text, size, &runs, None);
        let cursor = if empty { px(0.) } else { line.x_for_index(self.line.head) };
        let room = bounds.size.width - px(2.);
        self.scrolled = self.scrolled.min(cursor).max(cursor - room).max(px(0.));
        self.drawn = Some((line, bounds));
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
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
        div()
            .id("field")
            .size_full()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus)
            .role(accesskit::Role::SearchInput)
            .aria_label(self.placeholder.clone())
            .on_key_down(cx.listener(Self::key_down))
            .map(|field| self.answers(field, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        laid.update(cx, |field, _| field.lay(bounds, window));
                    },
                    move |bounds, (), window, cx| paint(&painted, bounds, window, cx),
                )
                .size_full()
                // What it is in may have no height but this one's.
                .min_h(window.line_height()),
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
    use gpui::{AvailableSpace, size};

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
}
