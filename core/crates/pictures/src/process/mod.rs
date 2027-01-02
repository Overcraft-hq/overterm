//! The reader as a process of its own, because a picture comes from anywhere:
//! `overterm-picture`, a program that gives up everything but its two pipes
//! before it has read a byte ([`overterm_reader`] is how).
//!
//! [`Reader`] is the app's side: it sends the program the file and has pixels
//! back, whole or, of a picture that moves, one moment after the other. The
//! fonts of a drawing with words are asked for on the way (`fonts`). [`run`]
//! is the program's whole `main`.
//!
//! Its own program, not another task of `overterm-model`: neither has the
//! other's readers in it, with what mistakes they may have, and each stays the
//! smaller for it.

mod answer;
mod reader;

pub use answer::run;
pub use reader::{BOUNDS, Decoded, Frame, Moves, Playing, Reader};

const MAGIC: [u8; 4] = *b"OTPI";
const VERSION: u32 = 1;

/// What is wanted of the file.
mod task {
    /// The picture, or the first of it.
    pub const STILL: u32 = 1;
    /// All of it, as fast as it is taken.
    pub const MOVING: u32 = 2;
}

/// What the program says, each after one of these.
mod said {
    /// A question for a font.
    pub const FONT: u32 = 1;
    /// A still picture's size, whether it moves, a note, and its pixels.
    pub const PICTURE: u32 = 2;
    /// A sentence.
    pub const ERROR: u32 = 3;
    /// One of a moving one's: milliseconds, and its pixels.
    pub const MOMENT: u32 = 4;
    /// There are no more.
    pub const END: u32 = 5;
}
