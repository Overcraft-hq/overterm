//! The agents at a glance: every window's tabs as cards, who waits for the person first,
//! and the board of tasks as the page's other view. The page is one of the window's
//! [`Panel`](overterm_window::Panel)s; the app says what only it knows ([`Source`]).
//!
//! | module | |
//! |---|---|
//! | `cards` | the cards read, as long as they are on screen |
//! | `drawing` | a card drawn, and the page of them |
//! | `grid` | how many stand beside each other, and where the keys go |
//! | `page` | the two views, and which one shows |
//!
//! What a card says, and which comes first, is `overterm-agents`' `card`. A question on
//! one is the Inbox's own ([`Asked`](overterm_inbox::Asked)), and is answered as there.

mod cards;
mod drawing;
mod grid;
mod page;
#[cfg(test)]
mod tests;

pub use cards::{Shows, Source};
pub use page::{AGENTS, Agents, Reads};
