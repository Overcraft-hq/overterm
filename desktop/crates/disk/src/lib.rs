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
//! | `scanning` | a folder that the person chose, their home too |
//! | `compared` | a folder's reading against an earlier one of it |
//! | `map` | the treemap over Folders' list |
//! | `volume` | Volume: the disk's figures, and where each comes from |
//! | `grown` | What Grew: now against an earlier checkpoint |
//! | `around` | what goes on in a folder that is about to go |
//! | `doing` | what goes, from the key to the end: looked at, asked, looked at again |
//! | `links` | from another view to what it is about here |
//! | `room` | how full the disks are, looked after while there is a window |
//! | `full` | a command that failed for want of room, said on its tab and in its pane |
//! | `agents` | the same disk for agents that ask about it |
//! | `hands` | what the page needs of the app to do something |
//! | `making` | what was read made into rows, away from the interface |
//! | `rows` | the lists: their columns, a row, a cell |
//! | `keys` | every key of its own, what each does, and why it can't |
//! | `head` | over the list and under it: how it is arranged, what is to be said |
//! | `side` | the sections, and how full the disk is |
//! | `remembering` | how the page was looked at last |

mod agents;
mod around;
mod compared;
mod doing;
mod folders;
mod full;
mod grown;
mod hands;
mod head;
mod keys;
mod known;
mod links;
mod making;
mod map;
mod page;
mod panel;
mod reads;
mod remembering;
mod room;
mod rows;
mod scanning;
mod side;
#[cfg(test)]
mod tests;
mod volume;

pub use around::Docker;
pub use full::Full;
pub use hands::Hands;
pub use links::{Link, show};
pub use page::Wishes;
pub use panel::{DISK, Disk};
pub use reads::Reads;
pub use room::Low;
