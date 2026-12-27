//! The database kinds reached over HTTP, each a [`Driver`] over overterm-net:
//! a statement is a request, its answer read into the one shape every engine
//! answers in. The text each kind's console speaks, and how its answers are
//! read, are `overterm_database`'s; what is here is the requests.
//!
//! [`Driver`]: overterm_database::driver::Driver

pub mod clickhouse;
pub mod http;
pub mod influx;
pub mod neo4j;
