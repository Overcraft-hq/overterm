//! What the person's `gh` answers, read as the Swift app reads it
//! (`PullRequestSummary`, `CheckSummary`, `Check`, `PullRequestDetail`,
//! `ReviewThread`, `CIFailure`, `CILog`, `GitHub.message`; the inbox across
//! repositories, `PullRequestInbox`), and `gh` itself,
//! run ([`program`]). The login stays gh's: Overterm asks GitHub nothing of
//! its own. `Tests/Answers/github` holds every reader to Swift's answers
//! (docs/rust-answers.md), and a garbled answer only ever reads as less.

pub mod ci;
pub mod inbox;
mod json;
pub mod program;
pub mod pull_request;

pub use json::{DecodeError, date};
