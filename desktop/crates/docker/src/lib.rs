//! Docker: the engine's containers, images, volumes and networks, as a page
//! over the window's tabs. What the engine says is `overterm-docker`'s; here
//! it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's Docker: one model, one reader of the use, one log of events |
//! | `panel` | the page as a window has it |
//! | `rail` | the rail's panel: the checkout's stack, what runs elsewhere, what went wrong there |
//! | `switcher` | ⌃⌘P: a container or a project by a few letters, over any tab |
//! | `stale` | a compose service's image older than the code it was built from, on its Overview |
//! | `slot` | the container the rail picked, in the window's place at the right |
//! | `page` | what it shows and what the person made of it; when it reads |
//! | `rows` | the lists: their columns, a row, the rows made from the engine's word |
//! | `list` | a row's look and cells, and what a press does |
//! | `view` | the sections, the head, the detail |
//! | `logs` | the detail's Logs tab, followed while it shows |
//! | `agents` | the `docker_` tools agents call: reads, and writes asked first |
//! | `ask` | a sheet that asks for words, saying what is wrong as they are typed |
//! | `change` | Settings… and Rename…: a container changed in place through the engine |
//! | `engine` | what a write asks first on this engine: production's questions, a read-only engine's refusals |
//! | `files` | the detail's Files tab: a container's folders, a file saved here, files copied in, what changed |
//! | `database` | a database container's client in a tab (`q`), its connection in the Database page (`d`) |
//! | `inspect` | the detail's Inspect tab: the JSON, its secrets hidden, folded and searched |
//! | `keys` | every key of its own, and the sheet of them |
//! | `terminal` | the detail's Terminal tab: a container's shell, in no tab, kept while the window lives |
//! | `registry` | what the app's Docker asks the `docker` CLI when asked: Scout's scan, the registries' updates |
//! | `scout` | an image's Vulnerabilities tab |
//! | `updates` | Check for Updates on the page: a row's chip, an image's Registry line, Pull Update |
//! | `verbs` | what can be done to the selection |

mod agents;
mod ask;
mod asking;
mod change;
mod clean;
mod compose;
mod database;
mod described;
mod engine;
mod files;
mod graph;
mod here;
mod hub;
mod inspect;
mod keys;
mod list;
mod logs;
mod page;
mod panel;
mod project;
mod rail;
mod registry;
mod rows;
mod scout;
mod sections;
mod slot;
mod stale;
mod switcher;
mod terminal;
#[cfg(test)]
mod tests;
mod updates;
mod verbs;
mod view;

pub use agents::{AgentWishes, Ask, Checkout, ForAgents, TypesInFront, feature as agent_feature};
pub use database::{OpensDatabase, database_of};
pub use here::{Here, show_container, show_project};
pub use hub::{Docker, Place, SshPlace, Wishes};
pub use panel::{DOCKER, DockerPanel, Shells, Typed, Types, panels};
pub use rail::{DockerRail, RAIL};
pub use scout::show_image;
pub use slot::{DockerSlot, SLOT};
