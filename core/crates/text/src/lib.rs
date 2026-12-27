//! A text being edited, with no interface: what the editor pane and the pages
//! that hold an editor (a database's console, a request, a cluster object)
//! have under them.
//!
//! - [`Buffer`]: the text, its edits, undo and redo, and what was saved.
//! - [`Document`]: a buffer and the file it came from. It never writes over
//!   what someone else wrote, and never drops an unsaved edit, without being
//!   told to: [`Conflict`] is the question, [`Resolution`] the answer.
//! - [`Finder`]: finding and replacing, on any thread, stopped when asked.
//! - [`Fingerprint`]: which lines are other than they were.
//! - [`MergeConflict`]: what a merge left for a person to choose from.
//! - [`commands`]: what the editor's keys do to a text and its selections.
//! - [`position`]: bytes, characters, UTF-16 and lines, each from the other.
//!
//! Places are bytes, always between two characters. A line ends at `\n`; the
//! `\r` before it belongs to the ending, and a `\r` alone ends nothing. The
//! text is a rope: a clone costs nothing and shares what isn't edited, so
//! whatever takes long (saving, finding, highlighting) is given one and does
//! its work on another thread.

mod buffer;
mod changed;
pub mod commands;
mod document;
mod edit;
mod file;
mod find;
mod indent;
mod lines;
mod merging;
pub mod position;
#[cfg(windows)]
mod replace;

pub use buffer::{Applied, Buffer, Kind, State};
pub use changed::{ChangedLines, Fingerprint};
pub use document::{Conflict, Document, Outcome, Resolution, Save, SaveError, Saved};
pub use edit::{BadEdit, Change, Edit, Selection, Splice, compose, joined};
pub use file::{Disk, Encoding, Loaded, MAX_BYTES, OpenError, TextFile};
pub use find::{Cancel, Finder, Found, Query};
pub use indent::{IndentStyle, LineEnding};
pub use lines::Line;
pub use merging::{
    MARK_SIZE, MergeConflict, Side, Sides, Taken, Unclear, has_mark, may_begin_conflict,
};
pub use ropey::Rope;
pub use ropey::iter::Chunks;
