//! The Kubernetes page: the contexts there are, every kind of a cluster as a list, and what
//! lies behind a row. It only reads. What would change a cluster, or open something in one,
//! is there and says why it can't be done yet.

mod catalog;
mod clusters;
mod command;
mod detail;
mod glance;
mod health;
mod keys;
mod kubectl;
mod list;
mod numbers;
mod over;
mod page;
mod panel;
mod picker;
mod remembered;
mod view;

pub use clusters::{Clusters, Opener, Options};
pub use panel::{Finds, KUBERNETES, Known, Kubernetes, Types, show_cluster};

#[cfg(test)]
mod tests;
