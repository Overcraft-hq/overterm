//! The reader as a process of its own, because a PDF comes from anywhere:
//! `overterm-page`, a program that gives up everything but its two pipes
//! before it has read a byte ([`overterm_reader`] is how).
//!
//! It isn't `overterm-picture`: neither has the other's readers in it, with
//! what mistakes they may have. And this one is asked more than once. It has
//! the document in its memory as long as somebody looks at it, says how large
//! the pages are, and then draws or reads out what it is asked for.
//!
//! [`Reader`] and [`Document`] are the app's side, [`run`] is the program's
//! whole `main`. A [`Document`] is also what a program's end can't take away:
//! the next question starts another one.

mod answer;
mod document;
mod password;

pub use answer::run;
pub use document::{BOUNDS, Document, Page, Reader, Refused, TIME, Undone};
pub use password::Password;

const MAGIC: [u8; 4] = *b"OTPG";
const VERSION: u32 = 1;

/// The longest file, in bytes.
pub const FILE: u64 = 100 << 20;

/// More pages than this no document has.
const PAGES: usize = 200_000;

/// What the app wants, once the document is open.
mod asks {
    /// An [`Area`](crate::Area), as pixels.
    pub const DRAW: u32 = 1;
    /// A page's words.
    pub const READ: u32 = 2;
}

/// What the program says, each after one of these.
mod said {
    /// A question for a font, in between.
    pub const FONT: u32 = 1;
    /// How many pages, and each one's size in points.
    pub const OPEN: u32 = 2;
    /// It needs a password, or another one.
    pub const LOCKED: u32 = 3;
    /// A sentence instead of a document.
    pub const ERROR: u32 = 4;
    /// More memory would be needed. The program has ended with this.
    pub const TOO_MUCH: u32 = 5;
    /// The pixels asked for, and nothing else: their number is known.
    pub const PICTURE: u32 = 6;
    /// A text and the place of each of its letters.
    pub const LETTERS: u32 = 7;
}
