//! What starts terraform. No other part of Overterm does, and here is all it is
//! ever started for.
//!
//! - **A command line isn't put together by whoever needs one.** There is a function
//!   for each, and a list of them that is private ([`Terraform`]): another can't be
//!   written down, so there is none to refuse. None has a flag that skips a question
//!   (`-auto-approve`), a lock or a part of a plan, nor one that takes terraform to
//!   another folder.
//! - **What it is run for decides which variables it has** ([`environment`]). What only
//!   reads the configuration has no credential and no home that holds one, though
//!   `validate` starts the providers. What changes a command unseen
//!   (`TF_CLI_ARGS_apply`) or logs values (`TF_LOG`) reaches none.
//! - **A run ends**: by itself, at its time, or when nobody waits for it any more. It
//!   is asked with an interrupt first, on which terraform gives its lock back. What it
//!   says is read to a bound, and past it said to be too much.
//! - **An error quotes no code.** Terraform's own summary and the line it names, and
//!   not the lines beside it: there the values stand.
//! - **In an isolated run nobody's terraform is looked for**, only one in the run's own
//!   home, or the one its settings name.
//!
//! What terraform says is read by `overterm-terraform`.

pub mod environment;
mod find;
mod line;
mod run;
mod scratch;

pub use find::{Asked, NotFound};
pub use run::{Error, Files, Runs, Terraform};
