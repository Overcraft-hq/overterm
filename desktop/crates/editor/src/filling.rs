//! A long text, given to the view a piece at a time. The view measures every
//! line of what it is given, on the interface's thread: 50 MB in one go would
//! hold the window for more than a second. So it gets as much as fills the
//! window at once, and the rest between keys and frames. The buffer has all
//! of it from the start: what is typed meanwhile, saved, found or undone is
//! the whole text's.

use std::time::Duration;

use gpui::{Context, Task, Window};
use overterm_text::position;

use crate::bridge::{self, Place};
use crate::pane::EditorPane;

/// As much as the view takes in some 8 ms.
pub(crate) const PIECE: usize = 256 << 10;
/// Between two pieces: what else is to be done is done then.
const PAUSE: Duration = Duration::from_millis(1);

/// The view has the beginning of the text; the rest is on its way.
pub(crate) struct Filling {
    _task: Task<()>,
    /// Where to go when that has come.
    going: Option<Going>,
}

pub(crate) struct Going {
    pub places: Vec<Place>,
    /// How far it was scrolled, when it is to stay there.
    pub scrolled: Option<f64>,
    /// What is to be the first line on the screen, when that is known.
    pub top: Option<usize>,
}

impl Going {
    /// To these, wherever they are on the screen then.
    pub fn to(places: Vec<Place>) -> Self {
        Self { places, scrolled: None, top: None }
    }

    /// Whether a view with so much of the text has all of it.
    fn is_there(&self, filled: usize) -> bool {
        let places = self.places.iter().map(|(place, _)| place.end);
        self.scrolled.is_none() && places.chain(self.top).all(|it| it <= filled)
    }
}

impl Filling {
    /// What is to be selected when the view has it.
    pub fn going(&self) -> Option<&[Place]> {
        self.going.as_ref().map(|going| &going.places[..]).filter(|places| !places.is_empty())
    }

    pub fn top(&self) -> Option<usize> {
        self.going.as_ref()?.top
    }
}

impl EditorPane {
    /// The view may have less than the text: the rest follows, and then it
    /// goes where it is to go.
    pub(crate) fn fill(&mut self, going: Going, window: &mut Window, cx: &mut Context<Self>) {
        let filled = self.view.read(cx).text().len();
        if filled == self.text().len() {
            self.filling = None;
            return;
        }
        let is_there = going.is_there(filled);
        let is_cut = going.scrolled.is_some();
        if let Some(filling) = &mut self.filling {
            // It goes on as before.
            filling.going = (!is_there).then_some(going);
            if is_cut {
                self.fill_more(window, cx);
            }
            return;
        }
        let task = cx.spawn_in(window, async move |pane, cx| {
            loop {
                cx.background_executor().timer(PAUSE).await;
                let is_whole =
                    Self::in_window(&pane, cx, |pane, window, cx| pane.fill_more(window, cx));
                if !matches!(is_whole, Ok(false)) {
                    return;
                }
            }
        });
        self.filling = Some(Filling { _task: task, going: Some(going) });
        // Never a frame with nothing where something is.
        self.fill_more(window, cx);
    }

    /// Another piece; whether that was the last.
    pub(crate) fn fill_more(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let view = self.view.read(cx);
        if view.is_composing() {
            // The piece would end it.
            return false;
        }
        let (at, text) = (view.text().len(), self.text().clone());
        // Whole lines, however long: a part of one is measured again with the
        // next.
        let end = position::clamp(&text, (at + self.piece).min(text.len()));
        let end = position::line_start(&text, position::line(&text, end) + 1);
        let (places, aim) = (self.places(cx), self.aim(cx));
        let piece = text.slice(at..end).to_string();
        self.view.update(cx, |view, cx| {
            bridge::put(view, at..at, &piece, window, cx);
            view.set_selections(places, cx);
        });
        if let Some(aim) = aim {
            self.aim_again(aim, cx);
        }
        let is_whole = end == text.len();
        self.arrive(end, is_whole, cx);
        self.seen = self.places(cx);
        if is_whole {
            self.filling = None;
            self.live_reads(cx);
        }
        self.vim_looks(cx);
        cx.notify();
        is_whole
    }

    /// Goes where it was to go, once that is there.
    fn arrive(&mut self, filled: usize, is_whole: bool, cx: &mut Context<Self>) {
        let Some(filling) = &mut self.filling else { return };
        let is_there = |going: &mut Going| is_whole || going.is_there(filled);
        if let Some(Going { places, scrolled, top }) = filling.going.take_if(is_there) {
            self.view.update(cx, |view, cx| {
                view.set_selections(places, cx);
                if let Some(scrolled) = scrolled {
                    view.set_scroll_y_f64(scrolled, cx);
                }
            });
            match (scrolled, top) {
                (Some(_), _) => self.aim_ends(),
                (None, Some(top)) => self.aim_at_top(top, cx),
                (None, None) => self.aim_at_caret(cx),
            }
        }
    }

    /// The person went somewhere else meanwhile.
    pub(crate) fn stay(&mut self) {
        if let Some(filling) = &mut self.filling {
            filling.going = None;
        }
    }

    /// Selects `places`, the first of them the active one, now or when the
    /// view has them.
    pub(crate) fn go(&mut self, places: Vec<Place>, cx: &mut Context<Self>) {
        self.go_with(Going::to(places), cx);
    }

    /// The same, with what is on the screen then.
    pub(crate) fn go_with(&mut self, going: Going, cx: &mut Context<Self>) {
        let filled = self.view.read(cx).text().len();
        match &mut self.filling {
            Some(filling) if !going.is_there(filled) => filling.going = Some(going),
            _ => {
                let Going { places, top, .. } = going;
                self.stay();
                self.reveal(&places, cx);
                self.view.update(cx, |view, cx| view.set_selections(places, cx));
                match top {
                    Some(top) => self.aim_at_top(top, cx),
                    None => self.aim_at_caret(cx),
                }
            }
        }
    }

    /// For what is about the whole text and can't wait: all that is missing,
    /// at once.
    pub(crate) fn fill_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.filling.is_some() {
            self.end_composing(window, cx);
            self.fill_more(window, cx);
        }
    }
}
