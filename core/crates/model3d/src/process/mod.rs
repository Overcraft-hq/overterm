//! The reader as a process of its own, because a model comes from anywhere:
//! `overterm-model`, a program that gives up everything but its two pipes
//! before it has read a byte ([`overterm_reader`] is how).
//!
//! [`Reader`] is the app's side: it sends the program the file, answers for
//! the files beside the model and takes the model back ([`crate::wire`]).
//! [`run`] is the program's whole `main`. A texture's name goes out as a
//! question that the app answers, or refuses, by its own look at the folder.

mod answer;
mod reader;

pub use answer::run;
pub use overterm_reader::Bounds;
pub use reader::{BOUNDS, Reader};

/// What the reading process says, each after one of these.
mod said {
    /// A file beside the model: its name, and the most of it that is read.
    pub const ASK: u32 = 1;
    pub const MODEL: u32 = 2;
    /// A kind and a sentence.
    pub const ERROR: u32 = 3;
}
