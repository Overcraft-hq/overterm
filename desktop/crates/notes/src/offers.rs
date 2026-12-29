//! The person's vault for ⌘K: its notes by what is typed, and one made by that name where
//! none is called it.

use std::cell::RefCell;
use std::path::PathBuf;

use gpui::{App, Entity, Task};
use jiff::ZonedDateTime;
use overterm_notes::search;

use crate::hub::Notes;
use crate::links::Looking;
use crate::verbs::place_words;

const MOST: usize = 20;

/// What a row of it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offered {
    Open(PathBuf),
    /// In a folder of the vault.
    Make {
        name: String,
        folder: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The same for the same note the next time.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub does: Offered,
}

/// The vault for one list, read from the first letter on until the list has gone.
pub struct Offers {
    notes: Entity<Notes>,
    /// The file in front: a new note may belong beside it.
    front: Option<PathBuf>,
    looking: RefCell<Option<Entity<Looking>>>,
}

impl Notes {
    pub fn offers(notes: &Entity<Self>, front: Option<PathBuf>) -> Offers {
        Offers { notes: notes.clone(), front, looking: RefCell::default() }
    }

    /// Writes an empty note, and says where it is or why it isn't.
    pub fn make(
        notes: &Entity<Self>,
        name: String,
        folder: String,
        cx: &mut App,
    ) -> Task<Result<PathBuf, String>> {
        let book = notes.read(cx).vault();
        let Some((book, vault)) =
            book.and_then(|it| Some((it.clone(), it.read(cx).vault.clone()?)))
        else {
            return Task::ready(Err("The vault is closed.".into()));
        };
        let making = cx.background_executor().spawn(async move {
            let made = vault.make_note(&name, &folder, None, &ZonedDateTime::now());
            made.and_then(|it| vault.place(&it)).map_err(|why| why.to_string())
        });
        cx.spawn(async move |cx| {
            let made = making.await;
            book.update(cx, |it, cx| it.read_again(cx));
            made
        })
    }
}

impl Offers {
    /// What there is for `typed`, and what to wait for where the vault is still being read:
    /// there is more then.
    pub fn of(&self, typed: &str, cx: &mut App) -> (Vec<Row>, Option<Task<()>>) {
        let book = self.notes.read(cx).vault().filter(|_| !typed.trim().is_empty());
        let Some(book) = book else { return Default::default() };
        let looking =
            self.looking.borrow_mut().get_or_insert_with(|| Looking::new(book.clone(), cx)).clone();
        let (is_known, known) = book.update(cx, |it, cx| {
            let is_known = !it.shown.is_empty() && (it.vault.is_some() || it.problem.is_some());
            (is_known, it.is_known(looking.entity_id(), cx))
        });
        let more = (!is_known).then(|| {
            cx.background_executor().spawn(async move {
                let _ = known.await;
            })
        });
        let it = book.read(cx);
        let Some(vault) = &it.vault else { return (Vec::new(), more) };
        let row = |row: search::Row| {
            Some(Row {
                id: format!("note.{}", row.path),
                title: row.title.to_owned(),
                subtitle: row.subtitle.clone(),
                does: Offered::Open(vault.place(row.path).ok()?),
            })
        };
        let mut rows: Vec<_> =
            search::rows(&it.index, typed, MOST).into_iter().filter_map(row).collect();
        if let Some(name) = search::new_name(&it.index, typed) {
            let front = self.front.as_ref().and_then(|front| it.path_of(front));
            let folder = vault.folder_for_new_note(front.as_deref());
            rows.push(Row {
                id: "note.create".into(),
                title: format!("Create Note “{name}”"),
                subtitle: place_words(&folder, &it.title()),
                does: Offered::Make { name: name.to_owned(), folder },
            });
        }
        (rows, more)
    }
}
