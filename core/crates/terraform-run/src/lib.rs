//! What starts terraform. No other part of Overterm does, and here is all it is
//! ever started for.
//!
//! - **A command line isn't put together by whoever needs one.** There is a function
//!   for each ([`Terraform`]), and none that takes a flag: one that skips a question
//!   (`-auto-approve`), a lock or a part of a plan, or takes terraform to another
//!   folder, can't be written down. Addresses and files are looked at first ([`Ask`]).
//! - **What it is run for decides which variables it has** ([`environment`]). What only
//!   reads the configuration has no credential and no home that holds one, though
//!   `validate` starts the providers. What changes a command unseen
//!   (`TF_CLI_ARGS_apply`) or logs values (`TF_LOG`) reaches none.
//! - **An agent reads only a state that is a file of its checkout** ([`ContentsForAgent`]),
//!   without a credential, and gets less of it than a person.
//! - **A run ends**: by itself, or when nobody waits for it any more; one that only
//!   reads also at its time. It is asked with one interrupt, on which terraform gives its
//!   lock back and takes away what a test made. A long one has all the time it takes for
//!   that, unless a person cuts it off ([`Stopper`]), and what holds a lock goes on when
//!   the app quits. What it says is read to a bound.
//! - **One plan or init for a state at a time** ([`Waiting`]), whichever folder it is
//!   in, one init for a plugin cache, and one test for a folder. The state is free when
//!   terraform is gone, and its exit code alone says how it ended ([`Outcome`]).
//! - **Tests run where somebody has agreed to all that they reach** ([`Test`]), and those
//!   that reach nothing without a credential.
//! - **A lock is taken away only while it is the one that was named** ([`Held`]), and
//!   while no terraform of this user's may hold it. Its probe and `force-unlock` are the
//!   only two command lines that touch a lock or a state by themselves.
//! - **An error quotes no code.** Terraform's own summary and the line it names, and
//!   not the lines beside it: there the values stand.
//! - **In an isolated run nobody's terraform is looked for**, only one in the run's own
//!   home, or the one its settings name.
//!
//! What terraform says is read by `overterm-terraform`.

mod apply;
mod ask;
mod basis;
mod elsewhere;
mod ending;
pub mod environment;
mod find;
mod heard;
mod line;
mod log;
mod long;
mod plan_file;
mod report;
mod run;
mod scratch;
pub mod session;
mod show;
mod state;
mod test;
mod turns;
mod unlock;

pub use apply::{
    ApplyEnd, ApplyHow, ApplyNow, ApplyRun, Elsewhere, Finding, Moved, NotApplied, Now, Old,
    Progress, Ready, Row, State, Stop, Unsaid, Unsaved, Unseen, Yes,
};
pub use ask::{Ask, Patience, Scope, is_backends};
pub use basis::Part;
pub use elsewhere::{Typed, Wrote, writes_a_state};
pub use ending::{Ending, Holds, Stopper};
pub use find::{Asked, NotFound};
pub use heard::{Heard, Told};
pub use log::{By, Logged, Opened, Went, What};
pub use long::{Ended, Going, Init, Out, Outcome, Plan, Planned, Waiting, Work, no_init, no_test};
pub use plan_file::{PlanFile, SealedPlan};
pub use report::{Report, TestedRun, Wrong};
pub use run::{Error, Files, Refused, Runs, Terraform};
pub use show::NotShown;
pub use state::{Contents, ContentsForAgent};
pub use test::Test;
pub use turns::{Does, Who};
pub use unlock::{Held, Look, NotUnlocked};
