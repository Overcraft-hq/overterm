//! A file from anywhere, read by a process of its own: one that crashes, hangs
//! or eats memory takes a preview with it, never the terminals, and what it
//! held is gone when it exits. This is what every such program shares, both
//! halves of it; what is read, and how that is said, is the program's own.
//!
//! **The app's half** is [`Program`]: it starts the program, lets who asked
//! talk to it, and ends what takes too long or nobody waits for any more.
//!
//! **The program's half** is [`run`], its whole `main`, and [`close`]. The
//! program is given nothing but its two pipes. It opens no file, not even the
//! one it reads: that comes through its standard input ([`wire::send`],
//! [`wire::receive`]). So before it has read a byte of the file it can give up
//! everything else, for good and by the system's own means. On Windows most of
//! that is done as it is started, and it reads nothing if it wasn't:
//!
//! | | macOS | Linux | Windows |
//! |---|---|---|---|
//! | files, network, other programs | none: a sandbox profile that allows nothing | none: a seccomp filter with some twenty calls | none: an `AppContainer` without capabilities |
//! | memory | counted | counted, and `RLIMIT_AS` | counted, and the job's |
//! | processor time | `RLIMIT_CPU` | `RLIMIT_CPU` | the job's |
//!
//! `<program> --check <folder>` tries what it has given up and says how that
//! went: for a test, and for a packaged app on a system we don't have. On
//! Windows it says "not closed" to who starts it from a shell.
//!
//! "Counted" is [`Counted`], the program's allocator: past its limit the
//! program says so and ends. Real time is the app's to watch.

mod answer;
mod ask;
mod check;
mod closed;
mod memory;
#[cfg(feature = "test-support")]
pub mod test_support;
mod words;

/// Numbers, texts and lists as they pass between the two.
pub mod wire;

pub use answer::{Room, close, run};
pub use ask::{Bounds, Cancel, Child, Clock, Ended, Lost, Program, Started};
pub use closed::{Open, Way};
pub use memory::{Counted, held};
pub use words::{plain, size};
