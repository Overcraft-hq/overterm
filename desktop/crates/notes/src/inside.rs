//! What a vault's notes say, for the window's search: their names at once, their lines
//! after. The vault is read for it from the first question on, until who asks has gone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, Entity, Task};
pub use overterm_notes::search::Line;
use overterm_notes::search::Search;
use overterm_text::Cancel;

use crate::book::Book;
use crate::hub::Notes;
use crate::links::Looking;

/// A vault to look in.
#[derive(Clone)]
pub struct Inside {
    book: Entity<Book>,
    looking: Rc<RefCell<Option<Entity<Looking>>>>,
}

/// What was found of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed<T> {
    pub items: Vec<T>,
    /// There is more than was asked for.
    pub is_cut: bool,
    /// Notes that only the cloud has: they weren't read.
    pub away: usize,
}

impl<T> Listed<T> {
    /// Of one more than is wanted: that there is one says that there is more.
    fn of(mut items: Vec<T>, most: usize, away: usize) -> Self {
        let is_cut = items.len() > most;
        items.truncate(most);
        Self { items, is_cut, away }
    }
}

/// Nobody waits any more for what is being read.
struct Stops(Cancel);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Notes {
    /// The person's vault; none until one is chosen.
    pub fn inside(&self) -> Option<Inside> {
        self.vault().map(Inside::of)
    }
}

impl Inside {
    pub(crate) fn of(book: Entity<Book>) -> Self {
        Self { book, looking: Rc::default() }
    }

    fn known(&self, cx: &mut App) -> Task<()> {
        let mut looking = self.looking.borrow_mut();
        let looking = looking.get_or_insert_with(|| Looking::new(self.book.clone(), cx));
        let known = self.book.update(cx, |it, cx| it.is_known(looking.entity_id(), cx));
        cx.background_executor().spawn(async move {
            let _ = known.await;
        })
    }

    /// The notes that `query` could be the name of, the best first, by the vault's paths.
    pub fn names(&self, query: &str, most: usize, cx: &mut App) -> Task<Listed<String>> {
        if query.trim().is_empty() {
            return Task::ready(Listed::of(Vec::new(), most, 0));
        }
        let (known, book, query) = (self.known(cx), self.book.clone(), query.to_owned());
        cx.spawn(async move |cx| {
            known.await;
            book.read_with(cx, |it, _| {
                let found = it.index.find(&query, most + 1).into_iter();
                Listed::of(found.map(str::to_owned).collect(), most, 0)
            })
        })
    }

    /// The lines that have every word of `query`. Dropped, it stops.
    pub fn lines(&self, query: &str, most: usize, cx: &mut App) -> Task<Listed<Line>> {
        let (known, book, query) = (self.known(cx), self.book.clone(), query.to_owned());
        cx.spawn(async move |cx| {
            known.await;
            let asked = book
                .read_with(cx, |it, _| Some((it.vault.clone()?, Search::new(&it.index, &query))));
            let Some((vault, search)) = asked else {
                return Listed::of(Vec::new(), most, 0);
            };
            let stops = Stops(Cancel::default());
            let cancel = stops.0.clone();
            let found = cx
                .background_executor()
                .spawn(async move { search.run(&vault, most + 1, &cancel) })
                .await;
            drop(stops);
            Listed::of(found.lines, most, found.away)
        })
    }

    /// Where the note is.
    pub fn file(&self, path: &str, cx: &App) -> Option<PathBuf> {
        self.book.read(cx).vault.as_ref()?.place(path).ok()
    }
}
