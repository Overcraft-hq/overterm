//! Finding text on the screen and above it.

use crate::keys::{self, Key};
use crate::raw::{check, get, lend};
use crate::text::empty;
use crate::{Error, Selection, Terminal};
use ghostty_vt_sys as sys;
use std::ptr::{from_ref, null, null_mut};
use std::time::{Duration, Instant};

/// How far a search has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    pub found: usize,
    /// The chosen one's number, from the newest: 0 is nearest the bottom.
    pub chosen: Option<usize>,
    /// All that was there at the last step has been read.
    pub complete: bool,
}

pub(crate) struct Search(sys::GhosttySearch);

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: made by `find` and freed once, by whoever has the terminal.
        unsafe { sys::ghostty_search_free(self.0) };
    }
}

/// How long a step reads, about.
const STEP: Duration = Duration::from_millis(1);

impl Terminal {
    /// Looks for a text; an empty one ends the search. ASCII letters match in
    /// either case, every other character only itself. Nothing is read yet:
    /// that is [`find_more`](Self::find_more)'s.
    pub fn find(&mut self, text: &str) -> Result<(), Error> {
        if text.is_empty() {
            self.search = None;
            return Ok(());
        }
        if self.search.is_none() {
            let mut search = null_mut();
            // SAFETY: our terminal, which frees the search before itself.
            check(unsafe { sys::ghostty_search_new(null(), &raw mut search, self.raw()) })?;
            self.search = Some(Search(search));
        }
        let Some(search) = &self.search else { return Ok(()) };
        let needle = lend(text.as_bytes());
        // SAFETY: a live search of our terminal; the text is copied.
        check(unsafe {
            let option = keys::GHOSTTY_SEARCH_OPT_NEEDLE.id;
            sys::ghostty_search_set(search.0, option, from_ref(&needle).cast())
        })
    }

    /// Reads on for a millisecond, new output too. Call it until the matches
    /// are complete, and now and then after, while the search is open.
    pub fn find_more(&mut self) -> Matches {
        let Some(search) = &self.search else {
            return Matches { complete: true, ..Matches::default() };
        };
        let start = Instant::now();
        let mut status = sys::GHOSTTY_SEARCH_STATUS_RUNNING;
        // SAFETY: a live search of our terminal.
        unsafe {
            sys::ghostty_search_feed(search.0);
            loop {
                if sys::ghostty_search_tick(search.0, &raw mut status) != sys::GHOSTTY_SUCCESS
                    || status == sys::GHOSTTY_SEARCH_STATUS_COMPLETE
                    || start.elapsed() > STEP
                {
                    break;
                }
                if status == sys::GHOSTTY_SEARCH_STATUS_FEED_REQUIRED {
                    sys::ghostty_search_feed(search.0);
                }
            }
        }
        self.matches()
    }

    pub fn matches(&self) -> Matches {
        let Some(search) = &self.search else {
            return Matches { complete: true, ..Matches::default() };
        };
        let (mut found, mut chosen, mut status) = (0_usize, 0_usize, 0);
        // SAFETY: a live search; types as the headers give them.
        unsafe {
            field(search.0, keys::GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &mut found);
            field(search.0, keys::GHOSTTY_SEARCH_DATA_STATUS, &mut status);
            let any = field(search.0, keys::GHOSTTY_SEARCH_DATA_SELECTED_INDEX, &mut chosen);
            Matches {
                found,
                chosen: any.then_some(chosen),
                complete: status == sys::GHOSTTY_SEARCH_STATUS_COMPLETE,
            }
        }
    }

    /// Chooses the next match up the lines, round to the newest after the
    /// oldest, and brings it into view.
    pub fn choose_older(&mut self) -> Option<Selection> {
        self.choose(sys::GHOSTTY_SEARCH_OPT_SELECT_NEXT)
    }

    /// The other way.
    pub fn choose_newer(&mut self) -> Option<Selection> {
        self.choose(sys::GHOSTTY_SEARCH_OPT_SELECT_PREV)
    }

    fn choose(&mut self, which: sys::GhosttySearchOption) -> Option<Selection> {
        let search = self.search.as_ref()?.0;
        // SAFETY: a live search of our terminal; these options take NULL.
        if unsafe { sys::ghostty_search_set(search, which, null()) } != sys::GHOSTTY_SUCCESS {
            return None;
        }
        self.show();
        let mut chosen = empty();
        // SAFETY: as above, and the sized struct this key takes. Nothing has
        // changed the terminal since, so its references hold.
        unsafe {
            field(search, keys::GHOSTTY_SEARCH_DATA_SELECTED_MATCH, &mut chosen)
                .then(|| self.points(&chosen))?
        }
    }

    /// The matches in and near the viewport, to mark them.
    pub fn matches_in_view(&mut self) -> Vec<Selection> {
        self.list(keys::GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES)
    }

    /// Every match found so far, the newest first, to mark a scroll bar.
    pub fn all_matches(&mut self) -> Vec<Selection> {
        self.list(keys::GHOSTTY_SEARCH_DATA_MATCHES)
    }

    fn list(&mut self, key: Key<sys::GhosttySelectionBuffer>) -> Vec<Selection> {
        let Some(search) = &self.search else { return Vec::new() };
        let search = search.0;
        // SAFETY: a live search of our terminal. The feed brings its
        // references up to date; nothing changes the terminal after it.
        unsafe {
            if sys::ghostty_search_feed(search) != sys::GHOSTTY_SUCCESS {
                return Vec::new();
            }
            let mut buffer = sys::GhosttySelectionBuffer { ptr: null_mut(), cap: 0, len: 0 };
            field(search, key, &mut buffer);
            let mut found = vec![empty(); buffer.len];
            buffer.ptr = found.as_mut_ptr();
            buffer.cap = found.len();
            if !field(search, key, &mut buffer) {
                return Vec::new();
            }
            found.truncate(buffer.len);
            found.iter().filter_map(|found| self.points(found)).collect()
        }
    }
}

/// Reads one of a search's fields.
///
/// # Safety
/// `search` is alive and the caller's.
unsafe fn field<T>(search: sys::GhosttySearch, key: Key<T>, out: &mut T) -> bool {
    // SAFETY: the caller's word.
    unsafe { get(sys::ghostty_search_get, search, key, out) }
}
