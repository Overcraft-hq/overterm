//! The pane's keys, and the sheet `?` shows: the list's own, then what the lines picked
//! take. The sheet is the one every page's `?` draws (`overterm_resource_list::Sheet`).

use gpui::{Context, IntoElement};
use overterm_resource_list::Sheet;

use crate::pane::ChangesPane;

const LIST: &str = "Keys in the list";
const LINES: &str = "Lines";

pub const KEYS: [(&str, &str); 6] = [
    ("j", "Next file"),
    ("k", "Previous file"),
    ("↩", "Open or fold the file’s diff; Space too"),
    ("s", "Stage the file, or unstage it when all of it is staged"),
    ("Esc", "Let go of the picked lines; with none, close the changes"),
    ("?", "These keys"),
];

/// Copy is the system's key.
pub const COPY: &str = if cfg!(target_os = "macos") { "⌘C" } else { "Ctrl+C" };

const NOTE: &str = "A press on a changed line’s numbers picks it, ⇧-press a range in the same \
                    hunk: the hunk’s buttons then act on those lines alone.";

impl ChangesPane {
    /// `?`: the sheet, or away again.
    pub fn toggle_keys(&mut self, cx: &mut Context<Self>) {
        self.shows_keys = !self.shows_keys;
        cx.notify();
    }

    /// Every key, over the pane until one is pressed.
    pub(crate) fn sheet(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pane = cx.entity().downgrade();
        let lines = vec![(COPY, "Copy the picked lines")];
        let sheet = Sheet {
            title: "Keys in the changes",
            keys: vec![(LIST, KEYS.to_vec()), (LINES, lines)],
            words: Vec::new(),
            note: NOTE,
        };
        sheet.draw(&self.theme, move |window, cx| {
            let _ = pane.update(cx, |it, cx| {
                it.shows_keys = false;
                window.focus(&it.focus, cx);
                cx.notify();
            });
        })
    }
}
