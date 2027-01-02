//! The sidebar's first panel: the folder of the tab in front as a tree.
//!
//! | Module | What |
//! |---|---|
//! | `tree` | which folders are open and the rows that come of it, without a view or a disk |
//! | `disk` | what a folder holds, a new file, another name |
//! | `follow` | hearing that a folder has something else in it |
//! | `panel` | the three together, while the panel is on screen |
//! | `verbs` | the menu, and what is done to a file |
//! | `marks` | what somebody else says of a row |
//! | `moves` | a file beside itself once more |
//! | `drag` | a row dragged: into another folder, onto a terminal, to another program |
//! | `quick_look` | a Mac's own preview of the selected row |
//! | `view` | the rows drawn, the pointer and the keys |
//!
//! Nothing is read on the interface's thread, and nothing at all while the
//! panel isn't on screen. A folder that changed is read again and drawn only
//! if it holds something else; one that changes all the time is read less
//! often, the longer reading it takes.

mod disk;
mod drag;
mod follow;
mod marks;
mod moves;
mod panel;
#[cfg(target_os = "macos")]
mod quick_look;
#[cfg(test)]
mod tests;
mod tree;
mod verbs;
mod view;

pub use marks::{Mark, Marks};
pub use panel::{FILES, Files};
