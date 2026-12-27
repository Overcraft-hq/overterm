//! Where one is in a file, to be there again when it is opened another time: by lines
//! and characters, as the text may be another by then.

use gpui::{App, Context};
use overterm_text::{Rope, position};

use crate::filling::{Filling, Going};
use crate::pane::EditorPane;
use crate::places::of_line;

/// Lines and characters from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Whereabouts {
    /// The end of the selection that stays, and the caret.
    pub from: [usize; 2],
    pub to: [usize; 2],
    /// The first line on the screen.
    pub top: usize,
}

fn said(text: &Rope, at: usize) -> [usize; 2] {
    let line = position::line(text, at);
    let before = position::chars(text, position::line_start(text, line));
    [line + 1, position::chars(text, at) - before + 1]
}

impl Whereabouts {
    /// In this text: where a line is gone, the last there is.
    pub(crate) fn going(&self, text: &Rope) -> Going {
        let at = |[line, column]: [usize; 2]| of_line(text, line, Some(column)).start;
        let (from, to) = (at(self.from), at(self.to));
        let top = position::line_start(text, self.top.clamp(1, position::lines(text)) - 1);
        let places = vec![(from.min(to)..from.max(to), to < from)];
        Going { top: Some(top), ..Going::to(places) }
    }
}

impl EditorPane {
    /// Where one is. None for what isn't a file's text; of one that isn't read yet,
    /// where one is to be.
    pub fn place(&self, cx: &App) -> Option<Whereabouts> {
        if !self.is_here() {
            return self.was;
        }
        let text = self.text();
        let (place, reversed) = self.standing(cx).swap_remove(0);
        let (from, to) = if reversed { (place.end, place.start) } else { (place.start, place.end) };
        // Not drawn yet, it is at the beginning or where it is to go.
        let top = self.filling.as_ref().and_then(Filling::top);
        let top = top.or_else(|| self.first_on_screen(cx)).unwrap_or(0);
        Some(Whereabouts { from: said(text, from), to: said(text, to), top: said(text, top)[0] })
    }

    /// There again, now or once it is read. The keyboard stays where it is.
    pub fn go_back_to(&mut self, was: Whereabouts, cx: &mut Context<Self>) {
        if !self.is_here() {
            self.was = Some(was);
            return;
        }
        self.go_with(was.going(self.text()), cx);
    }
}
