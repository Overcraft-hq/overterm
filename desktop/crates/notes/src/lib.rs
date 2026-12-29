//! Notes: a vault, which is Obsidian's folder, in the window's sidebar. What a
//! note says, what links to it and how a file is written is the core's
//! (`overterm-notes`); here it is shown, and asked about.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's: the settings, the vault they name, the checkouts' docs opened beside it |
//! | `book` | one vault: read off the interface's thread and followed, while a panel shows it |
//! | `rows` | its tree as lines (pure) |
//! | `sides` | the lines under the tree: links, outline, tags, tasks (pure) |
//! | `panel` | the panel as a window has it |
//! | `view` | it drawn, and its keys |
//! | `lower` | the part under the tree drawn |
//! | `verbs` | what is done to a note: made, renamed, moved, put in the trash, ticked |
//! | `sheet` | a name asked for over the window |
//!
//! **The vault is Obsidian's.** `.obsidian/` is read and never written, nothing
//! of Overterm's is kept in the vault, and every write is the core's
//! (`Vault`). With no vault chosen nothing is looked for: the panel says so
//! and asks.

mod book;
mod hub;
mod lower;
mod panel;
mod rows;
mod sheet;
mod sides;
#[cfg(test)]
mod tests;
mod verbs;
mod view;

pub use hub::{Ground, Notes, Wishes};
pub use panel::{NOTES, NotesPanel, OpensAt};
