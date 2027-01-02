//! Terraform in the window. In the sidebar the roots of the checkout in front, each a card
//! once it is opened: where its state is, whether a person has marked it as production, and
//! what to know before anything is run there. At the right a plan, risky things first, and
//! what became of it once it was applied.
//!
//! What is true of a root, of a plan and of an apply is said by `overterm-terraform` and
//! `overterm-terraform-run`, in their words: here it is only read at the right time, off the
//! thread that draws, and shown.
//!
//! - **Nothing is planned by itself**, and nothing is applied without its question.
//! - **A panel that isn't on screen reads nothing.** A plan or an apply that was begun goes
//!   on, whoever looks.
//! - Nothing counts as production but by the person's marks. Until those are read, nothing
//!   is run from here.
//!
//! | Module | What |
//! |---|---|
//! | `known` | the app's one: what was run, what the person has marked, which states that makes production |
//! | `reading` | a checkout and one of its roots, read from the disk and by git |
//! | `panel`, `card` | the sidebar's panel, and how it is drawn |
//! | `lines` | a plan as lines of one height |
//! | `plan`, `page` | the place at the right, and how it is drawn |
//! | `jobs`, `results` | an init, a validate and tests in the same place, and how they are drawn |
//! | `more` | what else is done with a plan: the lock waited for, a part of it, its summary, an agent asked why it has failed |
//! | `around` | what the app does for that |
//! | `runs` | the list of all that was run |
//! | `state` | what is in a state, masked, in that place too |
//! | `worktree` | a new worktree's roots, got ready for `validate` |
//! | `every`, `every_page` | the roots of all checkouts that a tab is in, and the page that lists them |
//! | `switcher` | the same over any tab, for the keys |
//! | `hands` | what is done with one of those |
//! | `reviewed`, `reviewed_page` | the roots that a review touches, over its files, and what is posted of their plans |
//! | `reviewing` | what a review's plan is asked about by |
//! | `asking` | its questions as the window asks them |

mod around;
mod asking;
mod card;
mod compared;
mod every;
mod every_page;
mod hands;
mod jobs;
mod known;
mod lines;
mod more;
mod page;
mod panel;
mod plan;
mod reading;
mod results;
mod reviewed;
mod reviewed_page;
mod reviewing;
mod runs;
mod state;
mod switcher;
mod unlocking;
mod worktree;

#[cfg(test)]
mod tests;

pub use around::Around;
pub use every_page::{EVERY, EveryRoot};
pub use known::{Judge, Known, Looks, Terraform};
pub use more::why_invalid;
pub use panel::{ROOTS, Roots, TypeIn};
pub use plan::{PLAN, Plans};
pub use reviewed::{Reviewed, ReviewedRoots};
pub use worktree::Preparing;
