//! Choosing letters with the pointer, word by word and line by line too, and
//! copying them: across pages, and of pages that nobody has read yet.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels as Px, Point, Window};

use super::view::PagesView;
use super::words::{Letter, Words};

/// So often it goes on while the pointer is held beside the view.
const ON: Duration = Duration::from_millis(30);

/// What the main button chooses.
#[derive(Clone)]
pub(super) enum Held {
    Letters,
    /// Whole words or lines, from this one on.
    Parts(usize, Range<usize>, bool),
}

/// From one letter to another, page after page as they are read.
pub(super) struct Copying {
    pub(super) from: Letter,
    pub(super) to: Letter,
    pub(super) page: usize,
    pub(super) text: String,
}

impl PagesView {
    pub(super) fn chosen_on(&self, page: usize) -> Option<Range<usize>> {
        let (from, to) = self.chosen.map(|(one, other)| (one.min(other), one.max(other)))?;
        let first = if page == from.page { from.at } else { 0 };
        let last = if page == to.page { to.at } else { usize::MAX };
        ((from.page..=to.page).contains(&page) && first < last).then_some(first..last)
    }

    /// If they are all on one page that is here.
    pub(super) fn chosen_words(&mut self) -> Option<String> {
        let (from, to) = self.chosen?;
        let range = self.chosen_on(from.page).filter(|_| from.page == to.page)?;
        Some(self.library.get(from.page)?.part(&range).to_owned())
    }

    pub(super) fn is_chosen(&self) -> bool {
        self.chosen.is_some_and(|(one, other)| one != other)
    }

    pub(super) fn copy(&mut self, cx: &mut Context<Self>) {
        let Some((one, other)) = self.chosen.filter(|(one, other)| one != other) else { return };
        let (from, to) = (one.min(other), one.max(other));
        self.said = None;
        self.copying = Some(Copying { from, to, page: from.page, text: String::new() });
        self.advance(cx);
        cx.notify();
    }

    // For the pictures of whole panes, which Windows' tests don't have.
    #[cfg(all(test, unix))]
    pub(crate) fn choose_nothing(&mut self) {
        self.chosen = None;
    }

    pub(crate) fn choose_all(&mut self, cx: &mut Context<Self>) {
        let last = Letter { page: self.pages.len().saturating_sub(1), at: usize::MAX };
        self.chosen = Some((Letter { page: 0, at: 0 }, last));
        cx.notify();
    }

    /// The page under the pointer, its words if they are here, and the point of
    /// it.
    pub(super) fn under(&mut self, at: Point<Px>) -> (usize, Option<Arc<Words>>, [f32; 2]) {
        let (place, bounds) = &*self.place.0.borrow();
        let at = at - bounds.origin;
        let spot = place.spot([at.x.into(), at.y.into()]);
        (spot.page, self.library.get(spot.page), [spot.x as f32, spot.y as f32])
    }

    pub(super) fn press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        (self.menu, self.said) = (None, None);
        let (page, words, at) = self.under(event.position);
        self.pointer = event.position;
        if event.button != MouseButton::Left {
            self.menu = Some(event.position);
            // Nothing is chosen: the word it is pressed on.
            if let Some(words) = words.filter(|words| words.is_at(at) && self.chosen.is_none()) {
                self.choose(page, words.word(at));
            }
            return cx.notify();
        }
        let words = words.unwrap_or_default();
        let letter = Letter { page, at: words.near(at) };
        let is_line = event.click_count > 2;
        if event.click_count > 1 {
            let part = if is_line { words.line(letter.at) } else { words.word(at) };
            self.choose(page, part.clone());
            self.held = Some(Held::Parts(page, part, is_line));
        } else if let (true, Some((from, _))) = (event.modifiers.shift, self.chosen) {
            self.chosen = Some((from, letter));
            self.held = Some(Held::Letters);
        } else {
            self.chosen = Some((letter, letter));
            self.held = Some(Held::Letters);
        }
        cx.notify();
    }

    pub(super) fn choose(&mut self, page: usize, letters: Range<usize>) {
        let one = |at| Letter { page, at };
        self.chosen = Some((one(letters.start), one(letters.end)));
    }

    pub(super) fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.pointer = event.position;
        if self.held.is_none() {
            return self.hover(event, cx);
        }
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go where nobody told us.
            return self.release(cx);
        }
        self.extend(cx);
        if self.beyond() != 0.0 && self.going.is_none() {
            self.going = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(ON).await;
                    let goes = view.update(cx, |view, cx| {
                        let by = view.beyond();
                        if by == 0.0 {
                            view.going = None;
                            return false;
                        }
                        view.change(|place| place.move_by(0.0, by), cx);
                        view.extend(cx);
                        true
                    });
                    if !goes.unwrap_or(false) {
                        return;
                    }
                }
            }));
        }
    }

    /// How far to go on: the further the pointer is above or below the view,
    /// the faster.
    pub(super) fn beyond(&self) -> f64 {
        let bounds = self.place.0.borrow().1;
        let above = f64::from(self.pointer.y - bounds.top()).min(0.0);
        let below = f64::from(self.pointer.y - bounds.bottom()).max(0.0);
        (above + below).clamp(-80.0, 80.0)
    }

    pub(super) fn extend(&mut self, cx: &mut Context<Self>) {
        let (page, words, at) = self.under(self.pointer);
        let words = words.unwrap_or_default();
        let letter = Letter { page, at: words.near(at) };
        match (&self.held, &mut self.chosen) {
            (Some(Held::Letters), Some((_, to))) => *to = letter,
            (Some(Held::Parts(first, part, is_line)), chosen) => {
                let own = if *is_line { words.line(letter.at) } else { words.word(at) };
                let one = |at| Letter { page: *first, at };
                let is_before = letter < one(part.start);
                *chosen = Some(match is_before {
                    true => (one(part.end), Letter { page, at: own.start }),
                    false => (one(part.start), Letter { page, at: own.end }.max(one(part.end))),
                });
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        (self.held, self.going) = (None, None);
        // A press that chose nothing chose to have nothing chosen.
        self.chosen = self.chosen.filter(|(from, to)| from != to);
        cx.notify();
    }

    pub(super) fn hover(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let bounds = self.place.0.borrow().1;
        let is_over = bounds.contains(&event.position) && {
            let (_, words, at) = self.under(event.position);
            words.is_some_and(|words| words.is_at(at))
        };
        if is_over != self.is_over_words {
            self.is_over_words = is_over;
            cx.notify();
        }
    }
}
