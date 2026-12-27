//! What a database client knows without asking a database.
//!
//! Every engine's client reads the same shapes: SQL as text ([`sql`]), places
//! in it as UTF-16 offsets, as the editor and Swift's `NSRange` count them.

pub mod dialect;
pub mod scanner;
pub mod sql;
mod units;
