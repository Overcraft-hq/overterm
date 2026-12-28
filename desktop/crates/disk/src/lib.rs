//! Disk: what takes space on the computer and what of it could go, as a page
//! over the window's tabs. What is so is `overterm-disk`'s; here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `panel` | the page as a window has it |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `reads` | what the disk is read with, one for the app |
//! | `known` | the checkouts of the tabs, and their repositories' worktrees |
//! | `folders` | Folders: a checkout from the inside, and what of it is ticked |
//! | `around` | what goes on in a folder that is about to go |
//! | `doing` | what goes, from the key to the end: looked at, asked, looked at again |
//! | `hands` | what the page needs of the app to do something |
//! | `making` | what was read made into rows, away from the interface |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `head` | over the list and under it: how it is arranged, what is to be said |
//! | `side` | the sections, and how full the disk is |
//! | `remembering` | how the page was looked at last |

mod around;
mod doing;
mod folders;
mod hands;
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

pub use around::Docker;
pub use hands::Hands;
pub use page::{Production, Wishes};
pub use panel::{DISK, Disk};
pub use reads::Reads;
