//! The system's input methods: accents put together from two keys, Japanese
//! and Chinese, dictation, the emoji picker. The pane has no text for them to
//! edit: only what is being composed is theirs, the rest is typed.

use crate::pane::TerminalPane;
use gpui::{App, Bounds, Entity, InputHandler, Pixels, Point, UTF16Selection, WeakEntity, Window};
use std::ops::Range;

/// The system's window keeps this past its closing, so it doesn't hold the
/// pane, nor the shell in it.
pub struct PaneInput(WeakEntity<TerminalPane>);

impl PaneInput {
    pub fn new(pane: &Entity<TerminalPane>) -> Self {
        Self(pane.downgrade())
    }
}

impl InputHandler for PaneInput {
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        let range = self.0.upgrade()?.read(cx).composing_selection();
        Some(UTF16Selection { range, reversed: false })
    }

    fn marked_text_range(&mut self, _: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        let length = self.0.upgrade()?.read(cx).composing().encode_utf16().count();
        (length > 0).then_some(0..length)
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        let units: Vec<u16> = self.0.upgrade()?.read(cx).composing().encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        units.get(range).map(String::from_utf16_lossy)
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let _ = self.0.update(cx, |pane, cx| pane.composed(text, window, cx));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let _ = self.0.update(cx, |pane, cx| pane.compose(text, selected, window, cx));
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        // What was there stays, as typed text.
        let _ = self.0.update(cx, |pane, cx| {
            let text = pane.composing().to_owned();
            pane.composed(&text, window, cx);
        });
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.0.upgrade()?.read(cx).composing_bounds(range.start)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }

    /// A key held repeats: a menu of accents has no place in a terminal.
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }

    /// Copy mode's keys are keys, unless a text is typed in it.
    fn prefers_ime_for_printable_keys(&mut self, _: &mut Window, cx: &mut App) -> bool {
        self.0.upgrade().is_none_or(|it| it.read(cx).types_text())
    }
}
