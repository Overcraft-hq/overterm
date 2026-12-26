//! A vault of notes, as Obsidian keeps one, with no interface.
//!
//! - [`parser`]: what a note says: links, tags, headings, tasks, properties.
//!   [`yaml`] is what properties are written in, [`code`] what is left alone.

pub mod code;
pub mod names;
pub mod parser;
pub mod yaml;
