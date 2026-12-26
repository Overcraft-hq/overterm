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
    /// All that was there at the last step has been read, or as much of it as
    /// is kept.
    pub complete: bool,
    /// So many were found that the lines above were not read.
    pub more: bool,
}

/// Ghostty finds; the choosing is ours. Its own goes by the list it keeps,
/// and while the screen's rows are on two of its pages that list is out of
/// order (1.4.0 reads the last page before the one above it): next would go
/// down, or half way up the lines.
pub(crate) struct Search {
    raw: sys::GhosttySearch,
    text: String,
    /// Where the chosen match begins, and its number: none when it is above
    /// those that are kept, or is gone.
    chosen: Option<(Mark, Option<usize>)>,
    /// While it is there, few of the matches kept have lost their lines.
    floor: Option<Mark>,
    /// How many there were when they first were too many.
    filled: Option<usize>,
    /// The bytes of output it has not been shown.
    unread: usize,
}

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: made by `find` and freed once, by whoever has the terminal.
        unsafe { sys::ghostty_search_free(self.raw) };
    }
}

/// How long a step reads, about.
const STEP: Duration = Duration::from_millis(1);
/// The matches after which no more lines are read. Ghostty goes through all of
/// its pages for each match, every time it is asked, and takes over a kilobyte
/// for one: a letter's million would hold the terminal for a third of a second
/// a step, in two gigabytes.
const MOST: usize = 10_000;
/// The matches that may lose their lines from one step to the next. Ghostty
/// takes them out one by one, moving all the others each time: a hundred
/// thousand of them took it minutes.
const MOST_GONE: usize = 1_000;
/// How long a choice waits for the lines not read yet.
const WAIT: Duration = Duration::from_millis(2);
/// The output a search may be behind. What passed since it was last fed is read
/// in one go, however much it is, so nobody lets it become much.
const MOST_UNREAD: usize = 32 << 10;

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
            self.search = Some(Search {
                raw: search,
                text: String::new(),
                chosen: None,
                floor: None,
                filled: None,
                unread: 0,
            });
        }
        let Some(search) = &mut self.search else { return Ok(()) };
        search.chosen = None;
        search.floor = None;
        search.filled = None;
        text.clone_into(&mut search.text);
        search.ask(text)
    }

    /// Brings the search up to date with the terminal. Where that would take
    /// long, it begins again instead: the newest lines are soon read.
    fn feed_search(&mut self) -> Option<sys::GhosttySearch> {
        // Taken for the call and put back: the terminal reads its place.
        let floor = self.search.as_mut()?.floor.take();
        let lost = floor.as_ref().is_some_and(|floor| self.position(floor).is_none());
        let search = self.search.as_mut()?;
        search.floor = floor;
        search.unread = 0;
        if lost || search.filled.is_some_and(|filled| search.found() > filled + MOST) {
            search.floor = None;
            search.filled = None;
            // The same text again would change nothing.
            search.ask("").ok()?;
            let text = std::mem::take(&mut search.text);
            let asked = search.ask(&text);
            search.text = text;
            asked.ok()?;
        }
        // SAFETY: a live search of our terminal.
        let fed = unsafe { sys::ghostty_search_feed(search.raw) };
        (fed == sys::GHOSTTY_SUCCESS).then_some(search.raw)
    }

    /// Reads on for a millisecond, new output too. Call it until the matches
    /// are complete, and now and then after, while the search is open.
    pub fn find_more(&mut self) -> Matches {
        self.read_on();
        let matches = self.all_fed();
        self.settle(&matches);
        self.matches()
    }

    /// Has the search follow the output, `bytes` more of it.
    pub(crate) fn keep_up(&mut self, bytes: usize) {
        let Some(search) = &mut self.search else { return };
        search.unread += bytes;
        if search.unread >= MOST_UNREAD {
            let matches = self.all_matches();
            self.settle(&matches);
        }
    }

    fn read_on(&mut self) {
        let start = Instant::now();
        self.feed_search();
        let Some(search) = &self.search else { return };
        let mut status = search.status();
        while status != sys::GHOSTTY_SEARCH_STATUS_COMPLETE
            && search.found() < MOST
            && start.elapsed() < STEP
        {
            // SAFETY: a live search of our terminal.
            unsafe {
                if sys::ghostty_search_tick(search.raw, &raw mut status) != sys::GHOSTTY_SUCCESS {
                    break;
                }
                if status == sys::GHOSTTY_SEARCH_STATUS_FEED_REQUIRED {
                    sys::ghostty_search_feed(search.raw);
                    status = search.status();
                }
            }
        }
    }

    /// Keeps what the next step goes by. `matches` are all there are now.
    fn settle(&mut self, matches: &[Selection]) {
        self.count_chosen(matches);
        let full = matches.len() >= MOST;
        // What is full is not taken out of: there none may be gone.
        let last = matches.len().checked_sub(if full { 1 } else { MOST_GONE });
        let floor = last.and_then(|last| matches.get(last)).map(|found| found.start);
        let old = self.search.as_mut().and_then(|search| search.floor.take());
        let now = old.as_ref().and_then(|mark| self.position(mark));
        let mark = if floor == now { old } else { floor.and_then(|at| self.mark(at)) };
        let Some(search) = &mut self.search else { return };
        search.floor = mark;
        search.filled = full.then(|| search.filled.unwrap_or(matches.len()));
    }

    pub fn matches(&self) -> Matches {
        let Some(search) = &self.search else {
            return Matches { complete: true, ..Matches::default() };
        };
        let found = search.found();
        let complete = search.status() == sys::GHOSTTY_SEARCH_STATUS_COMPLETE;
        let more = !complete && found >= MOST;
        let chosen = search.chosen.as_ref().and_then(|(_, number)| *number);
        Matches { found, chosen, complete: complete || more, more }
    }

    /// Chooses the next match up the lines, round to the newest after the
    /// oldest, and brings it into view. While the lines above are still read
    /// it stays where it is rather than go round too soon.
    pub fn choose_older(&mut self) -> Option<Selection> {
        let begun = Instant::now();
        loop {
            let matches = self.all_matches();
            let at = self.chosen_start();
            // The newest first: those above it are what is left.
            let next = at.map_or(0, |at| matches.partition_point(|found| found.start >= at));
            if next < matches.len() {
                return self.choose(&matches, next);
            }
            if self.matches().complete {
                return self.choose(&matches, 0);
            }
            if begun.elapsed() > WAIT {
                self.settle(&matches);
                return matches.last().copied().filter(|found| Some(found.start) == at);
            }
            self.read_on();
        }
    }

    /// The other way: from the newest to the oldest that is known.
    pub fn choose_newer(&mut self) -> Option<Selection> {
        let matches = self.all_matches();
        let at = self.chosen_start();
        let below = at.map_or(0, |at| matches.partition_point(|found| found.start > at));
        self.choose(&matches, below.checked_sub(1).or(matches.len().checked_sub(1))?)
    }

    fn choose(&mut self, matches: &[Selection], number: usize) -> Option<Selection> {
        let chosen = matches.get(number).copied();
        let mark = chosen.and_then(|chosen| self.mark(chosen.start));
        self.search.as_mut()?.chosen = mark.map(|mark| (mark, Some(number)));
        self.settle(matches);
        let chosen = chosen?;
        let scroll = self.scroll_position();
        let row = u64::from(chosen.start.row);
        if !(scroll.first..scroll.first + scroll.shown).contains(&row) {
            // In the middle, with what was before and after it.
            self.scroll(Scroll::To(row.saturating_sub(scroll.shown / 2)));
        }
        Some(chosen)
    }

    /// The chosen one's number again: matches come below it, and lines go.
    fn count_chosen(&mut self, matches: &[Selection]) {
        // None when its line is gone, or is on the screen that isn't shown.
        let number = self
            .chosen_start()
            .and_then(|at| matches.binary_search_by(|found| at.cmp(&found.start)).ok());
        if let Some((_, counted)) = self.search.as_mut().and_then(|search| search.chosen.as_mut()) {
            *counted = number;
        }
    }

    /// Where the chosen one begins now.
    pub fn chosen_start(&mut self) -> Option<Point> {
        let (mark, number) = self.search.as_mut()?.chosen.take()?;
        let at = self.position(&mark);
        self.search.as_mut()?.chosen = Some((mark, number));
        at
    }

    /// The matches in and near the viewport, to mark them.
    pub fn matches_in_view(&mut self) -> Vec<Selection> {
        self.feed_search();
        self.list(keys::GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES)
    }

    /// Every match kept so far, the newest first, to mark a scroll bar.
    pub fn all_matches(&mut self) -> Vec<Selection> {
        self.feed_search();
        self.all_fed()
    }

    /// The same with the search up to date already.
    fn all_fed(&self) -> Vec<Selection> {
        let mut matches = self.list(keys::GHOSTTY_SEARCH_DATA_MATCHES);
        matches.sort_by_key(|found| Reverse(found.start));
        matches
    }

    /// The search was fed since the terminal last changed.
    fn list(&self, key: Key<sys::GhosttySelectionBuffer>) -> Vec<Selection> {
        let Some(Search { raw: search, .. }) = self.search else { return Vec::new() };
        let mut found = Vec::new();
        // SAFETY: a live search of our terminal, and room for what it says
        // there is.
        unsafe {
            let mut buffer = sys::GhosttySelectionBuffer { ptr: null_mut(), cap: 0, len: 0 };
            field(search, key, &mut buffer);
            found.resize(buffer.len, empty());
            buffer.ptr = found.as_mut_ptr();
            buffer.cap = found.len();
            if !field(search, key, &mut buffer) {
                return Vec::new();
            }
            found.truncate(buffer.len);
        }
        // Where a page begins takes going through the pages; those of the same
        // one follow each other.
        let mut page = (null_mut(), None);
        let mut point = |at: &sys::GhosttyGridRef| {
            if page.0 != at.node || page.1.is_none() {
                let first = sys::GhosttyGridRef { x: 0, y: 0, ..*at };
                page = (at.node, self.point(&first));
            }
            Some(Point { col: at.x, row: page.1?.row + u32::from(at.y) })
        };
        let place = |found: &sys::GhosttySelection| {
            Some(Selection {
                start: point(&found.start)?,
                end: point(&found.end)?,
                block: found.rectangle,
            })
        };
        found.iter().filter_map(place).collect()
    }
}

impl Search {
    fn ask(&self, text: &str) -> Result<(), Error> {
        let needle = lend(text.as_bytes());
        // SAFETY: a live search, asked by who has its terminal; the text is
        // copied.
        check(unsafe {
            let option = keys::GHOSTTY_SEARCH_OPT_NEEDLE.id;
            sys::ghostty_search_set(self.raw, option, from_ref(&needle).cast())
        })
    }

    fn found(&self) -> usize {
        let mut found = 0;
        // SAFETY: a live search, and the type the headers give.
        unsafe { field(self.raw, keys::GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &mut found) };
        found
    }

    fn status(&self) -> sys::GhosttySearchStatus {
        let mut status = sys::GHOSTTY_SEARCH_STATUS_RUNNING;
        // SAFETY: as in `found`.
        unsafe { field(self.raw, keys::GHOSTTY_SEARCH_DATA_STATUS, &mut status) };
        status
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
