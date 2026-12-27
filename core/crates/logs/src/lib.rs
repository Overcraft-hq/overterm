//! A log read and kept, whoever writes it — a container's (Docker's), a
//! pod's (Kubernetes'). No I/O of its own but `file_links::resolve`'s look at
//! the disk; a source's stream is its owner's.
//!
//! - `line`: a line parsed — its time, its level, a JSON line's message and
//!   fields (`json`: read and printed as Foundation does, so a line reads as
//!   it did in the Swift app) — and a chunk of text split into lines;
//! - `stamp`: a timestamp as text that sorts, and as a Unix second;
//! - `feed`: the lines a Logs tab shows, bounded, merged by time, paced by a
//!   clock its owner passes in;
//! - `errors`: the Errors strip's newest errors, and pins;
//! - `file_links`: the `file:line`s a line names, and where they are;
//! - `follower`: a source followed again from its last line, nothing twice.

pub mod errors;
pub mod feed;
pub mod file_links;
pub mod follower;
mod json;
pub mod line;
pub mod stamp;

pub use feed::{LogFeed, LogIntake};
pub use follower::{FollowEvent, FollowState, LogSource, follow};
pub use line::{Level, LogLine, Stream, inline_level, lines_of, strip_ansi};
