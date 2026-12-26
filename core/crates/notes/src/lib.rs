//! A vault of notes, as Obsidian keeps one, with no interface.
//!
//! - [`vault::Vault`]: the folder, its files, reading and writing them.
//!   [`obsidian`] is what Obsidian's own settings say; they are never written.
//! - [`parser`]: what a note says: links, tags, headings, tasks, properties.
//!   [`yaml`] is what properties are written in, [`code`] what is left alone.
//! - [`index::Index`]: what the vault says, kept up with its files; who links
//!   to whom. [`links`] has Obsidian's rules of what a link means.
//! - [`canvas`]: an Obsidian canvas, read.
//!
//! A file is named by its path in the vault, with `/` on every system. Places
//! in a text are bytes, always between two characters; lines count from 0.

pub mod access;
pub mod canvas;
pub mod code;
pub mod index;
pub mod links;
pub mod names;
pub mod obsidian;
pub mod parser;
pub mod vault;
pub mod yaml;
