//! HTTP/1.1 — or HTTP/2, for gRPC — to a server over TCP, TLS or a unix
//! socket, or a socket found as it connects (Swift's `UnixHTTPTransport`): what Docker's engine,
//! `kubectl proxy`, the databases' HTTP kinds and the API client are reached
//! by. A thin layer over tokio, hyper and rustls; TLS trusts the system's
//! certificates.
//!
//! - **One [`Net`] for the app**: its own runtime's threads do the I/O, so
//!   what it answers are plain futures any executor can await, and every call
//!   has a blocking twin for a thread of its own.
//! - **Bounded**: a request's whole answer is at most [`Limits::body`]; a
//!   stream is handed over a few chunks at a time, so one open for hours
//!   holds no more than that; a line at most [`lines::LONGEST`].
//! - **Cancellable**: a request cancelled before it is sent is never sent;
//!   one cancelled later has its connection closed.

mod address;
mod cancel;
mod client;
mod error;
pub mod lines;
mod response;

pub use address::{Address, Finder};
pub use cancel::Cancel;
pub use client::{
    Answer, BodyWriter, Duplex, Limits, Net, Protocol, Request, Stream, Transport, Upgraded,
    UpgradedReader, UpgradedWriter,
};
pub use error::Error;
/// A request's method: `Method::POST`.
pub use http::Method;
pub use response::{HttpError, Response};
/// What [`Address::TlsWith`] checks a certificate by.
pub use rustls::ClientConfig as TlsConfig;
