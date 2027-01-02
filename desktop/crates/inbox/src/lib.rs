//! The Inbox: all that waits for the person, of every window, in one list. A mark
//! on a tab says that the tab wants him; this puts the question itself before him,
//! what it is about, and the agent's own choices.
//!
//! | Module | What |
//! |---|---|
//! | `list` | the cards, kept as the tabs are while the list is on screen, and what is done with one |
//! | `asked` | a question on a card: what it is about and its choices, for whatever has cards |
//! | `view` | the cards drawn, the pointer and the keys |
//!
//! Which card says what, and in which order, is `overterm_agents::inbox`; an
//! answer goes by `Workspace::answer_agent` and `reply` and in no other way. Nothing is read while
//! the list isn't on screen.

mod asked;
mod list;
#[cfg(test)]
mod tests;
mod view;

pub use asked::{Asked, WasAnswered, elsewhere};
pub use list::{INBOX, Inbox};
