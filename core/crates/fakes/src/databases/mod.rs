//! The databases' servers (#173, #174): the Swift scenarios have ClickHouse,
//! Redis, MongoDB and Prometheus/Loki/Tempo made up
//! (`Sources/OvertermE2E/E2E*Server.swift`), and the drivers are tried against
//! real servers (`Scripts/database-test-servers.sh`). What the database
//! scenarios need made up is here, on the loopback and nowhere else:
//!
//! - [`redis::FakeRedis`]: RESP, its keys in memory, a password if asked for.
//! - [`s3::FakeS3`]: S3's REST API as the storage client speaks it, its
//!   buckets in memory; signatures are not checked, never a credential kept.
//! - [`observability::FakeObservability`]: Prometheus, Loki and Tempo in one,
//!   their data made around the moment they are asked.

mod http;
pub mod observability;
pub mod redis;
pub mod s3;
