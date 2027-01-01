//! The review's keys, and the sheet `?` shows (Swift's `ReviewKey`): the page's own, then
//! what the lines picked take. The sheet is the one every page's `?` draws
//! (`overterm_resource_list::Sheet`).

use gpui::{Context, IntoElement};
use overterm_resource_list::Sheet;

use crate::page::ReviewPage;

const LIST: &str = "Keys in the list";
const LINES: &str = "Lines";

/// The page's own keys, as Swift's `ReviewKey` lists them.
pub const KEYS: [(&str, &str); 7] = [
    ("j", "Next file"),
    ("k", "Previous file"),
    ("n", "Next change in the file"),
    ("p", "Previous change in the file"),
    ("v", "Mark the file as viewed, or not"),
    ("/", "Filter the files — words of the path, is:unviewed"),
    ("?", "These keys"),
];

/// Copy is the system's key.
pub const COPY: &str = if cfg!(target_os = "macos") { "⌘C" } else { "Ctrl+C" };

const WORDS: [(&str, &str); 2] =
    [("is:viewed", "the files marked viewed"), ("is:unviewed", "those not marked yet")];

const NOTE: &str = "A word alone is looked for in the paths. A press on a line’s number picks \
                    it, ⇧-press a range: a note or a comment is then written for those lines.";

impl ReviewPage {
    /// `?`: the sheet, or away again.
    pub fn toggle_keys(&mut self, cx: &mut Context<Self>) {
        self.shows_keys = !self.shows_keys;
        cx.notify();
    }

    /// Every key, over the page until one is pressed.
    pub(crate) fn sheet(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let page = cx.entity().downgrade();
        let lines = vec![(COPY, "Copy the picked lines"), ("Esc", "Let go of the picked lines")];
        let sheet = Sheet {
            title: "Keys in the review",
            keys: vec![(LIST, KEYS.to_vec()), (LINES, lines)],
            words: WORDS.iter().map(|(it, says)| ((*it).to_owned(), (*says).to_owned())).collect(),
            note: NOTE,
        };
        sheet.draw(&self.theme, move |window, cx| {
            let _ = page.update(cx, |it, cx| {
                it.shows_keys = false;
                window.focus(&it.focus, cx);
                cx.notify();
            });
        })
    }
}
