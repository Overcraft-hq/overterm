//! Activity: what runs on the computer, whose it is and what it uses, as a page
//! over the window's tabs. What is so is `overterm-activity`'s; here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `panel` | the page as a window has it |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `making` | a reading made into rows, away from the interface |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `side` | the sections, the busiest, the computer's figures |
//! | `head` | over the list and under it: the filter, how it is arranged, what is to be said |

mod head;
mod keys;
mod making;
mod page;
mod panel;
mod rows;
mod side;
#[cfg(test)]
mod tests;

pub use page::Wishes;
pub use panel::{ACTIVITY, Activity};
