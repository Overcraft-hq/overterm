//! What the agents have used and what is left of their limits: the gauge at the strip's end,
//! and the view that it opens at the right.
//!
//! | module | |
//! |---|---|
//! | `known` | what was read, one for the app, and what the person is told of it |
//! | `asking` | Claude Code's own command, the one way that anybody is asked |
//! | `page` | the view, and what the strip shows of it |
//! | `drawing` | the limits, the money and where it went |
//!
//! How a log is read, what a token costs and when a figure is too old to be said is
//! `overterm-usage`'s.

mod asking;
mod drawing;
mod known;
mod page;
#[cfg(test)]
mod tests;

pub use asking::Asking;
pub use known::{Limits, Options, Source, Spent, Usage, Warning, tightest};
pub use page::{Page, USAGE};
