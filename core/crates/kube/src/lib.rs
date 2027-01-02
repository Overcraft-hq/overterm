//! The way to a cluster: whose contexts there are, and what is asked of one.
//!
//! `overterm-kube-rows` says what to ask and what an answer means, and has no
//! connection. This crate has it. All it does is read, but for one [`change`] at a time that
//! a person said yes to.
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
//! 4. A [`change`] of one object is asked about with [`Ways::asks`] and done with
//!    [`Ways::change`], by a proxy that lets nothing else through.
//!
//! What the person may do there at all is told by [`access`].
//!
//! A terminal goes to one context by a [`pin`], and in it `kubectl` goes [`inside`] a pod. A
//! [`forward`] is a `kubectl` of the app's own, for as long as somebody wants it. Where one
//! that a person typed goes is read of its words ([`typed`]). The files of a container are
//! listed and copied by a `kubectl` as well ([`within`]). What `argocd`, `flux` and `helm` do
//! they do in a terminal too, once a person said yes ([`tab`]).

pub mod access;
pub mod change;
mod client;
mod context;
mod files;
pub mod forward;
mod gitops;
pub mod inside;
mod kubeconfig;
mod kubectl;
pub mod pin;
mod proxy;
pub mod settings;
pub mod tab;
mod told;
pub mod typed;
mod ways;
pub mod within;

pub use client::{Asks, Client, Kept, seed};
pub use context::{Context, Contexts, Groups, Heading};
pub use files::{Kubeconfigs, Reading, Unread, Why};
pub use gitops::{Marked, OpenApp};
pub use kubeconfig::{Auth, Program};
pub use kubectl::Kubectl;
pub use proxy::Proxy;
pub use told::{Lets, Only};
pub use ways::{
    Answer, Began, Changing, Clock, Fate, Kubectls, Limits, Opens, Stand, Stream, Tells, Trial,
    Unanswered, Way, Ways,
};
