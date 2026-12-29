//! The notes of a vault, as the search asks the app for them.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, Task};
use overterm_search::checkout::{ContentMatch, Found};

/// The notes that could be called so, by their paths in the vault, at most so many.
pub type Names = Rc<dyn Fn(&str, usize, &mut App) -> Task<Found<String>>>;
/// The lines that say it, from 1, at most so many; and how many notes weren't read, for only
/// the cloud has them.
pub type Lines = Rc<dyn Fn(&str, usize, &mut App) -> Task<(Found<ContentMatch>, usize)>>;

/// Where a note is.
pub type File = Rc<dyn Fn(&str, &App) -> Option<PathBuf>>;

#[derive(Clone)]
pub struct InNotes {
    pub names: Names,
    pub lines: Lines,
    pub file: File,
}

/// How many of each: a few beside everything else, more in their own scope.
pub(crate) fn most(is_wide: bool) -> (usize, usize) {
    if is_wide { (30, 100) } else { (5, 12) }
}
