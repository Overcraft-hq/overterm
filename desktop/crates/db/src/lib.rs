//! Databases: the saved connections, and what is open of each, as a page over
//! the window's tabs. What a database says is the drivers' (`overterm-database`
//! and its driver crates); here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's databases: the store, the drivers, a session a connection |
//! | `session` | one connection opened: its driver, the catalog read a part at a time |
//! | `form` | what the connection form asks for a kind, and what it reads and writes (pure) |
//! | `sheet` | the form, over the window; its secrets kept in memory until Save |
//! | `secret` | a password's field: dots, never copied out |
//! | `tree` | the list: groups, connections, schemas, tables (pure) |
//! | `page` | what the page shows and what the person does |
//! | `view` | the page drawn, and its keys |
//! | `panel` | the page as a window has it |
//!
//! A secret never goes to a file: the store hands it to the system's secret
//! store (`overterm-platform`), an isolated run's in memory.

#[cfg(test)]
mod answers;
mod form;
mod hub;
mod page;
mod panel;
mod secret;
mod session;
mod sheet;
#[cfg(test)]
mod tests;
mod tree;
mod view;

pub use hub::{Databases, Ground};
pub use panel::{DATABASE, DatabasePanel};
