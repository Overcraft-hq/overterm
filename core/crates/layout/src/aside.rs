//! The place at the right of the window, for one view at a time: what waits for
//! the person, the changes, a page. Two of them there would leave each too
//! narrow, and the terminal too.

use std::collections::BTreeMap;

const NARROWEST: f32 = 340.0;
const USUAL: f32 = 400.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aside {
    /// What stands there, by its name in the program, over what it took the
    /// place from: that is there again when it goes. Each is in it once.
    pub stands: Vec<String>,
    /// As the person dragged each. [`width`](Self::width) is how wide it is.
    pub wanted: BTreeMap<String, f32>,
}

/// What is in front beside it: a terminal or a page. Neither is ever covered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    /// It has this before the view has more than its least: a terminal's lines
    /// break when they are shorter.
    pub wants: f32,
    /// It gets as narrow as this, as long as there is room for both.
    pub least: f32,
}

impl Front {
    /// Whether it and a view both have what they need in `room`.
    pub fn has_room(self, room: f32) -> bool {
        room - self.least >= NARROWEST
    }
}

impl Aside {
    /// The one on screen, out of those there are.
    pub fn shown<'a>(&self, views: &[&'a str]) -> Option<&'a str> {
        self.stands.iter().rev().find_map(|it| views.iter().find(|view| it == *view)).copied()
    }

    pub fn show(&mut self, view: &str) {
        self.close(view);
        self.stands.push(view.to_owned());
    }

    /// The place is again whose it was before, where it was on screen.
    pub fn close(&mut self, view: &str) {
        self.stands.retain(|it| it != view);
    }

    /// Its button was pressed: that of the one on screen closes it.
    pub fn press(&mut self, view: &str, views: &[&str]) {
        match self.shown(views) == Some(view) {
            true => self.close(view),
            false => self.show(view),
        }
    }

    /// Its key was: it closes what has the keyboard, else it shows.
    pub fn key(&mut self, view: &str, has_keyboard: bool, views: &[&str]) {
        if has_keyboard {
            self.press(view, views);
        } else {
            self.show(view);
        }
    }

    /// How wide it is. `room` is what it shares with what is in front, less what is
    /// between the two. Where they haven't room for both, neither goes: they share it.
    pub fn width(&self, view: &str, room: f32, front: Front) -> f32 {
        let most = match front.has_room(room) {
            true => (room - front.wants).max(NARROWEST),
            false => (room / 2.0).clamp(0.0, NARROWEST),
        };
        let wanted = self.wanted.get(view).copied().filter(|it| it.is_finite()).unwrap_or(USUAL);
        wanted.max(NARROWEST).min(most)
    }

    pub fn drag(&mut self, view: &str, to: f32, room: f32, front: Front) {
        self.wanted.insert(view.to_owned(), to);
        // Where there is no room for both, what is drawn isn't what the person wants.
        let width = self.width(view, room, front).max(NARROWEST);
        self.wanted.insert(view.to_owned(), width);
    }

    pub fn reset_width(&mut self, view: &str) {
        self.wanted.remove(view);
    }
}
