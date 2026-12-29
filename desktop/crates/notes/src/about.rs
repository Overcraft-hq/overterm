//! What is asked about the note in front: an agent, by the window's own way to ask.

use gpui::{Context, Window};
use overterm_agents::brief::Brief;
use overterm_notes::vault::title;

use crate::panel::{Shown, Written};

const NO_NOTE: &str = "Open a note first: it is about the one in front.";

impl Shown {
    /// The note in front, by its vault's path: of the person's vault, or of a checkout's
    /// docs that are open as one. A file outside them isn't a note.
    fn front_note(&self, cx: &Context<Self>) -> Option<String> {
        let file = self.front.file.as_ref()?;
        self.hub.read(cx).book_of(file, cx)?.read(cx).path_of(file)
    }

    /// Hands the note in front to an agent, as it is on screen: what is selected of it, else
    /// all. Which agent and with what question is asked by the window, and shown before
    /// anything goes. The folders that agents may read themselves don't matter here: it is
    /// the person who presses, for this note alone.
    pub fn ask_about_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.front_note(cx) else {
            return self.tell(NO_NOTE.to_owned(), window, cx);
        };
        let workspace = self.window.upgrade();
        let written = workspace.and_then(|it| (self.files.reads)(it.read(cx), cx));
        let Some(written) = written else {
            return self.tell(format!("“{}” is still being read.", title(&path)), window, cx);
        };
        let Some(brief) = brief(&path, &written) else {
            return self.tell(format!("“{}” is empty.", title(&path)), window, cx);
        };
        self.ask(window, cx, move |it, window, cx| it.ask_agent(brief, window, cx));
    }
}

/// None of a note that says nothing.
fn brief(path: &str, written: &Written) -> Option<Brief> {
    let is_all = written.selected.trim().is_empty();
    let text = if is_all { &written.text } else { &written.selected };
    let text = text.trim_matches('\n').trim_end();
    if text.trim().is_empty() {
        return None;
    }
    let name = title(path);
    let lines = text.lines().count();
    let subject = match (is_all, lines) {
        (true, _) => format!("the note “{name}”"),
        (false, 1) => format!("1 selected line of “{name}”"),
        (false, _) => format!("{lines} selected lines of “{name}”"),
    };
    // Of a note longer than what is sent at once the start goes, with whose it is: a page's
    // brief is cut so, one of selected words from the other end.
    let text = format!("From my note “{path}”:\n\n{text}");
    Some(Brief { subject, text, is_made: true, ..Brief::default() })
}
