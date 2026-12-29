//! What a vault has for the text of one of its notes while that is written: what
//! `[[`, `#`, a property and `/` may become.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Entity, WeakEntity};
use jiff::ZonedDateTime;
use overterm_editor::{NoteHelp, Offer};
use overterm_notes::completion::{Completion, Wanted};
use overterm_notes::index::Index;
use overterm_notes::obsidian::Settings;

use crate::hub::Notes;
use crate::links::{Looking, known};

struct Helping {
    notes: WeakEntity<Notes>,
    file: PathBuf,
    /// Its vault, read from the first time something of it is wanted until the
    /// text is closed.
    looking: RefCell<Option<Entity<Looking>>>,
}

impl Notes {
    /// For the text of the note at `file`, as long as that is open.
    pub fn help(notes: &Entity<Self>, file: &Path) -> Rc<dyn NoteHelp> {
        let (notes, file) = (notes.downgrade(), file.to_owned());
        Rc::new(Helping { notes, file, looking: RefCell::default() })
    }
}

impl Helping {
    fn looking(&self, cx: &mut App) -> Option<Entity<Looking>> {
        let book = self.notes.upgrade()?.read(cx).book_of(&self.file, cx)?;
        let mut looking = self.looking.borrow_mut();
        // Another vault may have been chosen.
        if looking.as_ref().is_none_or(|it| it.read(cx).0 != book) {
            *looking = Some(Looking::new(book, cx));
        }
        looking.clone()
    }
}

impl NoteHelp for Helping {
    fn offer(&self, wanted: &Completion, cx: &mut App) -> Offer {
        let now = ZonedDateTime::now();
        if wanted.wanted == Wanted::Command {
            let (index, settings) = (Index::default(), Settings::default());
            return Offer::Known(wanted.candidates(&index, "", &settings, &now));
        }
        let Some(looking) = self.looking(cx) else { return Offer::Known(Vec::new()) };
        let book = looking.read(cx).0.clone();
        let id = looking.entity_id();
        let is_followed = book.read(cx).shown.contains(&id);
        if let Some((vault, index, path)) = known(&book, &self.file, cx) {
            if !is_followed {
                // Known from before: what changed since comes with the next letter.
                book.update(cx, |it, cx| it.show(id, true, cx));
            }
            return Offer::Known(wanted.candidates(&index, &path, vault.settings(), &now));
        }
        if is_followed && book.read(cx).problem.is_some() {
            return Offer::Known(Vec::new());
        }
        let read = book.update(cx, |it, cx| it.is_known(id, cx));
        Offer::Reading(cx.spawn(async move |_| {
            let _ = read.await;
        }))
    }
}
