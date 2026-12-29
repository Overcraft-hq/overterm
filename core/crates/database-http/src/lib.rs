//! The database kinds reached over HTTP, each a [`Driver`] over overterm-net:
//! a statement is a request, its answer read into the one shape every engine
//! answers in. The text each kind's console speaks, and how its answers are
//! read, are `overterm_database`'s; what is here is the requests.
//!
//! [`Driver`]: overterm_database::driver::Driver

pub mod aws;
pub mod bigquery;
pub mod bigquery_edit;
pub mod bigquery_monitor;
pub mod clickhouse;
pub mod clickhouse_edit;
pub mod clickhouse_monitor;
pub mod clickhouse_users;
pub mod connect;
mod document_manage;
pub mod dynamo;
pub mod dynamo_edit;
pub mod dynamo_monitor;
pub mod http;
pub mod influx;
pub mod influx_monitor;
pub mod influx_users;
pub mod ksql;
pub mod neo4j;
pub mod neo4j_edit;
pub mod neo4j_monitor;
pub mod neo4j_users;
pub mod observability;
pub mod rabbit;
pub mod rabbit_monitor;
pub mod rabbit_users;
pub mod rest;
pub mod search;
pub mod search_edit;
pub mod search_monitor;
pub mod search_users;
mod sql_manage;
pub mod storage;
mod xml;
