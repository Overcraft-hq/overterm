//! A pane from one window to another. The text, its past, where one is in it,
//! what is folded, Vim's mode and what the language server knows are the pane's
//! and go along. The view under it is made for one window and stays there: it
//! gets another, which is told all of it again. What is open over the text (a
//! menu, a list, the find bar) closes; the find bar comes back with what was
//! looked for.
//!
//! Whoever has the view mark or draw something, or a task of the pane's keep a
//! window, adds it to one of the two here.

use gpui::{Context, Window};

use crate::filling::{Going, PIECE};
use crate::pane::EditorPane;

/// Given to the view with the frame it is first seen in, some tenth of a
/// second's worth; the rest of a longer one comes after that.
const AT_ONCE: usize = 16 * PIECE;

impl EditorPane {
    /// Why it can't go to another window now. What it is in the middle of is
    /// over in a moment.
    pub fn stays(&self) -> Option<&'static str> {
        if self.is_reading() {
            Some("is still being read")
        } else if self.disk.is_saving() {
            Some("is being saved")
        } else if self.is_replacing() || self.is_beside() {
            Some("is still being changed")
        } else {
            None
        }
    }

    /// It is about to be another window's.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composing(window, cx);
        self.close_menu(window, cx);
        self.close_picker(window, cx);
        self.close_find(window, cx);
        self.leave_renaming(window, cx);
        self.dismiss_completion(cx);
        self.dismiss_signature(cx);
        self.leave_hover(cx);
        self.close_change(cx);
        self.close_card(window, cx);
        // Asked again when somebody wants to know.
        (self.asking, self.formatting, self.marks.reverting) = (None, None, None);
        self.disk.stop();
    }

    /// It is this window's from now on.
    pub fn enter_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Still the old one's.
        self.aim_ends();
        let (places, aim) = (self.places(cx), self.aim(cx));
        let scrolled = self.view.read(cx).scroll_y_f64();
        self.see_in(window, cx);
        self.filling = None;
        self.fill(Going { scrolled: Some(scrolled), ..Going::to(places) }, window, cx);
        if !self.folds.is_empty() || self.text().len() <= AT_ONCE {
            // What is folded is lines that the view has.
            self.fill_whole(window, cx);
        }
        if self.filling.is_none() {
            // As far as that is right: the window may be narrower, and its
            // lines more.
            self.aim.set(aim);
        }
        self.seen = self.places(cx);
        self.dress(cx);
        self.room = crate::room::Room::default();
        self.set_spacers(cx);
        self.folds_enter(cx);
        self.marks_enter(cx);
        self.live_enters(window, cx);
        self.merging_enters(cx);
        self.vim_enters(window, cx);
        self.colors.repaint();
        self.follow_file(window, cx);
        cx.notify();
    }
}
