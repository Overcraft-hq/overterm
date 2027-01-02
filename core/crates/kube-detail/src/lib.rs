//! One object of a cluster: what it is now, what it belongs to and uses, what happened to
//! it, and its log.
//!
//! No request leaves from here. What is to be asked is handed out ([`detail::Detail`],
//! [`log::Reading`]), an answer comes in as bytes, and what comes out is words, links and
//! tones for whoever draws them.
//!
//! - **A Secret is never asked for.** One GET of it is every value at once, and `kubectl`
//!   keeps them a second time among its annotations.
//! - **`kubectl`'s copy of the object as it was applied is dropped as it is read**
//!   ([`object`]): of any kind, before anybody could look at it.
//! - **A value that looks like a password by its name is masked**, wherever it is shown.
//! - **All of it is somebody else's text.** A field of another shape than Kubernetes has is
//!   as if it weren't there, and a list is as long as its bound says.

pub mod brief;
pub mod certificate;
pub mod changes;
pub mod database;
pub mod detail;
pub mod docs;
pub mod events;
pub mod follow;
pub mod gitops;
pub mod health;
pub mod helm;
pub mod history;
pub mod log;
pub mod loki;
pub mod namespaces;
pub mod object;
pub mod outside;
pub mod overview;
pub mod quick;
pub mod reach;
pub mod rollout;
pub mod runs;
pub mod schedule;
pub mod snippet;
pub mod tab;
pub mod tree;
pub mod versions;
pub mod visits;
pub mod yaml;

/// What an object is asked for as.
pub const JSON: &str = "application/json";
