//! The way to a cluster: whose contexts there are, and what is asked of one.
//!
//! `overterm-kube-rows` says what to ask and what an answer means, and has no
//! connection. This crate has it. It only reads: there is no way in it to change
//! anything in a cluster.
//!
//! 1. [`Kubeconfigs`] are the files `kubectl` reads, and [`Contexts`] what they name
//!    together, each with its [`settings`]. No credential comes out of a file:
//!    `kubectl` signs in, not Overterm. A test can't come upon the person's own
//!    files, since there is no way to them but through its
//!    [`Platform`](overterm_platform::Platform).
//! 2. [`Ways`] has one [`Proxy`] to each cluster that anybody asks, opened when it
//!    is, and closed when nobody did for a while. It is told the contexts whenever
//!    they are read. How it stands with one is its [`Stand`].
//! 3. [`Client`] is one cluster as somebody looks at it: what it serves, and the
//!    lists they follow. It gives back futures for the app to run; when it is told
//!    of news it looks at what is [`Kept`].
//!
//! A terminal goes to one context by a [`pin`].

mod client;
mod context;
mod files;
mod gitops;
mod kubeconfig;
mod kubectl;
pub mod pin;
mod proxy;
pub mod settings;
mod told;
mod ways;

pub use client::{Asks, Client, Kept, seed};
pub use context::{Context, Contexts, Groups, Heading};
pub use files::{Kubeconfigs, Reading, Unread, Why};
pub use gitops::{Marked, OpenApp};
pub use kubeconfig::{Auth, Program};
pub use kubectl::Kubectl;
pub use proxy::Proxy;
pub use ways::{
    Answer, Began, Clock, Kubectls, Limits, Opens, Stand, Stream, Unanswered, Way, Ways,
};
