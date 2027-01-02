//! A terminal pane: a program's screen drawn by GPUI, and the keyboard, the
//! mouse, the clipboard and dropped files given to it.
//!
//! [`TerminalPane`] is the view. What a program's output means is
//! `ghostty-vt`'s; starting it is `overterm-platform`'s. Between them:
//!
//! | Module | What |
//! |---|---|
//! | `pane` | the view: what happens when something is typed, clicked, said |
//! | `element`, `ink` | a frame drawn; rows shaped once and kept |
//! | `behind` | the person's picture behind the text |
//! | `icons` | icons drawn by us, where their font can't be had |
//! | `runs`, `sprites`, `metrics` | which text, which lines, which cells: no GPUI in them |
//! | `keys`, `input` | keys, and input methods |
//! | `records` | keys for a Windows console |
//! | `settings`, `pane::binds` | the person's configuration, and what their keys do |
//! | `select`, `drops`, `questions` | selecting, dropped files, what is asked |
//! | `addresses` | addresses written as plain text |
//! | `pane::search` | finding text |
//! | `copying`, `pane::copy_mode` | copy mode: its keys and how they move, without a pane; the pane in it |
//! | `pane::secure_input` | the keyboard kept from other programs at a password prompt |
//! | `session`, `shell`, `asked` | the program's threads; the person's shell, or what they start instead |
//! | `accessible` | the screen for a screen reader |
//!
//! Nothing here waits on the interface's thread: a program is read, parsed
//! and written to on threads of its own.

mod accessible;
mod addresses;
mod asked;
mod behind;
mod clipboard;
mod copying;
mod drops;
mod element;
mod icons;
mod ink;
mod input;
mod integration;
mod keys;
mod metrics;
mod pane;
mod paths;
mod pictures;
mod questions;
mod records;
mod runs;
mod select;
mod session;
mod settings;
mod shell;
mod sprites;

pub use behind::Behind;
pub use clipboard::{SecretCopies, mark_secret_copies};
pub use element::TerminalSketch;
pub use pane::{Launch, PaneEvent, PaneStats, Placed, Ran, TerminalPane, binding, performs};
pub use paths::{Folders, Named};
pub use settings::{Padding, TerminalSettings};
