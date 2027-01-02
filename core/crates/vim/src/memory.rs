//! What Vim remembers from one text to the next.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Again;
use crate::search::Search;

/// The registers, the last search, the last `f` and what `.` does: Vim has
/// one of each for all its texts, and so has the app, which gives the same one
/// to each [`Vim`](crate::Vim). A key that reads far may be pressed on another
/// thread.
#[derive(Debug, Clone, Default)]
pub struct Memory(Arc<Mutex<Kept>>);

#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub registers: HashMap<char, Register>,
    yanked: Option<Yanked>,
    pub search: Option<Search>,
    /// The letter, whether forward, and whether up to it only.
    pub find: Option<(String, bool, bool)>,
    pub change: Option<Again>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Register {
    pub text: String,
    /// Whole lines, put as lines.
    pub lines: bool,
}

/// What was last given to the clipboard, which holds text and nothing of
/// whether it is lines: known again by its length and hash, for it may be
/// long. A system may give `\n` back as `\r\n`.
#[derive(Debug, PartialEq, Eq)]
struct Yanked {
    length: usize,
    hash: u64,
    lines: bool,
}

impl Yanked {
    fn new(text: &str, lines: bool) -> Self {
        let mut hasher = DefaultHasher::new();
        let mut length = 0;
        for piece in text.split('\r') {
            hasher.write(piece.as_bytes());
            length += piece.len();
        }
        length.hash(&mut hasher);
        Self { length, hash: hasher.finish(), lines }
    }
}

impl Memory {
    /// Held for as long as something is copied in or out, no longer.
    pub(crate) fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Into a register, or the clipboard, which is what comes back.
    pub(crate) fn store(&self, name: Option<char>, new: Register) -> Option<String> {
        let mut kept = self.kept();
        match name {
            Some('_') => {}
            Some(name) if name.is_ascii_lowercase() => {
                kept.registers.insert(name, new);
            }
            // A capital adds to the register.
            Some(name) if name.is_ascii_uppercase() => {
                let register = kept.registers.entry(name.to_ascii_lowercase()).or_default();
                if new.lines && !register.lines && !register.text.is_empty() {
                    register.text.push('\n');
                }
                register.lines |= new.lines;
                register.text.push_str(&new.text);
            }
            _ => {
                kept.yanked = Some(Yanked::new(&new.text, new.lines));
                return Some(new.text);
            }
        }
        None
    }

    pub(crate) fn read(
        &self,
        name: Option<char>,
        clipboard: &dyn Fn() -> Option<String>,
    ) -> Option<Register> {
        match name {
            Some('_') => None,
            Some(name) if name.is_ascii_alphabetic() => {
                self.kept().registers.get(&name.to_ascii_lowercase()).cloned()
            }
            _ => {
                let text = clipboard()?;
                let lines = self.kept().yanked == Some(Yanked::new(&text, true));
                Some(Register { text, lines })
            }
        }
    }
}
