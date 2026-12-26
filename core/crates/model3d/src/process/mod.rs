//! The reader as a process of its own, because a model comes from anywhere:
//! one that crashes, hangs or eats memory takes a preview with it, never the
//! terminals, and what it held is gone when it exits.
//!
//! [`Reader`] is the app's side: it starts the program, sends it the file,
//! answers for the files beside the model, takes the model back
//! ([`crate::wire`]) and ends what takes too long or nobody waits for any
//! more. [`run`] is the program's whole `main` (`overterm-model`).
//!
//! The program is given nothing but its two pipes. It opens no file, not even
//! the model's: a file comes through its standard input, and a texture's name
//! goes out as a question that the app answers, or refuses, by its own look
//! at the folder. So before it has read a byte of the file it can give up
//! everything else, for good and by the system's own means. On Windows most of
//! that is done as it is started, and it reads nothing if it wasn't:
//!
//! | | macOS | Linux | Windows |
//! |---|---|---|---|
//! | files, network, other programs | none: a sandbox profile that allows nothing | none: a seccomp filter with some twenty calls | none: an `AppContainer` without capabilities |
//! | memory | counted | counted, and `RLIMIT_AS` | counted, and the job's |
//! | processor time | `RLIMIT_CPU` | `RLIMIT_CPU` | the job's |
//!
//! `overterm-model --check <folder>` tries what it has given up and says how
//! that went: for a test, and for a packaged app on a system we don't have. On
//! Windows it says "not closed" to who starts it from a shell.
//!
//! "Counted" is [`Counted`], the program's allocator: past its limit the
//! program says so and ends. Real time is the app's to watch.

mod answer;
mod check;
mod closed;
mod memory;
mod reader;

pub use answer::run;
pub use memory::Counted;
pub use reader::{Bounds, Reader};

/// What the reading process says, each after one of these.
mod said {
    /// A file beside the model: its name, and the most of it that is read.
    pub const ASK: u32 = 1;
    pub const MODEL: u32 = 2;
    /// A kind and a sentence.
    pub const ERROR: u32 = 3;
}

/// A piece of a file on its way. Its end is an empty one.
const PIECE: usize = 1 << 20;
