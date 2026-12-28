//! The API client: the Bruno collections of the checkout in front, and its
//! requests open in an editor, as a page over the window's tabs. What a request
//! is and does is the core's (`overterm-api`, `overterm-api-script`); here it is
//! shown and edited.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's: the settings, the environment picked for each collection, the secrets' store, the sends and their results |
//! | `tree` | the list: collections, folders, requests in Bruno's order (pure) |
//! | `form` | what the request view edits, as blocks of the file (pure) |
//! | `request` | a request open: its file in an editor, a form over the text |
//! | `send` | what a send is made of: the environment, its secrets, what runs left |
//! | `response` | a request's answer, its history and their differences |
//! | `page` | what the page shows and what the person does |
//! | `view` | the page and a request drawn, and the page's keys |
//! | `panel` | the page as a window has it |
//!
//! **The files are Bruno's.** A request in the form is an edit to its
//! editor's text, never a model saved some other way; nothing of Overterm's
//! is written into a collection, and an environment's secrets go to the
//! system's secret store (`overterm-platform`).

#[cfg(test)]
mod answers;
mod form;
mod hub;
mod page;
mod panel;
mod request;
mod response;
mod send;
#[cfg(test)]
mod tests;
mod tree;
mod view;

pub use hub::{Apis, Ground, Wishes};
pub use panel::{API, ApiPanel};
