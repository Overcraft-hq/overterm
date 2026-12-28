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
    /// As the person dragged each. [`lies`](Self::lies) is how wide it is.
    pub wanted: BTreeMap<String, f32>,
}

/// What is in front beside it, and how wide that has to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front {
    /// A terminal: narrower than this its lines break, so the view lies over it.
    Keeps(f32),
    /// A page: it gets as narrow as it must, so that nothing of it is covered.
    Narrows(f32),
}

impl Front {
    /// Whether it and a view both have what they need in `room`.
    pub fn has_room(self, room: f32) -> bool {
        let (Self::Keeps(least) | Self::Narrows(least)) = self;
        room - least >= NARROWEST
    }
}

/// How it lies in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lies {
    pub width: f32,
    /// Over what the tab shows: beside it there is no room for both.
    pub is_over: bool,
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

    /// `room` is what it shares with what is in front, less what is between the two.
    /// Where a terminal has no room beside it, it lies over that, which keeps its size.
    pub fn lies(&self, view: &str, room: f32, front: Front) -> Lies {
        let (is_over, most) = match front {
            Front::Keeps(_) if !front.has_room(room) => (true, room),
            Front::Keeps(least) => (false, room - least),
            Front::Narrows(least) => (false, (room - least).max(NARROWEST).min(room)),
        };
        let wanted = self.wanted.get(view).copied().filter(|it| it.is_finite()).unwrap_or(USUAL);
        // A window may be narrower than all of it.
        Lies { width: wanted.max(NARROWEST).min(most.max(0.0)), is_over }
    }

    pub fn drag(&mut self, view: &str, to: f32, room: f32, front: Front) {
        self.wanted.insert(view.to_owned(), to);
        let width = self.lies(view, room, front).width;
        self.wanted.insert(view.to_owned(), width);
    }

    pub fn reset_width(&mut self, view: &str) {
        self.wanted.remove(view);
    }
}
