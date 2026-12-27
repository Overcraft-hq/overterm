//! The way to a cluster: whose contexts there are, and what is asked of one.
//!
//! `overterm-kube-rows` says what to ask and what an answer means, and has no
//! connection. This crate has it. It only reads: there is no way in it to change
//! anything in a cluster.
//!
//! [`Kubeconfigs`] are the files `kubectl` reads, and [`Contexts`] what they name
//! together, each with its [`settings`]. No credential comes out of a file:
//! `kubectl` signs in, not Overterm. A test can't come upon the person's own
//! files, since there is no way to them but through its
//! [`Platform`](overterm_platform::Platform).

mod context;
mod files;
mod kubeconfig;
mod kubectl;
mod proxy;
pub mod settings;
mod told;

pub use context::{Context, Contexts, Groups, Heading};
pub use files::{Kubeconfigs, Reading, Unread, Why};
pub use kubeconfig::{Auth, Program};
pub use kubectl::Kubectl;
pub use proxy::Proxy;
