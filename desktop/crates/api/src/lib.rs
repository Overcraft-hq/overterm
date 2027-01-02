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
//! | `graphql` | a GraphQL request's schema, read by introspection and shown as text |
//! | `completing` | what a GraphQL query offers: the schema's fields, arguments, types |
//! | `grpc_view` | a gRPC request: its method from the server's, Invoke, the replies |
//! | `response` | a request's answer, its history and their differences |
//! | `socket` | a WebSocket request's socket and transcript (pure but for the socket) |
//! | `files` | a collection's files made, renamed, copied, imported, as Swift's (pure but for the files) |
//! | `manage` | what the page does to the files: names asked, the Trash asked, a run begun |
//! | `marks` | which environments the person marked production, in Overterm's folder (pure but for its file) |
//! | `rpc` | a gRPC request's methods (reflection, protoc) and its call |
//! | `run` | a folder's or a collection's requests run one after another |
//! | `page` | what the page shows and what the person does |
//! | `websocket` | a WebSocket request: Connect, the message composer, the transcript |
//! | `variable` | a variable that another page has, into the environment, once it is asked |
//! | `view` | the page and a request drawn, and the page's keys |
//! | `panel` | the page as a window has it |
//!
//! **The files are Bruno's.** A request in the form is an edit to its
//! editor's text, never a model saved some other way; nothing of Overterm's
//! is written into a collection, and an environment's secrets go to the
//! system's secret store (`overterm-platform`).

mod agents;
#[cfg(test)]
mod answers;
mod completing;
mod described;
mod described_request;
mod discovery;
mod drafts;
mod files;
mod form;
mod graphql;
mod grpc_stream;
mod grpc_view;
mod hub;
mod manage;
mod marks;
mod mcp;
mod mcp_answering;
mod mcp_view;
mod mock;
mod mock_view;
mod page;
mod panel;
mod request;
mod response;
mod rpc;
mod run;
mod send;
mod socket;
#[cfg(test)]
mod tests;
mod tree;
mod variable;
mod view;
mod websocket;

pub use agents::{AgentWishes, Checkout, ForAgents, agent_feature};
pub use discovery::Ports;
pub use hub::{Apis, Ground, Wishes};
pub use page::read_collections;
pub use panel::{API, ApiPanel, add_variable, request_to};
