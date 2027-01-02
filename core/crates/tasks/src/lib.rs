//! What New Task began, one task a worktree: what the agent was asked, the branch, the
//! agent and its conversation, the pull request. It outlives the task's tab.
//!
//! - [`task`]: one task, as the file has it. What this version can't read in it is
//!   written again as it was.
//! - [`tasks`]: all of them, in one file in the support folder, never in a repository.
//! - [`board`]: a row for each worktree, by what it needs.
//! - [`setup`], [`copy`], [`ports`], [`presets`]: what a new one begins with.
//! - [`compare`]: one given to several agents, and one of them kept.
//! - [`finish`], [`leftovers`]: one wound down, step by step, with what it would leave.
//! - [`archive`]: a task put away, its branch kept, and taken up again.
//! - [`removing`]: a worktree taken away for good, with what is lost by it said before.
//!
//! - [`fields`], [`making`]: what is said of a new one while it is typed, and its worktree
//!   made, by the person's git.
//! - [`proposal`]: one that an agent proposes, which only the person starts.
//! - [`words`]: when what it is to do goes to its agent.
//!
//! Nothing here asks a server or an agent: what is known is noted as
//! it is learnt.

pub mod archive;
pub mod board;
pub mod compare;
pub mod copy;
pub mod fields;
mod file;
pub mod finish;
pub mod leftovers;
pub mod making;
pub mod ports;
pub mod presets;
pub mod proposal;
pub mod removing;
pub mod setup;
pub mod task;
pub mod tasks;
pub mod words;

pub use task::{Archived, Proposer, PullRequest, PullRequestState, Task};
pub use tasks::Tasks;
