#![allow(
    unsafe_code,
    reason = "an allocator is unsafe to be; this one only counts, and asks the system's"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::File;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{Error, Kind};
use crate::limits::size;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(usize::MAX);
/// What is said past the limit, made while there is memory to make it, and
/// where.
static LAST_WORDS: OnceLock<(File, Vec<u8>)> = OnceLock::new();

/// The reading program's allocator: the system's, counted. No system limits
/// every program's memory without privileges (macOS doesn't at all), and one
/// that does only answers "none left", at which a Rust program aborts. This
/// one ends the program with a sentence for the preview, at the byte.
///
/// ```no_run
/// #[global_allocator]
/// static MEMORY: overterm_model3d::process::Counted = overterm_model3d::process::Counted;
/// ```
#[derive(Debug)]
pub struct Counted;

impl Counted {
    fn take(more: usize) {
        let held = HELD.fetch_add(more, Ordering::Relaxed);
        if held.saturating_add(more) > MOST.load(Ordering::Relaxed) {
            over();
        }
    }

    fn give(less: usize) {
        HELD.fetch_sub(less, Ordering::Relaxed);
    }
}

// SAFETY: every call is the system allocator's own, with the same arguments;
// counting beside it touches no memory it gives.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::take(layout.size());
        // SAFETY: the caller's promise is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::take(layout.size());
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size > layout.size() {
            Self::take(size - layout.size());
        } else {
            Self::give(layout.size() - size);
        }
        // SAFETY: as above.
        unsafe { System.realloc(block, layout, size) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        Self::give(layout.size());
        // SAFETY: as above.
        unsafe { System.dealloc(block, layout) }
    }
}

/// From here on `most` bytes, or `said` goes to `out` and the program ends.
/// Nothing but where [`Counted`] is the allocator.
pub(super) fn limit(most: u64, out: File, said: impl FnOnce(&Error) -> Vec<u8>) {
    let error = Error::new(
        Kind::TooLarge,
        format!("This file needs more than {} of memory to show, so it wasn't read.", size(most)),
    );
    let said = said(&error);
    if LAST_WORDS.set((out, said)).is_ok() {
        MOST.store(usize::try_from(most).unwrap_or(usize::MAX), Ordering::Relaxed);
    }
}

/// Called by an allocation: makes none.
#[cold]
fn over() -> ! {
    // Another thread that comes here too says nothing.
    MOST.store(usize::MAX, Ordering::Relaxed);
    if let Some((out, said)) = LAST_WORDS.get() {
        let _ = (&*out).write_all(said);
    }
    std::process::exit(0)
}
