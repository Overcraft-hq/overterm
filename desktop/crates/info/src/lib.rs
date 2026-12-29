//! Tab Info: where a tab is, what runs in it, what that uses and which ports it
//! listens on, and what its agents have used in their conversations ([`Logs`]).
//!
//! [`Readings`] is the app's one reader of what runs on the computer
//! (`overterm-activity`'s sampler), for whatever view wants to know: it says when
//! there is a new reading, and reads nothing while nobody asks. [`TabInfo`] asks
//! for its own tab alone, from when it is made until it is dropped. It shows, and
//! changes nothing: no process hears of it.

mod readings;
mod sessions;
#[cfg(test)]
mod tests;
mod view;

pub use readings::{Mask, Readings};
pub use sessions::{Asked, Logs, Question};
pub use view::{Seen, Shown, TabInfo};
