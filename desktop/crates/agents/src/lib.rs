//! The agents at a glance: every window's tabs as cards, who waits for the person first,
//! and the board of tasks as the page's other view; and the conversations that they had
//! before, in the sidebar. Each is one of the window's [`Panel`](overterm_window::Panel)s;
//! the app says what only it knows ([`Source`], [`Lists`]).
//!
//! | module | |
//! |---|---|
//! | `cards` | the cards read, as long as they are on screen |
//! | `drawing` | a card drawn, and the page of them |
//! | `grid` | how many stand beside each other, and where the keys go |
//! | `page` | the two views, and which one shows |
//! | `sessions` | the earlier conversations of a repository, in the sidebar |
//! | `earlier_view` | their list drawn |
//! | `transcript` | one of them read back, at the right |
//! | `reader` | the agents' logs and opencode's database |
//!
//! What a card says, and which comes first, is `overterm-agents`' `card`. A question on
//! one is the Inbox's own ([`Asked`](overterm_inbox::Asked)), and is answered as there.

mod cards;
mod drawing;
mod earlier_view;
mod grid;
mod page;
mod reader;
mod sessions;
#[cfg(test)]
mod tests;
mod transcript;

pub use cards::{Shows, Source};
pub use page::{AGENTS, Agents, Reads};
pub use reader::Reader;
pub use sessions::{Lists, Read, SESSIONS, Sessions, earlier};
pub use transcript::{SESSION, Session};
