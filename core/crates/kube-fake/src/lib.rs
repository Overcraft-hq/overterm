//! A cluster's API server that is made up. For tests, and in no app.
//!
//! [`lists::Lists`] holds the objects of one kind and answers lists and watches of
//! them as a server does, and wrong when it is told to. [`api::Api`] says what is
//! served, in both ways that can be said. Both are only values: a test asks them
//! and has the answer.
//!
//! [`Fake`] is the two behind HTTP on 127.0.0.1, for whoever has a connection. It
//! keeps every request there was, whatever became of it.

pub mod api;
pub mod docs;
mod http;
pub mod lists;
pub mod table;

pub use http::{Asked, Fake, Reply};
