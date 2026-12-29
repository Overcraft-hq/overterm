//! What is known of the word under the pointer, or of the caret's when a key
//! asks for it: what is wrong with it, and what the language server says.
//! With the key that opens links held, a word is one: to its definition.

use std::time::Duration;

use gpui::{
    App, ContentMask, Context, CursorStyle, Entity, Modifiers, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Role, ScrollHandle, SharedString, Task,
    UnderlineStyle, Window, div, point, prelude::*, px,
};
use gpui_base::input::InputHitArea;
use overterm_lsp::Severity;
use overterm_text::{Line, Rope, Selection, position};

use crate::keys;
use crate::matching::is_name;
use crate::pane::{EditorEvent, EditorPane};
use crate::picker::raised;
use crate::popup::{Popup, child};
use crate::problems;
use crate::prose::{self, Block};

/// The pointer rests on a word for so long before it is asked about.
const RESTS: Duration = Duration::from_millis(450);
/// And has so long to go from the word to what is said of it.
const LEAVES: Duration = Duration::from_millis(300);
/// A name longer than this isn't looked through.
const LONGEST: usize = 256;

/// How bad it is, what it is, and who says so.
type Said = (Severity, String, Option<String>);

pub(crate) struct Hover {
    /// The letter that was asked about, and its word.
    letter: usize,
    place: Selection,
    problems: Vec<Said>,
    about: Vec<Block>,
    asking: Option<Task<()>>,
    /// Asked for with a key: the pointer has no say in it.
    by_key: bool,
    /// The pointer is over it.
    is_entered: bool,
    scroll: ScrollHandle,
}

/// Where the pointer is over the text, and what comes of it.
#[derive(Default)]
pub(crate) struct Pointer {
    at: Option<Point<Pixels>>,
    waiting: Option<Task<()>>,
    /// The word that goes to its definition when it is clicked.
    link: Option<Selection>,
}

/// The name around a letter, or the letter alone where there is none.
fn word_at(text: &Rope, letter: usize) -> Selection {
    fn length(chars: impl Iterator<Item = char>) -> usize {
        chars.take(LONGEST).take_while(|char| is_name(*char)).map(char::len_utf8).sum()
    }
    match length(text.chars_at(letter)) {
        0 => letter..position::letter_after(text, letter),
        after => letter - length(text.chars_at(letter).reversed())..letter + after,
    }
}

impl EditorPane {
    /// The letter under a point of the window; None past a line's end.
    pub(crate) fn letter_at(&self, at: Point<Pixels>, cx: &App) -> Option<usize> {
        let view = self.view.read(cx);
        let hit = view.hit_test(at).filter(|hit| !hit.spacer)?;
        let InputHitArea::Text { offset, .. } = hit.area else { return None };
        let height = view.line_height()?;
        let start = |place: usize| view.range_to_bounds(&(place..place)).map(|one| one.origin);
        let text = self.text();
        // It says the nearest place between two letters.
        let letter = match start(offset)? {
            place if place.x <= at.x => offset,
            _ => position::letter_before(text, offset),
        };
        let place = start(letter).filter(|one| one.y <= at.y && at.y < one.y + height)?;
        if letter >= Line::at(text, letter).text_end {
            return None;
        }
        // The last one of a row that is wrapped has its end in the next.
        let end = start(position::letter_after(text, letter)).filter(|end| end.y == place.y);
        let end = end.map_or(place.x + height, |end| end.x);
        (place.x <= at.x && at.x < end).then_some(letter)
    }

    // What the pointer does

    pub(crate) fn pointer_moves(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pointer.at = Some(event.position);
        self.pointer_is_at(Some(event.position), cx);
        self.find_link(event.modifiers, cx);
        if event.pressed_button.is_none() {
            // It came up where nobody told of it.
            self.live_released(cx);
        }
        if self.is_live_preview() {
            self.live_pointed(self.letter_at(event.position, cx), cx);
        }
        let is_known =
            self.service.server.is_some() || self.options.knower.is_some() || self.note.is_some();
        if !is_known && self.service.problems.is_empty() {
            return;
        }
        if event.pressed_button.is_some() {
            self.leave_hover(cx);
            return;
        }
        let shown = self.hover.as_ref().filter(|hover| !hover.by_key);
        let is_shown = shown.is_some();
        if let Some(place) = shown.map(|hover| hover.place.clone())
            && self.letter_at(event.position, cx).is_some_and(|letter| place.contains(&letter))
        {
            self.pointer.waiting = None;
            return;
        }
        self.pointer.waiting = Some(cx.spawn(async move |pane, cx| {
            let mut left = RESTS;
            if is_shown {
                cx.background_executor().timer(LEAVES).await;
                let _ = pane.update(cx, |pane, cx| pane.leave_if_outside(cx));
                left -= LEAVES;
            }
            cx.background_executor().timer(left).await;
            let _ = pane.update(cx, |pane, cx| {
                let letter = pane.pointer.at.and_then(|at| pane.letter_at(at, cx));
                if let Some(letter) = letter
                    && pane.completing.is_none()
                    && !pane.hover.as_ref().is_some_and(|hover| hover.is_entered)
                {
                    pane.hover_at(letter, false, cx);
                }
            });
        }));
    }

    /// Whether the pointer is over the text, and over nothing that lies there.
    pub(crate) fn pointer_enters(&mut self, enters: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if *enters {
            return;
        }
        self.pointer = Pointer::default();
        self.pointer_is_at(None, cx);
        self.live_pointed(None, cx);
        cx.notify();
        self.leave_soon(cx);
    }

    fn leave_soon(&mut self, cx: &mut Context<Self>) {
        if self.hover.as_ref().is_some_and(|hover| !hover.by_key) {
            self.pointer.waiting = Some(cx.spawn(async move |pane, cx| {
                cx.background_executor().timer(LEAVES).await;
                let _ = pane.update(cx, |pane, cx| pane.leave_if_outside(cx));
            }));
        }
    }

    fn leave_if_outside(&mut self, cx: &mut Context<Self>) {
        if self.hover.as_ref().is_some_and(|hover| !hover.is_entered && !hover.by_key) {
            self.leave_hover(cx);
        }
    }

    pub(crate) fn leave_hover(&mut self, cx: &mut Context<Self>) {
        self.pointer.waiting = None;
        if self.hover.take().is_some() {
            cx.notify();
        }
    }

    /// The text is another; under the pointer too.
    pub(crate) fn hover_goes(&mut self) {
        (self.hover, self.pointer.link) = (None, None);
    }

    /// Before the view hears of it.
    pub(crate) fn pointer_presses(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_hover(cx);
        if event.button == MouseButton::Middle {
            self.paste_primary(event, window, cx);
        }
        if event.button != MouseButton::Left {
            return;
        }
        if self.presses_arrow(event.position, window, cx)
            || self.presses_mark(event.position, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        if self.live_pressed(event, window, cx) {
            cx.stop_propagation();
            self.take_keyboard(window, cx);
            return;
        }
        if event.click_count != 1 {
            return;
        }
        self.pointer.at = Some(event.position);
        self.find_link(event.modifiers, cx);
        if let Some(link) = self.pointer.link.take() {
            cx.stop_propagation();
            self.take_keyboard(window, cx);
            match self.named_in_note(link.start) {
                Some((_, to)) => cx.emit(EditorEvent::Follow(to)),
                None => self.go_to_definition(link.start, window, cx),
            }
        }
    }

    pub(crate) fn modifiers_change(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find_link(event.modifiers, cx);
    }

    /// The word under the pointer is a link while the key for it is held.
    fn find_link(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        let is_known = self.service.server.is_some() || self.note.is_some();
        let is_held = modifiers == Modifiers::secondary_key(cx) && is_known;
        let at = self.pointer.at.filter(|_| is_held);
        let letter = at.and_then(|at| self.letter_at(at, cx));
        let is_a_name = |letter: &usize| is_name(self.text().char(*letter));
        let link = match (&self.note, letter) {
            (Some(_), Some(letter)) => self.named_in_note(letter).map(|(place, _)| place),
            _ => letter.filter(is_a_name).map(|letter| word_at(self.text(), letter)),
        };
        if link != self.pointer.link {
            self.pointer.link = link;
            cx.notify();
        }
    }

    pub(crate) fn paint_link(pane: &Entity<Self>, window: &mut Window, cx: &App) {
        let this = pane.read(cx);
        let Some(link) = &this.pointer.link else { return };
        let view = this.view.read(cx);
        let (Some(area), Some(height)) = (view.text_bounds(), view.line_height()) else { return };
        window.set_window_cursor_style(CursorStyle::PointingHand);
        let style = UnderlineStyle { thickness: px(1.), color: Some(this.look.text), wavy: false };
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            for (start, width) in problems::rows(view, this.text(), link, area, height) {
                window.paint_underline(start + point(px(0.), height - px(3.)), width, &style);
            }
        });
    }

    // What is said

    pub(crate) fn show_hover(
        &mut self,
        _: &keys::ShowHover,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hover_at_caret(cx);
    }

    pub(crate) fn hover_at_caret(&mut self, cx: &mut Context<Self>) {
        self.hover_at(self.letter_at_caret(cx), true, cx);
    }

    /// The word the caret is in, or right after.
    pub(crate) fn word_at_caret(&self, cx: &App) -> Selection {
        word_at(self.text(), self.letter_at_caret(cx))
    }

    fn letter_at_caret(&self, cx: &App) -> usize {
        let caret = self.standing(cx)[0].0.start;
        let text = self.text();
        let is_a_name = |at: usize| at < text.len() && is_name(text.char(at));
        let before = position::letter_before(text, caret);
        let is_after = !is_a_name(caret) && before < caret && is_a_name(before);
        if is_after { before } else { caret }
    }

    /// What is wrong at a letter, the worst first.
    fn problems_here(&self, letter: usize, by_key: bool) -> Vec<Said> {
        let is_here = |one: &Selection| {
            one.contains(&letter)
                || (one.start <= letter && letter <= one.end && by_key)
                || *one == (letter..letter)
        };
        let mut problems: Vec<_> = self
            .service
            .problems
            .iter()
            .filter(|one| is_here(&one.range))
            .map(|one| (one.severity, one.message.trim().to_owned(), one.source.clone()))
            .collect();
        problems.sort_by_key(|(severity, _, _)| *severity);
        problems
    }

    /// Another file was righted, or the server has read more: what is said of
    /// the word is what is wrong with it now.
    pub(crate) fn hover_follows_problems(&mut self, cx: &mut Context<Self>) {
        let Some((letter, by_key)) = self.hover.as_ref().map(|hover| (hover.letter, hover.by_key))
        else {
            return;
        };
        let problems = self.problems_here(letter, by_key);
        let Some(hover) = &mut self.hover else { return };
        hover.problems = problems;
        if hover.asking.is_none() && hover.about.is_empty() && hover.problems.is_empty() {
            self.hover = None;
        }
        cx.notify();
    }

    fn hover_at(&mut self, letter: usize, by_key: bool, cx: &mut Context<Self>) {
        let named = self.named_in_note(letter);
        let place = named.as_ref().map(|(place, _)| place.clone());
        let place = place.unwrap_or_else(|| word_at(self.text(), letter));
        let problems = self.problems_here(letter, by_key);
        let glance = self.note.clone().zip(named).and_then(|(note, (_, to))| {
            let glance = note.glance(&to, &self.document.buffer().text().clone(), cx)?;
            Some(cx.spawn(async move |pane, cx| {
                let about = glance.await.map(|it| prose::blocks(&it)).unwrap_or_default();
                let _ = pane.update(cx, |pane, cx| pane.hover_came(about, cx));
            }))
        });
        let server = self.service.server.as_ref().filter(|_| glance.is_none());
        let asking = server.map(|server| {
            let answer = server.hover(letter);
            cx.spawn(async move |pane, cx| {
                let answer = answer.await;
                let _ = pane.update(cx, |pane, cx| {
                    let about = match &answer {
                        Ok(Some(about)) => prose::blocks(&about.markdown),
                        _ => Vec::new(),
                    };
                    pane.hover_came(about, cx);
                });
            })
        });
        let asking = glance.or(asking);
        let knower = self.options.knower.clone().filter(|_| asking.is_none());
        let asking = asking.or_else(|| {
            let says = knower?.0.says(self.text(), letter, by_key, cx);
            Some(cx.spawn(async move |pane, cx| {
                let about = says.await.map(|it| prose::blocks(&it.markdown)).unwrap_or_default();
                let _ = pane.update(cx, |pane, cx| pane.hover_came(about, cx));
            }))
        });
        let is_all = asking.is_none();
        self.hover = Some(Hover {
            letter,
            place,
            problems,
            about: Vec::new(),
            asking,
            by_key,
            is_entered: false,
            scroll: ScrollHandle::new(),
        });
        if is_all {
            self.hover_came(Vec::new(), cx);
        }
        cx.notify();
    }

    fn hover_came(&mut self, about: Vec<Block>, cx: &mut Context<Self>) {
        let Some(hover) = &mut self.hover else { return };
        (hover.about, hover.asking) = (about, None);
        if hover.about.is_empty() && hover.problems.is_empty() {
            let by_key = hover.by_key;
            self.hover = None;
            if by_key {
                self.say("Nothing is known about this", cx);
            }
        }
        cx.notify();
    }

    /// What it says, in lines.
    fn hover_text(hover: &Hover) -> String {
        let problems = hover.problems.iter().map(|(_, message, _)| message.as_str());
        problems.chain(hover.about.iter().map(Block::text)).collect::<Vec<_>>().join("\n")
    }

    #[cfg(test)]
    pub(crate) fn link(&self) -> Option<Selection> {
        self.pointer.link.clone()
    }

    #[cfg(test)]
    pub(crate) fn hovered(&self) -> Option<String> {
        let hover = self.hover.as_ref()?;
        let text = Self::hover_text(hover);
        (!text.is_empty()).then(|| format!("{}: {text}", self.text().slice(hover.place.clone())))
    }

    pub(crate) fn hover_popup(&mut self, cx: &mut Context<Self>) -> Option<Popup> {
        let hover = self.hover.as_ref()?;
        if hover.about.is_empty() && hover.problems.is_empty() {
            return None;
        }
        let at = self.pin(hover.place.start, cx)?;
        let (hover, look) = (self.hover.as_ref()?, &self.look);
        let problem = |(severity, message, source): &(Severity, String, Option<String>)| {
            div()
                .child(
                    div()
                        .text_color(problems::color(*severity, look))
                        .child(SharedString::from(message.clone())),
                )
                .children(source.as_ref().map(|source| {
                    div().text_color(look.dim).child(SharedString::from(source.clone()))
                }))
        };
        let has_both = !hover.problems.is_empty() && !hover.about.is_empty();
        let content = raised(look)
            .id("hover")
            .role(Role::Tooltip)
            .aria_label(SharedString::from(Self::hover_text(hover)))
            .overflow_y_scroll()
            .track_scroll(&hover.scroll)
            .rounded(px(6.))
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_hover(cx.listener(|pane, enters: &bool, _, cx| {
                if let Some(hover) = &mut pane.hover {
                    hover.is_entered = *enters;
                }
                if *enters {
                    pane.pointer.waiting = None;
                } else {
                    pane.leave_soon(cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .children(hover.problems.iter().map(problem))
            .when(has_both, |all| all.child(div().flex_none().h(px(1.)).bg(look.border)))
            .when(!hover.about.is_empty(), |all| all.child(prose::drawn(&hover.about, look)));
        Some(Popup::new(at, child(content, (540., 360.))))
    }
}
