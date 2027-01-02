//! Databases: the saved connections, and what is open of each, as a page over
//! the window's tabs. What a database says is the drivers' (`overterm-database`
//! and its driver crates); here it is shown.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's databases: the store, the drivers, a session a connection |
//! | `session` | one connection opened: its driver, the catalog read a part at a time |
//! | `form` | what the connection form asks for a kind, and what it reads and writes (pure) |
//! | `console` | a connection's console: its text, a run, a stop, what it asks first |
//! | `completing` | what the console's editor offers: the catalog's tables, columns, keywords, metrics |
//! | `grid` | a result's rows: sorted here, copied in the export's formats |
//! | `history` | a connection's history: searched, into the console, kept as a query |
//! | `edit` | a result's rows edited: whether, the Save's statements, its question |
//! | `row` | a row's values in a sheet, into the grid's edits |
//! | `redis` | a Redis database's keys, SCANned a page at a time, a key read in the console |
//! | `server` | a connection's Server page: its tabs, read only while shown |
//! | `users` | a connection's users and grants, a change asked first, sent once |
//! | `storage` | a bucket's files: browsed, shown, uploaded, downloaded, copied, deleted |
//! | `storage_ask` | what a bucket's writes ask first (pure) |
//! | `tail` | a Kafka topic followed as a log after TAIL, never as a consumer group |
//! | `statements` | what the page writes (a table's rows) and asks before a run (pure) |
//! | `sheet` | the form, over the window; its secrets kept in memory until Save |
//! | `secret` | a password's field: dots, never copied out |
//! | `tree` | the list: groups, connections, schemas, tables (pure) |
//! | `page` | what the page shows and what the person does |
//! | `view` | the page drawn, and its keys |
//! | `panel` | the page as a window has it |
//! | `described` | the page as a scenario reads and presses it |
//!
//! A secret never goes to a file: the store hands it to the system's secret
//! store (`overterm-platform`), an isolated run's in memory.

mod agents;
#[cfg(test)]
mod answers;
mod asker;
mod completing;
mod console;
mod copying;
mod described;
mod edit;
mod form;
mod grid;
mod history;
mod hub;
mod observe;
mod page;
mod panel;
mod pubsub;
mod redis;
mod redis_key;
mod row;
mod secret;
mod server;
mod session;
mod sheet;
mod statements;
mod storage;
mod storage_ask;
mod tail;
#[cfg(test)]
mod tests;
mod tree;
mod users;
mod view;

pub use agents::{AgentWishes, Ask as AgentAsk, ForAgents, feature as agent_feature};
pub use console::Wishes;
pub use hub::{Databases, Finds, Ground, Reaches};
pub use panel::{
    DATABASE, DatabasePanel, chosen_connection, open_found, open_trace, show_connection,
};
