//! Every vault is a folder made here, and the platform an isolated one: nothing
//! of the person's is looked for, read or written.

mod about;
mod agents;
mod branches;
mod diagrams;
mod graph;
mod keeping;
mod lines;
mod links;
mod page;
mod panel;
#[cfg(target_os = "macos")]
pub mod quick_look;
mod reader;
// Its `gh` is a script of the shell's.
#[cfg(unix)]
mod reviewed;
mod stage;
