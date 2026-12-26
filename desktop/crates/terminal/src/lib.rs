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
//! | `icons` | icons drawn by us, where their font can't be had |
//! | `runs`, `sprites`, `metrics` | which text, which lines, which cells: no GPUI in them |
//! | `keys`, `input` | keys, and input methods |
//! | `records` | keys for a Windows console |
//! | `settings`, `pane::binds` | the person's configuration, and what their keys do |
//! | `select`, `drops`, `questions` | selecting, dropped files, what is asked |
//! | `addresses` | addresses written as plain text |
//! | `pane::search`, `field` | finding text, and the line it is typed in |
//! | `pane::secure_input` | the keyboard kept from other programs at a password prompt |
//! | `session`, `shell`, `asked` | the program's threads; the person's shell, or what they start instead |
//! | `accessible` | the screen for a screen reader |
//!
//! Nothing here waits on the interface's thread: a program is read, parsed
//! and written to on threads of its own.

mod accessible;
mod addresses;
mod asked;
mod clipboard;
mod drops;
mod element;
mod field;
mod icons;
mod ink;
mod input;
mod integration;
mod keys;
mod metrics;
mod pane;
mod pictures;
mod questions;
mod records;
mod runs;
mod select;
mod session;
mod settings;
mod shell;
mod sprites;

pub use pane::{
    Copy, Find, Launch, PaneEvent, PaneStats, Paste, SelectAll, TerminalPane, performs,
};
pub use settings::{Padding, TerminalSettings};
