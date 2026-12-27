//! The Inbox: all that waits for the person, of every window, in one list. A mark
//! on a tab says that the tab wants him; this puts the question itself before him,
//! what it is about, and the agent's own choices.
//!
//! | Module | What |
//! |---|---|
//! | `list` | the cards, kept as the tabs are while the list is on screen, and what is done with one |
//! | `sight` | how much of what a question is about has been before the person |
//! | `view` | the cards drawn, the pointer and the keys |
//!
//! Which card says what, and in which order, is `overterm_agents::inbox`; an
//! answer goes by `Workspace::answer` and in no other way. Nothing is read while
//! the list isn't on screen.

mod list;
mod sight;
#[cfg(test)]
mod tests;
mod view;

pub use list::{INBOX, Inbox};
