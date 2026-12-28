//! Keeping the computer from falling asleep by itself, while something runs that nobody
//! sits before. The screen may still go dark, and a lid that is closed or a person who
//! says so sends it to sleep all the same.
//!
//! - **macOS**: a power assertion, `PreventUserIdleSystemSleep`; `pmset -g assertions`
//!   shows it under [`REASON`].
//! - **Windows**: the thread's execution state, `ES_SYSTEM_REQUIRED`.
//! - **Linux**: nothing. It would be an inhibitor of logind's, asked for over D-Bus and
//!   held as an open file.
//!
//! The system lets go of either when the app ends, however that happens.

use std::fmt;

/// What the system says it is held for.
pub const REASON: &str = "Overterm: an agent's turn is running";

/// Turns it on (true) or off, and says whether that was done.
type Switch = Box<dyn FnMut(bool) -> bool>;

/// One for the app. Used on the interface's thread alone, like
/// [`SecureInput`](crate::secure_input::SecureInput): Windows means the thread that asks,
/// and neither system waits. Dropped, it is off.
pub struct Awake {
    switch: Switch,
    is_on: bool,
}

impl Awake {
    /// One that tells `switch` instead of the system: a test's.
    pub fn with(switch: impl FnMut(bool) -> bool + 'static) -> Self {
        Self { switch: Box::new(switch), is_on: false }
    }

    /// Where the system has it.
    pub(crate) fn system() -> Option<Self> {
        #[cfg(target_os = "macos")]
        return Some(Self::with(macos::switch()));
        #[cfg(windows)]
        return Some(Self::with(windows::switch));
        #[cfg(not(any(target_os = "macos", windows)))]
        None
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The system is told only what is new. Refused, it is as it was, and asked again
    /// the next time.
    pub fn set(&mut self, wanted: bool) {
        if wanted != self.is_on && (self.switch)(wanted) {
            self.is_on = wanted;
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}

impl fmt::Debug for Awake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Awake({})", if self.is_on { "on" } else { "off" })
    }
}

#[cfg(target_os = "macos")]
mod macos {
    #![allow(unsafe_code, reason = "IOKit's is a C interface")]

    use objc2_core_foundation::CFString;

    const ON: u32 = 255;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMAssertionCreateWithName(
            kind: &CFString,
            level: u32,
            name: &CFString,
            id: *mut u32,
        ) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
    }

    pub fn switch() -> impl FnMut(bool) -> bool {
        let mut held = None;
        move |on| {
            if on {
                let kind = CFString::from_static_str("PreventUserIdleSystemSleep");
                let (name, mut id) = (CFString::from_static_str(super::REASON), 0);
                // SAFETY: both texts live until it returns, and it writes one number.
                let status = unsafe { IOPMAssertionCreateWithName(&kind, ON, &name, &raw mut id) };
                held = (status == 0).then_some(id);
                return held.is_some();
            }
            // SAFETY: the number is one it gave, and is given back once.
            held.take().is_none_or(|id| unsafe { IOPMAssertionRelease(id) } == 0)
        }
    }
}

#[cfg(windows)]
mod windows {
    #![allow(unsafe_code, reason = "Win32's is a C interface")]

    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    pub fn switch(on: bool) -> bool {
        let state = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
        // SAFETY: it takes a number, and gives the one before it: 0 where it refused.
        unsafe { SetThreadExecutionState(state) }.0 != 0
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn the_system_is_told_only_what_is_new() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let (record, mut refusals) = (told.clone(), 1);
        let mut awake = Awake::with(move |on| {
            record.borrow_mut().push(on);
            let is_refused = refusals > 0;
            refusals -= i32::from(is_refused);
            !is_refused
        });
        awake.set(false);
        assert!(told.borrow().is_empty());
        awake.set(true);
        assert!(!awake.is_on());
        awake.set(true);
        awake.set(true);
        assert!(awake.is_on());
        drop(awake);
        assert_eq!(*told.borrow(), [true, true, false]);
    }

    /// The real one, for a moment: it only keeps a computer awake that a test runs on.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_system_takes_it_and_gives_it_back() {
        let mut awake = Awake::system().unwrap();
        awake.set(true);
        assert!(awake.is_on());
        awake.set(false);
        assert!(!awake.is_on());
    }
}
