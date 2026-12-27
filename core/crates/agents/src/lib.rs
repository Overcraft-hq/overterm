//! The coding agents that run in the panes, with no interface: no process is
//! started here and no file is read. Whoever has a pane's text, a hook's words
//! or a session's log hands it in.
//!
//! - [`screen::Screen`]: what a pane shows, and whether an agent [asks]
//!   something on it: [`question::Question`], with the choices it gives.
//!   [`answer`]: which key takes one, and when words may be typed.
//!
//! What an agent shows somebody else may have written: a page that it read, a
//! file's name, a command with a password in it. What leaves this crate to be
//! drawn has gone through [`shown`].
//!
//! [asks]: screen::Screen::asks

pub mod answer;
pub mod question;
pub mod screen;
pub mod shown;
