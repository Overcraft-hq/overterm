//! Live Preview: a note's text drawn as what it says, and as it is written on
//! the lines that a caret or a selection is on. What is drawn how is the
//! core's (`overterm_notes::live`); here it is the view's: markup is concealed
//! (`patched/gpui-base`, `conceal.rs`), the rest a decoration. The text is
//! never another: a copy, a search and an edit have what is written.
//!
//! What a line looks like is told to the view with the edit, or the move of
//! the caret, that makes it so: before the frame, never after it.

use std::ops::Range;

use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, Entity, FontStyle, FontWeight, HighlightStyle,
    MouseDownEvent, StrikethroughStyle, Window, fill, point, px, size,
};
use gpui_base::input::{Conceal, TextDecoration, TextDecorationCollection};
use overterm_notes::live::{self, Line, Markup, Shows, Style, To};
use overterm_text::{Change, Edit, Kind, Selection};

use crate::bridge::sorted;
use crate::filling::PIECE;
use crate::look::Look;
use crate::pane::{EditorEvent, EditorPane};

/// A note longer than this is as it is written: all of it is read at every key.
pub(crate) const LONGEST: usize = PIECE;

#[derive(Default)]
pub(crate) struct Live {
    is_on: bool,
    /// Those that have something to draw, in the text's order.
    lines: Vec<Line>,
    /// Which of `lines` are as they are written, for they are being edited.
    written: Vec<usize>,
    /// The button is down: nothing moves under the pointer until it is up, or
    /// a press would select what the line then has there.
    is_held: bool,
    /// The pointer is over what a press opens or ticks.
    is_over: bool,
    styles: Option<TextDecorationCollection>,
    /// Where a link was that was pressed last.
    pressed: Option<usize>,
}

impl Look {
    fn of(&self, style: Style) -> HighlightStyle {
        let named = |name| self.syntax.get(name).and_then(|it| it.color);
        let colored = |color| HighlightStyle { color: Some(color), ..Default::default() };
        let bold = Some(FontWeight::BOLD);
        match style {
            Style::Muted => colored(self.dim),
            Style::Heading => HighlightStyle {
                font_weight: bold,
                ..colored(named("markup.heading").unwrap_or(self.text))
            },
            Style::Strong => HighlightStyle { font_weight: bold, ..Default::default() },
            Style::Emphasis => {
                HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() }
            }
            Style::Struck => HighlightStyle {
                strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }),
                ..Default::default()
            },
            Style::Marked => HighlightStyle {
                background_color: Some(self.caution.opacity(0.3)),
                ..Default::default()
            },
            Style::Code => HighlightStyle {
                background_color: Some(self.raised),
                ..colored(named("markup.raw").unwrap_or(self.text))
            },
            Style::Math => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..colored(named("markup.raw").unwrap_or(self.text))
            },
            Style::Link => colored(self.note),
            Style::Tag => HighlightStyle {
                background_color: Some(self.note.opacity(0.12)),
                ..colored(self.note)
            },
            Style::Callout => HighlightStyle { font_weight: bold, ..colored(self.note) },
        }
    }
}

/// What stands where markup is written: letters that the editor's own font has.
fn label(shows: &Shows) -> String {
    match shows {
        // The rule is painted over its empty line.
        Shows::Nothing | Shows::Rule => String::new(),
        Shows::Quote(depth) => format!("{} ", "▎".repeat(*depth)),
        Shows::Bullet => "•".to_owned(),
        Shows::Task { is_done: true, .. } => "✓".to_owned(),
        Shows::Task { is_done: false, .. } => "□".to_owned(),
    }
}

/// A line's styles side by side, a later one over the earlier: the view has
/// one style to a place.
fn flat(styles: &[(Range<usize>, Style)], look: &Look) -> Vec<TextDecoration> {
    let mut edges: Vec<usize> = styles.iter().flat_map(|(it, _)| [it.start, it.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    let part = |edges: &[usize]| {
        let part = edges[0]..edges[1];
        let here = styles.iter().filter(|(it, _)| it.start <= part.start && part.end <= it.end);
        let style = here.map(|(_, style)| look.of(*style)).reduce(HighlightStyle::highlight)?;
        Some(TextDecoration::new(part, style))
    };
    edges.windows(2).filter_map(part).collect()
}

impl EditorPane {
    /// Draws the text as a note's Live Preview, or as it is written.
    pub fn set_live_preview(&mut self, is_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.live.is_on != is_on {
            self.live.is_on = is_on;
            self.live_numbers(window, cx);
            self.live_reads(cx);
            cx.notify();
        }
    }

    pub fn is_live_preview(&self) -> bool {
        self.live.is_on
    }

    /// As Obsidian, it has no line numbers.
    fn live_numbers(&self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = self.options.line_numbers && !self.is_line() && !self.live.is_on;
        self.view.update(cx, |view, cx| view.set_line_number(numbers, window, cx));
    }

    /// Another view, which knows nothing of it.
    pub(crate) fn live_enters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.live.styles = None;
        if self.live.is_on {
            self.live_numbers(window, cx);
            self.live_draws(cx);
        }
    }

    /// The text is another.
    pub(crate) fn live_reads(&mut self, cx: &mut Context<Self>) {
        if !self.live.is_on && self.live.lines.is_empty() {
            return;
        }
        let text = self.document.buffer().text();
        let is_read = self.live.is_on && self.filling.is_none() && text.len() <= LONGEST;
        self.live.lines = if is_read { live::read(&text.to_string()) } else { Vec::new() };
        self.live_draws(cx);
    }

    /// The selections may be others.
    pub(crate) fn live_looks(&mut self, cx: &mut Context<Self>) {
        if self.live.is_on && !self.live.is_held && self.live_written(cx) != self.live.written {
            self.live_draws(cx);
        }
    }

    fn live_written(&self, cx: &App) -> Vec<usize> {
        let selections = sorted(&self.places(cx));
        let lines = &self.live.lines;
        let touched = |it: &Selection| {
            let first = lines.partition_point(|line| line.together.end < it.start);
            first..lines.partition_point(|line| line.together.start <= it.end).max(first)
        };
        let mut written: Vec<usize> = selections.iter().flat_map(touched).collect();
        // Two selections may be in one comment.
        written.sort_unstable();
        written.dedup();
        written
    }

    /// Tells the view.
    pub(crate) fn live_draws(&mut self, cx: &mut Context<Self>) {
        self.live.written = self.live_written(cx);
        let mut written = self.live.written.iter().peekable();
        let (mut conceals, mut styles) = (Vec::new(), Vec::new());
        for (at, line) in self.live.lines.iter().enumerate() {
            if written.next_if_eq(&&at).is_some() {
                let markup = line.markup.iter().map(|it| (it.range.clone(), Style::Muted));
                let all: Vec<_> = line.styles.iter().cloned().chain(markup).collect();
                styles.extend(flat(&all, &self.look));
            } else {
                styles.extend(flat(&line.styles, &self.look));
                conceals.extend(line.markup.iter().map(|Markup { range, shows }| Conceal {
                    range: range.clone(),
                    label: label(shows).into(),
                }));
            }
        }
        let collection = self.live.styles.get_or_insert_with(|| {
            self.view.update(cx, |view, cx| view.create_decorations_collection(Vec::new(), cx))
        });
        collection.set(styles, cx);
        self.view.update(cx, |view, cx| view.set_conceals(conceals, cx));
    }

    // What the pointer does

    /// The line a letter is on, when that is drawn as what it says.
    fn live_line(&self, letter: usize) -> Option<&Line> {
        let lines = &self.live.lines;
        let at = lines.partition_point(|line| line.range.end <= letter);
        let line = lines.get(at).filter(|line| line.range.contains(&letter))?;
        self.live.written.binary_search(&at).is_err().then_some(line)
    }

    fn live_link(&self, letter: usize) -> Option<&To> {
        let links = &self.live_line(letter)?.links;
        links.iter().find(|(it, _)| it.contains(&letter)).map(|(_, to)| to)
    }

    /// Where the status of a box is, and whether it is done.
    fn live_box(&self, letter: usize) -> Option<(Selection, bool)> {
        let markup = &self.live_line(letter)?.markup;
        let boxed = markup.iter().find(|it| it.range.contains(&letter))?;
        match &boxed.shows {
            Shows::Task { status, is_done } => Some((status.clone(), *is_done)),
            _ => None,
        }
    }

    /// A press on a box ticks its task, one on a link opens it. On a line that
    /// is being edited it goes to the letters, as anywhere.
    pub(crate) fn live_pressed(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.live.is_on {
            return false;
        }
        self.live.is_held = true;
        let is_plain = event.click_count == 1 && !event.modifiers.modified();
        let Some(letter) = self.letter_at(event.position, cx).filter(|_| is_plain) else {
            return false;
        };
        if let Some(to) = self.live_link(letter).cloned() {
            self.live.pressed = Some(letter);
            cx.emit(EditorEvent::Follow(to));
        } else if let Some((status, is_done)) = self.live_box(letter)
            && self.can_edit()
        {
            let change = Change::new(status, if is_done { " " } else { "x" });
            let edit = Edit::carrying(vec![change], &sorted(&self.standing(cx)));
            self.edit(edit, Kind::Command, window, cx);
        } else {
            return false;
        }
        self.live.is_held = false;
        true
    }

    /// What was pressed on goes nowhere: the caret goes there, as into any text.
    pub fn go_to_pressed(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.live.pressed.take().filter(|at| *at <= self.text().len()) {
            self.select(std::slice::from_ref(&(at..at)), cx);
        }
    }

    /// The button is up, wherever that was.
    pub(crate) fn live_released(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.live.is_held) {
            self.live_looks(cx);
        }
    }

    /// The pointer is over this letter, or over none.
    pub(crate) fn live_pointed(&mut self, letter: Option<usize>, cx: &mut Context<Self>) {
        let does = |at| self.live_link(at).is_some() || self.live_box(at).is_some();
        let is_over = letter.is_some_and(does);
        if is_over != self.live.is_over {
            self.live.is_over = is_over;
            cx.notify();
        }
    }

    /// The lines across, and the pointer's hand.
    pub(crate) fn paint_live(pane: &Entity<Self>, window: &mut Window, cx: &App) {
        let this = pane.read(cx);
        if !this.live.is_on {
            return;
        }
        if this.live.is_over {
            window.set_window_cursor_style(CursorStyle::PointingHand);
        }
        let view = this.view.read(cx);
        let (Some(seen), Some(area), Some(height)) =
            (this.seen(cx), view.text_bounds(), view.line_height())
        else {
            return;
        };
        let left = view.text_origin_offset().unwrap_or_default();
        let area = Bounds::from_corners(area.origin + point(left, px(0.)), area.bottom_right());
        let first = this.live.lines.partition_point(|line| line.range.end < seen.start);
        let rules = this.live.lines[first..].iter().enumerate();
        let rules = rules.take_while(|(_, line)| line.range.start <= seen.end);
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            for (at, line) in rules {
                let rule = line.markup.iter().find(|it| it.shows == Shows::Rule);
                let is_written = this.live.written.binary_search(&(first + at)).is_ok();
                let Some(rule) = rule.filter(|_| !is_written) else { continue };
                let end = rule.range.end..rule.range.end;
                let Some(place) = view.range_to_bounds(&end) else { continue };
                let from = point(place.origin.x, place.origin.y + (height / 2.).floor());
                let width = area.right() - from.x - height;
                window.paint_quad(fill(
                    Bounds::new(from, size(width.max(px(0.)), px(1.))),
                    this.look.dim.opacity(0.5),
                ));
            }
        });
    }

    /// The text as it is seen, for a test.
    #[cfg(test)]
    pub(crate) fn drawn(&self, cx: &App) -> String {
        let mut text = self.text().to_string();
        for Conceal { range, label } in self.view.read(cx).conceals().iter().rev() {
            text.replace_range(range.clone(), label);
        }
        text
    }

    #[cfg(test)]
    pub(crate) fn drawn_styles(&self, cx: &App) -> Vec<Range<usize>> {
        self.live.styles.as_ref().map_or(Vec::new(), |it| it.get_ranges(cx))
    }
}
