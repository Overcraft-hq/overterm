//! Disk: what takes space on the computer and what of it could go, as a page
//! over the window's tabs. What is so is `overterm-disk`'s; here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `panel` | the page as a window has it |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `reads` | what the disk is read with, one for the app |
//! | `known` | the checkouts of the tabs, and their repositories' worktrees |
//! | `making` | what was read made into rows, away from the interface |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `head` | over the list and under it: how it is arranged, what is to be said |
//! | `side` | the sections, and how full the disk is |
//! | `remembering` | how the page was looked at last |

mod head;
mod keys;
mod known;
mod making;
mod page;
mod panel;
mod reads;
mod remembering;
mod rows;
mod side;
#[cfg(test)]
mod tests;

pub use page::Wishes;
pub use panel::{DISK, Disk};
pub use reads::Reads;
