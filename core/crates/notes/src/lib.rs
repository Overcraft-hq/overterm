//! A vault of notes, as Obsidian keeps one, with no interface.
//!
//! - [`vault::Vault`]: the folder, its files, reading and writing them.
//!   [`obsidian`] is what Obsidian's own settings say; they are never written.
//! - [`parser`]: what a note says: links, tags, headings, tasks, properties.
//!   [`yaml`] is what properties are written in, [`code`] what is left alone.
//! - [`index::Index`]: what the vault says, kept up with its files; who links
//!   to whom. [`links`] has Obsidian's rules of what a link means.
//! - [`rename::Rename`]: moving a note or a folder, with the links that would
//!   break written again. [`writing`]: what the keys do to a note; [`slash`],
//!   what `/` offers; [`sections`], its parts; [`dates`], as Moment writes them.
//! - [`search`]: the notes by what they say; [`query`], a table of them.
//!   [`base`]: Obsidian's bases, run over the index.
//! - [`template`]: what a new note starts with, and the daily notes;
//!   [`append`], what is put into a note from elsewhere; [`work`], the notes
//!   about a branch, a pull request, and an agent's; [`session`], what an
//!   agent's session came to; [`tasks`], what is open.
//! - [`completion`]: what typing asks for, and what there is.
//! - [`graph`]: the notes and their links as a picture.
//! - [`live`]: a note's text drawn as what it says, but for the line one is on.
//! - [`undo`]: what Overterm wrote, kept so that it can be put back.
//! - [`scope`]: which notes agents may reach.
//! - [`mention`]: a place in the code that a note names.
//! - [`canvas`]: an Obsidian canvas, read. [`drawing`]: an Excalidraw drawing,
//!   read and written as its plugin does.
//!
//! A file is named by its path in the vault, with `/` on every system. Places
//! in a text are bytes, always between two characters; lines count from 0.

pub mod access;
pub mod append;
pub mod base;
pub mod canvas;
pub mod code;
pub mod completion;
pub mod dates;
pub mod drawing;
pub mod graph;
pub mod index;
pub mod links;
pub mod live;
pub mod mention;
pub mod names;
pub mod obsidian;
pub mod parser;
pub mod query;
pub mod rename;
pub mod scope;
pub mod search;
pub mod sections;
pub mod session;
pub mod slash;
mod sort;
pub mod tasks;
pub mod template;
mod threads;
pub mod undo;
pub mod vault;
pub mod work;
pub mod writing;
pub mod yaml;
