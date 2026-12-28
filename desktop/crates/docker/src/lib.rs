//! Docker: the engine's containers, images, volumes and networks, as a page
//! over the window's tabs. What the engine says is `overterm-docker`'s; here
//! it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's Docker: one model, one reader of the use, one log of events |
//! | `panel` | the page as a window has it |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `rows` | the lists: their columns, a row, the rows made from the engine's word |
//! | `list` | a row's look and cells, and what a press does |
//! | `view` | the sections, the head, the detail |
//! | `logs` | the detail's Logs tab, followed while it shows |
//! | `ask` | a sheet that asks for words, saying what is wrong as they are typed |
//! | `change` | Settings… and Rename…: a container changed in place through the engine |
//! | `files` | the detail's Files tab: a container's folders, a file saved here, files copied in, what changed |
//! | `inspect` | the detail's Inspect tab: the JSON, its secrets hidden, folded and searched |
//! | `keys` | every key of its own, and the sheet of them |
//! | `terminal` | the detail's Terminal tab: a container's shell, in no tab, kept while the window lives |
//! | `registry` | what the app's Docker asks the `docker` CLI when asked: Scout's scan, the registries' updates |
//! | `scout` | an image's Vulnerabilities tab |
//! | `updates` | Check for Updates on the page: a row's chip, an image's Registry line, Pull Update |
//! | `verbs` | what can be done to the selection |

mod ask;
mod asking;
mod change;
mod clean;
mod compose;
mod files;
mod hub;
mod inspect;
mod keys;
mod list;
mod logs;
mod page;
mod panel;
mod registry;
mod rows;
mod scout;
mod sections;
mod terminal;
#[cfg(test)]
mod tests;
mod updates;
mod verbs;
mod view;

pub use hub::{Docker, Place, Wishes};
pub use panel::{DOCKER, DockerPanel, Shells, Typed, Types};
