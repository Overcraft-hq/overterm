//! A cluster's lists as rows: what is asked of the API server, what it answers,
//! and what is made of the answers. No connection, no thread, no clock, no
//! chance: what time it is, and a seed, are handed in.
//!
//! [`cluster::Cluster`] is what is known of one: its version and all it serves
//! ([`discovery`], which [`walk::Walk`] reads), kept right while somebody looks.
//! There a kind is found by any of its names, with what may be done with it.
//!
//! A list as it comes together:
//!
//! 1. [`scope::Scope`] says in which namespaces, [`kind::Kind`] of what.
//!    [`ask::Listing`] is what to ask, [`ask::Pages`] a list's pages.
//! 2. [`table::Reader`] reads an answer into [`row::Row`]s, [`watch::Decoder`]
//!    a watch's bytes, wherever they are cut. [`status::Status`] is the server's
//!    refusal.
//! 3. [`list::List`] puts them together: several namespaces as one list, one
//!    that refuses left out and said. In it are the [`rows::Rows`], which know
//!    what changed.
//! 4. [`follow::Follow`] keeps such a list as its server has it: what to ask next
//!    and when, after an answer, after a failure and after nothing. It speaks
//!    with whoever holds the connection in the words of [`wire`].
//! 5. [`view::View`] is the rows as they are shown, sorted and held to a
//!    [`filter::Filter`]; each time it is brought up to date it says what whoever
//!    draws has to do. [`selectors`] is the part of a filter the server answers.
//! 6. [`shown`] says which columns there are and how a person left them;
//!    [`rows::Listed::text`] makes a cell's text when it is drawn.
//!
//! Beside them: [`health`], what a row's cells say of how it is; [`time`], ages
//! as `kubectl` says them; [`label`], a row in words; [`export`], a list as CSV;
//! [`overview`], a cluster at a glance; [`url`], a URL without its password; [`manifest`], a text without one quoted
//! in it; [`slots`], how much is open at once;
//! [`problem`], why there is no way to a cluster.
//!
//! All a cluster says may be wrong, broken or hostile. Nothing here panics over
//! it, and each thing kept has an end. What a cell says is the cluster's text:
//! before it leaves the list for an agent, a log or a voice, it goes through
//! `overterm-masking`.

pub mod ask;
pub mod cluster;
pub mod discovery;
pub mod export;
pub mod filter;
pub mod follow;
pub mod health;
pub mod json;
pub mod kind;
pub mod label;
pub mod list;
pub mod manifest;
pub mod overview;
pub mod pinned;
pub mod problem;
pub mod row;
pub mod rows;
pub mod saved;
pub mod scope;
pub mod selectors;
pub mod shown;
pub mod slots;
pub mod status;
pub mod table;
pub mod time;
pub use overterm_masking::url;
pub mod view;
pub mod walk;
pub mod watch;
pub mod wire;
