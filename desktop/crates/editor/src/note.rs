//! What writing in a vault's note has over writing in any text, as Obsidian
//! has it: Return goes on with a list, `[[`, `#`, a property and `/` offer
//! what the vault has, and an address pasted over words makes them a link. What a
//! vault has is its owner's to say ([`NoteHelp`]); what is made of it is the
//! core's (`overterm_notes`).

use std::ops::Range;
use std::rc::Rc;

use gpui::{App, ClipboardItem, Context, Task, Window};
use overterm_lsp::Completion as Offered;
use overterm_notes::completion::{Candidate, Completion, Wanted};
use overterm_notes::live::{self, To};
use overterm_notes::writing;
use overterm_text::{Change, Edit, Kind, Line, Rope, Selection};

use crate::bridge::sorted;
use crate::keys;
use crate::pane::EditorPane;

/// What a vault offers for what is typed.
pub enum Offer {
    Known(Vec<Candidate>),
    /// It is read first, and asked again then.
    Reading(Task<()>),
}

/// What the vault of a note has for its text.
pub trait NoteHelp {
    fn offer(&self, wanted: &Completion, cx: &mut App) -> Offer;

    /// What there is where a link of the note's `text` goes, in short and in Markdown.
    /// None when there is nothing to say.
    fn glance(&self, _to: &To, _text: &Rope, _cx: &mut App) -> Option<Task<Option<String>>> {
        None
    }

    /// Keeps the picture or the files that were pasted, and gives what shows them in the
    /// note, or why it couldn't. None when they are to be pasted as text.
    fn keep(&self, _pasted: &ClipboardItem, _cx: &mut App) -> Option<Task<Result<String, String>>> {
        None
    }
}

/// What a list of the vault's is of.
pub(crate) struct Listed {
    pub badge: &'static str,
    /// What the chosen one is put in place of.
    range: Range<usize>,
    /// Where the caret goes in each one's text.
    carets: Vec<usize>,
    _reading: Option<Task<()>>,
}

impl Listed {
    /// In place of what was typed, and the caret where it says.
    pub fn edit(&self, pane: &EditorPane, chosen: usize, text: &str) -> Option<Edit> {
        let caret = self.range.start + pane.fitting(&text[..*self.carets.get(chosen)?]).len();
        let change = Change::new(self.range.clone(), pane.fitting(text).into_owned());
        Some(Edit { changes: vec![change], selections: std::iter::once(caret..caret).collect() })
    }
}

fn badge(wanted: &Wanted) -> &'static str {
    match wanted {
        Wanted::Link => "[[",
        Wanted::Heading { .. } => "#",
        Wanted::Tag => "tag",
        Wanted::Property => "key",
        Wanted::Command => "/",
    }
}

impl EditorPane {
    /// It is a note of a vault, or it isn't.
    pub fn set_note(&mut self, help: Option<Rc<dyn NoteHelp>>, cx: &mut Context<Self>) {
        if self.note.is_some() != help.is_some() {
            self.dismiss_completion(cx);
        }
        self.note = help;
    }

    /// Whether the app has notes, for a file of code to be named in.
    pub fn set_has_notes(&mut self, has_notes: bool) {
        self.has_notes = has_notes;
    }

    /// The file can be named in a note, and isn't one.
    pub(crate) fn is_named_in_notes(&self) -> bool {
        self.has_notes && !self.is_note() && self.is_of_a_file()
    }

    pub fn is_note(&self) -> bool {
        self.note.is_some()
    }

    /// What the vault has for what is typed at the caret, and where that begins.
    /// None where nothing is asked for.
    pub(crate) fn note_offers(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(usize, Vec<Offered>, Listed)> {
        let (help, caret) = (self.note.clone()?, self.typed_at(cx)?);
        let wanted = Completion::at(self.text(), caret)?;
        let (all, reading) = match help.offer(&wanted, cx) {
            Offer::Known(all) => (all, None),
            Offer::Reading(read) => {
                let asks = cx.spawn(async move |pane, cx| {
                    read.await;
                    let _ = pane.update(cx, |pane, cx| pane.completion_looks(cx));
                });
                (Vec::new(), Some(asks))
            }
        };
        let carets = all.iter().map(|it| it.caret).collect();
        let offered = |it: Candidate| Offered {
            label: it.label,
            detail: Some(it.detail).filter(|it| !it.is_empty()),
            text: it.text,
            ..Offered::default()
        };
        let Completion { wanted, range, .. } = wanted;
        let listed = Listed { badge: badge(&wanted), range, carets, _reading: reading };
        Some((listed.range.start, all.into_iter().map(offered).collect(), listed))
    }

    /// Return in a list, a task or a quote of a note.
    pub(crate) fn note_newline(&self, text: &Rope, at: &[Range<usize>]) -> Option<Edit> {
        self.note.as_ref()?;
        writing::newline(text, at).filter(|_| at.len() == 1)
    }

    /// An address pasted over words.
    pub(crate) fn note_link(&self, pasted: &str, cx: &App) -> Option<Edit> {
        self.note.as_ref()?;
        match &sorted(&self.standing(cx))[..] {
            [one] => writing::paste_link(self.text(), one, pasted),
            _ => None,
        }
    }

    /// What the note names at a letter: another note, an address, a place in the code.
    pub(crate) fn named_in_note(&self, letter: usize) -> Option<(Selection, To)> {
        self.note.as_ref()?;
        let line = Line::at(self.text(), letter);
        let said = self.text().slice(line.start..line.text_end).to_string();
        let (range, to) = live::at(&said, letter.checked_sub(line.start)?)?;
        Some((line.start + range.start..line.start + range.end, to))
    }

    /// A picture or a file pasted into a note is kept in its vault; anything else is text.
    pub(crate) fn paste_item(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let help = self.note.clone().filter(|_| self.can_edit() && self.types());
        if let Some(kept) = help.and_then(|help| help.keep(item, cx)) {
            cx.spawn_in(window, async move |pane, cx| {
                let kept = kept.await;
                let _ = pane.update_in(cx, |pane, window, cx| match kept {
                    Ok(shown) => pane.put(&shown, window, cx),
                    Err(why) => pane.say(why, cx),
                });
            })
            .detach();
        } else if let Some(text) = item.text() {
            self.put(&text, window, cx);
        }
    }

    /// Puts a text in at the carets, as one step to undo.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_edit() {
            self.put(text, window, cx);
        }
    }

    // Markdown's keys, in any file that is some

    fn emphasize(&mut self, mark: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.language_id() != Some("markdown") {
            return cx.propagate();
        }
        let edit = writing::emphasize(self.text(), &sorted(&self.standing(cx)), mark);
        self.edit(edit, Kind::Command, window, cx);
    }

    pub(crate) fn bold(&mut self, _: &keys::Bold, window: &mut Window, cx: &mut Context<Self>) {
        self.emphasize("**", window, cx);
    }

    pub(crate) fn italic(&mut self, _: &keys::Italic, window: &mut Window, cx: &mut Context<Self>) {
        self.emphasize("_", window, cx);
    }

    pub(crate) fn toggle_task(
        &mut self,
        _: &keys::ToggleTask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_id() != Some("markdown") {
            return cx.propagate();
        }
        if let Some(edit) = writing::toggle_tasks(self.text(), &sorted(&self.standing(cx))) {
            self.edit(edit, Kind::Command, window, cx);
        }
    }
}
