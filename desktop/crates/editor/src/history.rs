//! Where the person was before they went elsewhere, in this file and in
//! others: Go Back and Go Forward.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Window};
use overterm_text::Splice;

use crate::bridge::moved;
use crate::keys;
use crate::pane::{EditorEvent, EditorPane};
use crate::places::Target;

/// So many are kept.
const MOST: usize = 100;

/// The places the panes that share it went away from. What has panes that a
/// person takes for one, a window's tabs say, gives them all the same.
#[derive(Clone, Debug, Default)]
pub struct History(Rc<RefCell<Trail>>);

/// The newest of each is the last.
#[derive(Debug, Default)]
struct Trail {
    back: Vec<Entry>,
    forward: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    file: PathBuf,
    /// In bytes, of the text as it is now while its file is open.
    place: usize,
}

impl History {
    /// They leave `here`.
    fn leave(&self, here: Entry) {
        let mut trail = self.0.borrow_mut();
        if trail.back.last() != Some(&here) {
            trail.back.push(here);
        }
        if trail.back.len() > MOST {
            trail.back.remove(0);
        }
        trail.forward.clear();
    }

    /// The last place that isn't `here`, which is then the next one the other
    /// way.
    fn go(&self, is_back: bool, here: Option<Entry>) -> Option<Entry> {
        let mut trail = self.0.borrow_mut();
        let Trail { back, forward } = &mut *trail;
        let (from, to) = if is_back { (back, forward) } else { (forward, back) };
        while let Some(entry) = from.pop() {
            if Some(&entry) != here.as_ref() {
                to.extend(here);
                return Some(entry);
            }
        }
        None
    }

    /// `file` was edited, here or in another pane.
    fn follow(&self, file: &Path, splices: &[Splice]) {
        let mut trail = self.0.borrow_mut();
        let Trail { back, forward } = &mut *trail;
        for entry in back.iter_mut().chain(forward).filter(|entry| entry.file == file) {
            entry.place = moved(splices, entry.place, false);
        }
    }
}

impl EditorPane {
    fn here(&self, cx: &App) -> Option<Entry> {
        let file = self.file().filter(|_| !self.is_reading())?.to_owned();
        Some(Entry { file, place: self.standing(cx)[0].0.start })
    }

    /// The person is about to go elsewhere: Go Back comes here again. The pane
    /// does it for all that is its own; its owner, before it shows another
    /// file in its place.
    pub fn leave_place(&self, cx: &App) {
        if let Some(here) = self.here(cx) {
            self.options.history.leave(here);
        }
    }

    pub(crate) fn history_follows(&self, splices: &[Splice]) {
        if let Some(file) = self.document.file() {
            self.options.history.follow(file.path(), splices);
        }
    }

    pub(crate) fn go_back(&mut self, _: &keys::GoBack, _: &mut Window, cx: &mut Context<Self>) {
        self.go_through(true, cx);
    }

    pub(crate) fn go_forward(
        &mut self,
        _: &keys::GoForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_through(false, cx);
    }

    pub(crate) fn go_through(&mut self, is_back: bool, cx: &mut Context<Self>) {
        let Some(Entry { file, place }) = self.options.history.go(is_back, self.here(cx)) else {
            let words = if is_back { "Nowhere to go back to" } else { "Nowhere to go forward to" };
            return self.say(words, cx);
        };
        let is_here = self.file() == Some(&file);
        let target = Target::Place { file, place: place..place };
        if is_here {
            self.go_to(&target, cx);
        } else {
            cx.emit(EditorEvent::GoTo(target));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_text::{Buffer, Change, Edit, Kind, Rope};

    fn entry(file: &str, place: usize) -> Entry {
        Entry { file: file.into(), place }
    }

    #[test]
    fn back_and_forward_again() {
        let history = History::default();
        assert_eq!(history.go(true, Some(entry("a", 1))), None);
        history.leave(entry("a", 1));
        history.leave(entry("a", 1));
        history.leave(entry("b", 2));
        assert_eq!(history.go(true, Some(entry("c", 3))), Some(entry("b", 2)));
        assert_eq!(history.go(true, Some(entry("b", 9))), Some(entry("a", 1)));
        assert_eq!(history.go(true, Some(entry("a", 1))), None);
        assert_eq!(history.go(false, Some(entry("a", 1))), Some(entry("b", 9)));
        assert_eq!(history.go(false, Some(entry("b", 9))), Some(entry("c", 3)));
        assert_eq!(history.go(false, Some(entry("c", 3))), None);
        // Where one is already isn't gone to; and a new way ends the old one.
        history.leave(entry("c", 3));
        assert_eq!(history.go(true, Some(entry("c", 3))), Some(entry("b", 9)));
        history.leave(entry("d", 4));
        assert_eq!(history.go(false, Some(entry("e", 5))), None);
    }

    #[test]
    fn places_go_with_their_text_and_are_not_kept_for_ever() {
        let history = History::default();
        for place in 0..150 {
            history.leave(entry(if place % 2 == 0 { "a" } else { "b" }, place));
        }
        assert_eq!(history.0.borrow().back.len(), MOST);
        let mut buffer = Buffer::new(Rope::from_str(&"x".repeat(200)));
        let edit = Edit { changes: vec![Change::new(100..100, "more")], selections: vec![] };
        let splices = buffer.edit(edit, Kind::Command, &[]).unwrap().splices;
        history.follow(Path::new("a"), &splices);
        assert_eq!(history.go(true, None), Some(entry("b", 149)));
        assert_eq!(history.go(true, None), Some(entry("a", 152)));
    }
}
