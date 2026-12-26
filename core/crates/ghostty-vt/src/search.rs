//! Finding text on the screen and above it.

use crate::keys::{self, Key};
use crate::raw::{check, get, lend};
use crate::text::empty;
use crate::{Error, Mark, Point, Scroll, Selection, Terminal};
use ghostty_vt_sys as sys;
use std::cmp::Reverse;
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

/// Ghostty finds; the choosing is ours. Its own goes by the list it keeps,
/// and while the screen's rows are on two of its pages that list is out of
/// order (1.4.0 reads the last page before the one above it): next would go
/// down, or half way up the lines.
pub(crate) struct Search {
    raw: sys::GhosttySearch,
    /// Where the chosen match begins, and its number.
    chosen: Option<(Mark, usize)>,
}

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: made by `find` and freed once, by whoever has the terminal.
        unsafe { sys::ghostty_search_free(self.raw) };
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
            self.search = Some(Search { raw: search, chosen: None });
        }
        let Some(search) = &mut self.search else { return Ok(()) };
        search.chosen = None;
        let needle = lend(text.as_bytes());
        // SAFETY: a live search of our terminal; the text is copied.
        check(unsafe {
            let option = keys::GHOSTTY_SEARCH_OPT_NEEDLE.id;
            sys::ghostty_search_set(search.raw, option, from_ref(&needle).cast())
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
            sys::ghostty_search_feed(search.raw);
            loop {
                if sys::ghostty_search_tick(search.raw, &raw mut status) != sys::GHOSTTY_SUCCESS
                    || status == sys::GHOSTTY_SEARCH_STATUS_COMPLETE
                    || start.elapsed() > STEP
                {
                    break;
                }
                if status == sys::GHOSTTY_SEARCH_STATUS_FEED_REQUIRED {
                    sys::ghostty_search_feed(search.raw);
                }
            }
        }
        self.count_chosen();
        self.matches()
    }

    pub fn matches(&self) -> Matches {
        let Some(search) = &self.search else {
            return Matches { complete: true, ..Matches::default() };
        };
        let (mut found, mut status) = (0_usize, 0);
        // SAFETY: a live search; types as the headers give them.
        unsafe {
            field(search.raw, keys::GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &mut found);
            field(search.raw, keys::GHOSTTY_SEARCH_DATA_STATUS, &mut status);
            Matches {
                found,
                chosen: search.chosen.as_ref().map(|(_, number)| *number),
                complete: status == sys::GHOSTTY_SEARCH_STATUS_COMPLETE,
            }
        }
    }

    /// Chooses the next match up the lines, round to the newest after the
    /// oldest, and brings it into view.
    pub fn choose_older(&mut self) -> Option<Selection> {
        self.choose(|chosen, found| chosen.map_or(0, |chosen| (chosen + 1) % found))
    }

    /// The other way.
    pub fn choose_newer(&mut self) -> Option<Selection> {
        self.choose(|chosen, found| chosen.unwrap_or(0).checked_sub(1).unwrap_or(found - 1))
    }

    fn choose(&mut self, which: impl Fn(Option<usize>, usize) -> usize) -> Option<Selection> {
        let matches = self.all_matches();
        self.count_chosen_in(&matches);
        if matches.is_empty() {
            return None;
        }
        let number = which(self.matches().chosen, matches.len());
        let chosen = *matches.get(number)?;
        let mark = self.mark(chosen.start)?;
        self.search.as_mut()?.chosen = Some((mark, number));
        let scroll = self.scroll_position();
        let row = u64::from(chosen.start.row);
        if !(scroll.first..scroll.first + scroll.shown).contains(&row) {
            // In the middle, with what was before and after it.
            self.scroll(Scroll::To(row.saturating_sub(scroll.shown / 2)));
        }
        Some(chosen)
    }

    /// The chosen one's number again: matches come below it, and lines go.
    fn count_chosen(&mut self) {
        if self.search.as_ref().is_some_and(|search| search.chosen.is_some()) {
            let matches = self.all_matches();
            self.count_chosen_in(&matches);
        }
    }

    fn count_chosen_in(&mut self, matches: &[Selection]) {
        let Some((mark, _)) = self.search.as_mut().and_then(|search| search.chosen.take()) else {
            return;
        };
        // None when its line is gone, or is on the screen that isn't shown.
        let number = self
            .position(&mark)
            .and_then(|at| matches.binary_search_by(|found| at.cmp(&found.start)).ok());
        if let Some(search) = &mut self.search {
            search.chosen = number.map(|number| (mark, number));
        }
    }

    /// Where the chosen one begins now.
    pub fn chosen_start(&mut self) -> Option<Point> {
        // Taken for the call and put back: the terminal reads its place.
        let (mark, number) = self.search.as_mut()?.chosen.take()?;
        let at = self.position(&mark);
        self.search.as_mut()?.chosen = Some((mark, number));
        at
    }

    /// The matches in and near the viewport, to mark them.
    pub fn matches_in_view(&mut self) -> Vec<Selection> {
        self.list(keys::GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES)
    }

    /// Every match found so far, the newest first, to mark a scroll bar.
    pub fn all_matches(&mut self) -> Vec<Selection> {
        let mut matches = self.list(keys::GHOSTTY_SEARCH_DATA_MATCHES);
        matches.sort_by_key(|found| Reverse(found.start));
        matches
    }

    fn list(&mut self, key: Key<sys::GhosttySelectionBuffer>) -> Vec<Selection> {
        let Some(search) = &self.search else { return Vec::new() };
        let search = search.raw;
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
