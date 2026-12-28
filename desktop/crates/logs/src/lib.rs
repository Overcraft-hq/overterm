//! A log tab, whoever's lines it shows — a container's (Docker's), a
//! compose project's services merged, a pod's (Kubernetes'). The lines are
//! `overterm-logs`'; how they are looked at is here.
//!
//! | Module | What |
//! |---|---|
//! | `lines` | which lines are let through, where the words looked for are, and the list of them that keeps its place |
//! | `pane` | the tab: the filter, levels, sources, the errors strip, pins, its menu; `LogPane` |

pub mod lines;
mod pane;

pub use lines::{Least, Picked, Shown, Sought, Takes, expression, time};
pub use pane::{Following, LogPane, LogPaneEvent, Look, note};
