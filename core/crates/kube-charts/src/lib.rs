//! What a cluster's numbers look like: its charts, and what stands beside them.
//!
//! The numbers come from two places, and a chart looks the same from either: from
//! metrics-server, sampled while somebody looks
//! ([`Ring`](overterm_kube_metrics::ring::Ring)), or from the cluster's Prometheus
//! ([`Reading`](overterm_kube_prometheus::reads::Reading)). Here they become a [`Panel`]: a
//! [`Chart`](overterm_chart::Chart), its newest value, and in a word or two what that means.
//!
//! - [`overview`] is the cluster as a whole, [`strip`] a node's row of cells in it.
//! - [`page`] is one object's: a pod's, a workload's, an autoscaler's, a node's, a namespace's.
//! - [`marks`] is what changed, marked on them, and [`text`] is a chart in words.
//! - [`volume`] is what is in a volume, and when it is full.
//! - [`sizing`] is what containers should ask for.
//!
//! What this has to keep right:
//!
//! - **What wasn't read is never nought.** A chart without its numbers says why ([`Panel::why`]).
//! - **A sum is said only where all of its parts are known.**
//! - **Where a number is from is said with it**, for a mean of five minutes isn't a sample.
//!
//! Nothing here asks for anything, and nothing draws.

pub mod marks;
mod numbers;
pub mod overview;
pub mod page;
mod panel;
pub mod sizing;
pub mod strip;
pub mod text;
pub mod volume;

pub use numbers::{Back, Numbers, Samples};
pub use panel::{Chip, From, Panel};

#[cfg(test)]
mod tests;
