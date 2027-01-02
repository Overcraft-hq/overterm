//! Keeping other programs from reading what is typed, while it is a password.
//!
//! - **macOS**: Secure Event Input, which a terminal turns on at a password
//!   prompt. It holds for the whole system: left on, no other app's shortcuts,
//!   expander or input method works, so it is held as briefly as can be and
//!   let go of whatever happens.
//! - **Linux** and **Windows** have nothing of the kind, and nothing is done.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Turns it on (true) or off, and says whether that was done.
type Switch = Box<dyn Fn(bool) -> bool + Send + Sync>;

/// The app's one switch, which its [`Hold`]s share: on with the first of them,
/// off with the last. The system counts what it is told, and what it is told
/// here is never more than one on without its off. Clones are the same one.
///
/// Used on the interface's thread, unlike the rest of this crate: it is the
/// one the system means, and doesn't wait.
#[derive(Clone)]
pub struct SecureInput(Arc<Inner>);

struct Inner {
    switch: Switch,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    holds: usize,
    on: bool,
    /// For good: the app is quitting.
    over: bool,
}

impl SecureInput {
    /// One that tells `switch` instead of the system: a test's.
    pub fn with(switch: impl Fn(bool) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner { switch: Box::new(switch), state: Mutex::default() }))
    }

    /// Where the system has it.
    pub(crate) fn system() -> Option<Self> {
        #[cfg(target_os = "macos")]
        return Some(Self::with(macos::switch));
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// On until this, and every other hold, is dropped.
    #[must_use]
    pub fn hold(&self) -> Hold {
        self.0.count(|holds| holds + 1);
        Hold(self.clone())
    }

    pub fn is_on(&self) -> bool {
        self.0.lock().on
    }

    /// Off for good, whoever still holds it: the app is quitting, and what
    /// holds it may never be dropped.
    pub fn end(&self) {
        self.0.lock().over = true;
        self.0.count(|holds| holds);
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn count(&self, change: impl FnOnce(usize) -> usize) {
        let mut state = self.lock();
        state.holds = change(state.holds);
        let wanted = state.holds > 0 && !state.over;
        // Refused, it is as it was: an on that failed has no off.
        if wanted != state.on && (self.switch)(wanted) {
            state.on = wanted;
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // Every hold has a clone of this: none is left.
        debug_assert!(!self.lock().on, "secure input was left on");
    }
}

impl fmt::Debug for SecureInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecureInput({})", if self.is_on() { "on" } else { "off" })
    }
}

/// See [`SecureInput::hold`].
#[derive(Debug)]
pub struct Hold(SecureInput);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.0.count(|holds| holds - 1);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    #![allow(unsafe_code, reason = "Carbon's is a C interface")]

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }

    pub fn switch(on: bool) -> bool {
        // SAFETY: neither takes anything, nor gives anything but a status.
        let status =
            unsafe { if on { EnableSecureEventInput() } else { DisableSecureEventInput() } };
        status == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> (SecureInput, Arc<Mutex<Vec<bool>>>) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let record = told.clone();
        let input = SecureInput::with(move |on| {
            record.lock().unwrap().push(on);
            true
        });
        (input, told)
    }

    #[test]
    fn it_is_on_once_however_many_hold_it() {
        let (input, told) = recorded();
        let first = input.hold();
        let second = input.clone().hold();
        drop(first);
        assert!(input.is_on());
        assert_eq!(*told.lock().unwrap(), [true]);
        drop(second);
        assert!(!input.is_on());
        drop(input.hold());
        assert_eq!(*told.lock().unwrap(), [true, false, true, false]);
    }

    #[test]
    fn quitting_ends_it_whoever_holds_it() {
        let (input, told) = recorded();
        let held = input.hold();
        input.end();
        input.end();
        let late = input.hold();
        drop((held, late));
        assert_eq!(*told.lock().unwrap(), [true, false]);
        let (input, told) = recorded();
        input.end();
        assert_eq!(*told.lock().unwrap(), [false; 0]);
    }

    #[test]
    fn it_is_let_go_of_when_a_thread_panics() {
        let (input, told) = recorded();
        let held = input.hold();
        let _ = std::thread::spawn(move || {
            let _held = held;
            panic!("on purpose");
        })
        .join();
        assert_eq!(*told.lock().unwrap(), [true, false]);
    }

    #[test]
    fn an_on_that_was_refused_has_no_off() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let record = told.clone();
        let input = SecureInput::with(move |on| {
            record.lock().unwrap().push(on);
            false
        });
        drop(input.hold());
        assert_eq!(*told.lock().unwrap(), [true]);
    }
}
