//! What a database client knows without asking a database.
//!
//! Every engine's client reads the same shapes: SQL as text ([`sql`]), places
//! in it as UTF-16 offsets, as the editor and Swift's `NSRange` count them.

pub mod agents;
pub mod browse;
pub mod bson;
pub mod byte_count;
pub mod checkouts;
mod collation;
pub mod completion;
pub mod connection;
pub mod connection_url;
pub mod console;
pub mod dialect;
pub mod driver;
pub mod editing;
pub mod error_place;
pub mod explain;
pub mod export;
pub mod file_preview;
pub mod format;
pub mod found;
pub mod guess;
pub mod history;
pub mod image;
pub mod image_env;
pub mod inspection;
mod json;
pub mod kafka_wire;
pub mod mongo;
pub mod monitoring;
/// Swift's numbers as text, shared with the lists that aren't a database's.
pub use overterm_swift_text::number;
pub mod observability;
pub mod origin;
pub mod parameters;
pub mod redis;
pub mod redis_edit;
pub mod redis_keys;
pub mod result;
pub mod row_count;
pub mod s3;
pub mod scanner;
pub mod server_text;
pub mod sql;
pub mod sql_schema_change;
pub mod sql_target;
pub mod storage_copy;
pub mod store;
pub mod transactions;
pub mod tunnel;
mod units;
pub mod users;
