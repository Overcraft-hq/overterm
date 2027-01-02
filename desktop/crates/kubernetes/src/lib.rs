//! The Kubernetes page: the contexts there are, every kind of a cluster as a list, and what
//! lies behind a row; and the panel of a checkout, with what is bound to it ([`rail`]). It
//! changes an object only after a person's yes ([`changing`]), and a text that a person edits
//! is never a file ([`editing`]). A port of the computer can lead into a cluster ([`forwards`]).
//! What else would change a cluster, or open something in one,
//! is there and says why it can't be done yet.

mod access;
mod agents;
mod asking;
mod catalog;
mod changing;
mod charting;
mod clusters;
mod command;
mod compare;
mod detail;
mod docs;
mod editing;
mod explain;
mod follows;
mod forward_sets;
mod forwarding;
mod forwards;
mod forwards_said;
mod gitops;
mod glance;
mod going;
mod health;
mod helm;
mod keys;
mod kubectl;
mod leading;
mod list;
mod lists;
mod manifest;
mod mending;
mod namespaces;
mod numbers;
mod offered;
mod over;
mod page;
mod panel;
mod picker;
mod pinned;
mod quick;
mod rail;
mod reaching;
mod remembered;
mod resizing;
mod running;
mod setting;
mod snippets;
mod steering;
mod switcher;
mod tasks;
mod template;
mod terminal;
mod typed;
mod used;
mod view;
mod watches;

pub use agents::{Asker, worktree};
pub use clusters::{Clusters, Opener, Options};
pub use detail::logs::{Databases, Reads};
pub use detail::metrics::apart::{KUBERNETES_CHART, KubernetesChart};
pub use detail::metrics::zone;
pub use editing::apart::{KUBERNETES_TEXT, KubernetesText};
pub use forwards_said::forward_menu;
pub use manifest::{Begins, Manifest};
pub use overterm_kube_detail::snippet::Filled;
pub use panel::{
    Does, Finds, KUBERNETES, Known, Kubernetes, Typed, Types, show_cluster, show_forwards,
};
pub use rail::{KUBERNETES_RAIL, KubernetesRail};
pub use reaching::{Agrees, reaches};
pub use setting::{Becomes, Writes};
pub use tasks::{TaskContext, TaskContexts};
pub use terminal::{Lost, pin_to};
pub use watches::ask_why;

#[cfg(test)]
mod tests;
