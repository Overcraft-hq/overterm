//! The API client's core (Swift's `OvertermAPI`): a collection is Bruno's
//! files, committed with the code, and nothing of Overterm's own is kept for
//! it. Its parts answer as the Swift app's do (`Tests/Answers/api`).

pub mod bru;
pub mod collection;
pub mod cookies;
pub mod curl;
pub mod discovery;
pub mod example;
pub mod graphql;
pub mod graphql_format;
pub mod grpc;
pub mod http_file;
pub mod import;
pub mod mcp_config;
pub mod mcp_oauth;
pub mod mock;
pub mod openapi;
pub mod plan;
pub mod postman;
pub mod protobuf;
pub mod request;
pub mod response;
pub mod secrets;
pub mod tls_exceptions;
pub mod url;
pub mod variables;
pub mod websocket;
pub mod yaml;
