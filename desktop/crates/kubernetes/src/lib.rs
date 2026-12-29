//! The Kubernetes page: the contexts there are, every kind of a cluster as a list, and what
//! lies behind a row. It changes an object only after a person's yes ([`changing`]). What else
//! would change a cluster, or open something in one, is there and says why it can't be done yet.

mod agents;
mod asking;
mod catalog;
mod changing;
mod clusters;
mod command;
mod compare;
mod detail;
mod gitops;
mod glance;
mod health;
mod helm;
mod keys;
mod kubectl;
mod list;
mod numbers;
mod over;
mod page;
mod panel;
mod picker;
mod quick;
mod remembered;
mod switcher;
mod terminal;
mod view;

pub use agents::Asker;
pub use clusters::{Clusters, Opener, Options};
pub use detail::metrics::zone;
pub use panel::{Finds, KUBERNETES, Known, Kubernetes, Typed, Types, show_cluster};

#[cfg(test)]
mod tests;
