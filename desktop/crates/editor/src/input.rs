//! What is typed, and what an input method composes, on its way to the buffer.
//! The view answers the system's questions (where a letter is, what is
//! selected); only what changes the text comes here instead.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, Entity, EntityInputHandler,
    InputHandler, Pixels, Point, TextInputConfiguration, UTF16Selection, Window,
};
use gpui_base::input::EditorState;
use overterm_text::{Change, Edit, Kind, Selection, commands, position};

use crate::bridge::{Place, sorted};
use crate::pane::EditorPane;

/// Registered over the view's own at every frame: GPUI asks the last one.
pub(crate) struct Typing {
    pane: Entity<EditorPane>,
    view: ElementInputHandler<EditorState>,
}

impl Typing {
    pub fn new(
        pane: Entity<EditorPane>,
        bounds: Bounds<Pixels>,
        view: Entity<EditorState>,
    ) -> Self {
        Self { pane, view: ElementInputHandler::new(bounds, view) }
    }
}

impl InputHandler for Typing {
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.pane.update(cx, |pane, cx| pane.type_text(range, text, window, cx));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.pane.update(cx, |pane, cx| pane.compose(range, text, selected, window, cx));
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        if let Some(text) = item.text() {
            self.pane.update(cx, |pane, cx| pane.put(&text, window, cx));
        }
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.view.selected_text_range(ignore_disabled_input, window, cx)
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        let units = self.pane.read(cx).composed_command().map(|text| text.encode_utf16().count());
        let Some(units) = units else { return self.view.marked_text_range(window, cx) };
        // It is in no text; the system is told of it so that the next key goes
        // to the input method too.
        let at = self.view.selected_text_range(true, window, cx).map_or(0, |at| at.range.start);
        Some(at..at + units)
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.view.text_for_range(range, adjusted, window, cx)
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        if self.pane.read(cx).composed_command().is_some() {
            self.pane.update(cx, |pane, cx| pane.compose_command("", cx));
        }
        self.view.unmark_text(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.view.bounds_for_range(range, window, cx)
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Bounds<Pixels>> {
        self.view.selection_bounds_for_range(range, window, cx)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.view.character_index_for_point(point, window, cx)
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) {
        self.view.set_selected_text_range(range, window, cx);
    }

    fn element_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.view.element_bounds(window, cx)
    }

    fn text_length_utf16(&mut self, window: &mut Window, cx: &mut App) -> Option<usize> {
        self.view.text_length_utf16(window, cx)
    }

    fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.view.accepts_text_input(window, cx)
    }

    fn text_input_editable_range(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Range<usize>> {
        self.view.text_input_editable_range(window, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, window: &mut Window, cx: &mut App) -> bool {
        // Where a letter is a command, it is one whatever the input method.
        self.pane.read(cx).types() && self.view.prefers_ime_for_printable_keys(window, cx)
    }

    fn text_input_configuration(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> TextInputConfiguration {
        self.view.text_input_configuration(window, cx)
    }
}

/// What an input method is putting together: in the text already, and marked
/// there, but not yet typed.
#[derive(Debug)]
pub(crate) struct Composing {
    at: Selection,
    /// The selections when it began. Only one composes; when there are more,
    /// what comes of it goes to all of them.
    began_at: Vec<Place>,
    /// Which text it was then.
    began: overterm_text::State,
}

/// `texts` in the place of `selections`, a caret after each. One text is
/// every selection's.
pub(crate) fn put_at(selections: &[Selection], texts: &[&str]) -> Edit {
    let texts = texts.iter().cycle();
    let mut edit = Edit::default();
    let mut moved = 0isize;
    for (place, text) in selections.iter().zip(texts) {
        let caret = place.start.saturating_add_signed(moved) + text.len();
        moved += text.len() as isize - place.len() as isize;
        edit.changes.push(Change::new(place.clone(), *text));
        edit.selections.push(caret..caret);
    }
    edit
}

impl EditorPane {
    /// Typed: at every caret, or in place of `range`, which the system says in
    /// UTF-16 units (an accent chosen for a letter that is there already).
    pub(crate) fn type_text(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.types() || self.is_beside() {
            self.type_commands(text, window, cx);
            return;
        }
        if !self.can_edit() {
            return;
        }
        let typed = text;
        let text = self.fitting(typed);
        let composed = self.composing(cx);
        let given = range.map(|range| self.place_of(range));
        let place = match composed {
            Some(composing) if given.is_none() && composing.began_at.len() > 1 => {
                self.compose_nothing(&composing, window, cx);
                None
            }
            Some(composing) => Some(given.unwrap_or(composing.at)),
            None => given,
        };
        let selections = sorted(&self.standing(cx));
        let edit = if let Some(place) = place {
            put_at(&[place], &[&text])
        } else {
            let mut chars = text.chars();
            let only = chars.next().filter(|_| chars.next().is_none());
            let language = self.language_id();
            only.filter(|_| !self.is_line())
                .and_then(|char| commands::type_character(self.text(), &selections, char, language))
                .unwrap_or_else(|| put_at(&selections, &[&text]))
        };
        self.edit(edit, Kind::Typing, window, cx);
        self.completion_hears(typed, cx);
        self.signature_hears(typed, cx);
    }

    /// An input method's text so far, in the place of what it had before.
    /// `selected` is where its own caret is, in the UTF-16 units of `text`.
    pub(crate) fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.types() || self.is_beside() {
            self.compose_command(text, cx);
            return;
        }
        if !self.can_edit() {
            return;
        }
        self.dismiss_completion(cx);
        if self.filling.as_ref().is_some_and(|filling| filling.going().is_some()) {
            // It composes in the view, which has to have the place.
            self.fill_whole(window, cx);
        }
        let before = self.places(cx);
        let composing = self.composing(cx).unwrap_or_else(|| {
            // One step of its own, for it may have to be taken back.
            self.document.buffer_mut().end_step();
            let began = self.document.buffer().state();
            Composing { at: before[0].0.clone(), began_at: before.clone(), began }
        });
        let asked = range.clone().map(|range| self.place_of(range));
        let at = asked.unwrap_or(composing.at);
        let marked = at.start..at.start + text.len();
        let byte = |units: usize| {
            let mut seen = 0;
            let rest = text.char_indices().find(|(_, char)| {
                seen += char.len_utf16();
                seen > units
            });
            at.start + rest.map_or(text.len(), |(byte, _)| byte)
        };
        let caret = match &selected {
            Some(range) => byte(range.start)..byte(range.end),
            None => marked.end..marked.end,
        };
        let edit = Edit { changes: vec![Change::new(at, text)], selections: vec![caret] };
        let buffer = self.document.buffer_mut();
        let Ok(applied) = buffer.edit(edit, Kind::Typing, &sorted(&before)) else {
            debug_assert!(false, "the view's own place");
            return;
        };
        self.view.update(cx, |view, cx| {
            // The one thing the view does by itself: only so does it know the
            // text as marked, and draw it so.
            view.set_readonly(false, cx);
            view.replace_and_mark_text_in_range(range, text, selected, window, cx);
            view.set_readonly(true, cx);
        });
        let gave_up = text.is_empty();
        if !gave_up {
            self.composing = Some(Composing { at: marked, ..composing });
        } else if self.document.buffer().state() == composing.began {
            self.view.update(cx, |view, cx| view.set_selections(composing.began_at, cx));
        }
        self.followed(&applied.splices, window, cx);
    }

    /// Takes back what was composed at one caret of many.
    fn compose_nothing(
        &mut self,
        composing: &Composing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.document.buffer().state() != composing.began
            && let Some(applied) = self.document.buffer_mut().undo()
        {
            self.follow(applied, window, cx);
        }
        let places = composing.began_at.clone();
        self.view.update(cx, |view, cx| view.set_selections(places, cx));
    }

    /// What is being composed, taken: None too when the view has ended it by
    /// itself, as it does for a click elsewhere.
    fn composing(&mut self, cx: &App) -> Option<Composing> {
        self.composing.take().filter(|_| self.view.read(cx).is_composing())
    }

    /// Of UTF-16 units, as the system counts.
    fn place_of(&self, range: Range<usize>) -> Selection {
        let place = |units| position::from_utf16(self.text(), units);
        place(range.start)..place(range.end.max(range.start))
    }
}
