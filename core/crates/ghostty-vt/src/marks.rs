//! Places in the terminal that stay with their text.

use crate::Point;
use crate::keys;
use crate::raw::read;
use ghostty_vt_sys as sys;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// A place that output, scrolling and reflow carry along with its text. Ask
/// the terminal where it is now with
/// [`position`](crate::Terminal::position). Dropping it forgets the place.
#[derive(Debug)]
pub struct Mark {
    id: u64,
    /// Freeing a place writes to the terminal, which may be another thread's
    /// just now: the terminal does it, when it is next used.
    dropped: Arc<Mutex<Vec<u64>>>,
}

impl PartialEq for Mark {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Arc::ptr_eq(&self.dropped, &other.dropped)
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        self.dropped.lock().unwrap_or_else(PoisonError::into_inner).push(self.id);
    }
}

/// The places a program's own marks may hold. Every one costs a little each
/// time a line scrolls away, and a program can print them without end.
const MOST_FROM_OUTPUT: usize = 4096;

#[derive(Default)]
pub(crate) struct Marks {
    next: u64,
    places: HashMap<u64, sys::GhosttyTrackedGridRef>,
    dropped: Arc<Mutex<Vec<u64>>>,
}

impl Marks {
    /// Frees the places whose marks were dropped.
    pub fn sweep(&mut self) {
        let ids = std::mem::take(&mut *self.dropped.lock().unwrap_or_else(PoisonError::into_inner));
        for id in ids {
            if let Some(place) = self.places.remove(&id) {
                // SAFETY: made by `track`, freed once, by whoever has the
                // terminal.
                unsafe { sys::ghostty_tracked_grid_ref_free(place) };
            }
        }
    }

    /// Where the cursor is, for a mark in the output. The alternate screen's
    /// are not kept: the screen itself isn't.
    ///
    /// # Safety
    /// `terminal` is alive and the caller's.
    pub unsafe fn at_cursor(&mut self, terminal: sys::GhosttyTerminal) -> Option<Mark> {
        if self.places.len() >= MOST_FROM_OUTPUT {
            self.sweep();
            if self.places.len() >= MOST_FROM_OUTPUT {
                return None;
            }
        }
        let (mut screen, mut x, mut y) = (0, 0_u16, 0_u16);
        // SAFETY: the caller's word, and each field's type as the headers say.
        unsafe {
            read(terminal, keys::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &mut screen);
            read(terminal, keys::GHOSTTY_TERMINAL_DATA_CURSOR_X, &mut x);
            read(terminal, keys::GHOSTTY_TERMINAL_DATA_CURSOR_Y, &mut y);
            if screen != sys::GHOSTTY_TERMINAL_SCREEN_PRIMARY {
                return None;
            }
            let at = Point { col: x, row: u32::from(y) }.raw(sys::GHOSTTY_POINT_TAG_ACTIVE);
            self.track(terminal, at)
        }
    }

    /// # Safety
    /// `terminal` is alive and the caller's.
    pub unsafe fn track(
        &mut self,
        terminal: sys::GhosttyTerminal,
        at: sys::GhosttyPoint,
    ) -> Option<Mark> {
        let mut place = std::ptr::null_mut();
        // SAFETY: the caller's word, and a handle to write to.
        let result = unsafe { sys::ghostty_terminal_grid_ref_track(terminal, at, &raw mut place) };
        if result != sys::GHOSTTY_SUCCESS {
            return None;
        }
        self.next += 1;
        self.places.insert(self.next, place);
        Some(Mark { id: self.next, dropped: Arc::clone(&self.dropped) })
    }

    /// Where a mark is on its screen, or None once its text is gone.
    pub fn position(&self, mark: &Mark) -> Option<Point> {
        let place =
            self.places.get(&mark.id).filter(|_| Arc::ptr_eq(&mark.dropped, &self.dropped))?;
        let mut point = sys::GhosttyPointCoordinate::default();
        // SAFETY: a live place of this terminal's, which the caller has.
        let result = unsafe {
            sys::ghostty_tracked_grid_ref_point(
                *place,
                sys::GHOSTTY_POINT_TAG_SCREEN,
                &raw mut point,
            )
        };
        (result == sys::GHOSTTY_SUCCESS).then_some(Point { col: point.x, row: point.y })
    }

    pub fn free_all(&mut self) {
        for (_, place) in self.places.drain() {
            // SAFETY: as in `sweep`.
            unsafe { sys::ghostty_tracked_grid_ref_free(place) };
        }
    }
}
