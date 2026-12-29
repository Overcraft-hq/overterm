//! Is there a newer Overterm, and what is said of it — Swift's
//! `UpdateChecker` and `Changelog` (`Sources/Overterm/Settings/Updates.swift`),
//! the parts that are rules and words, held to its answers
//! (`Tests/Answers/updates`, docs/rust-answers.md).
//!
//! - [`version`]: two versions compared, as numbers, and — where the Swift
//!   app has no word for it — a preview's pre-release after them.
//! - [`release`]: the latest release's JSON read, its DMG's SHA-256 found.
//! - [`said`]: what a download's check says, and what a newer bundle under
//!   the running app is called.
//! - [`changelog`]: a version's entry, the entries an update skipped, and when
//!   the "What's new" chip is due.
//! - [`cask`]: whether the running app is the one a Homebrew cask manages.
//!
//! And the preview's own way, which the Swift app has no part of
//! (docs/rust.md, Updates):
//!
//! - [`channel`]: its releases, apart from the Swift app's.
//! - [`target`]: which of a release's files this computer takes.
//! - [`verify`]: the release's signed sums, and a file held to them.
//! - [`fetch`]: GitHub asked over `overterm-net`, a file downloaded beside
//!   where it goes and named only once it is checked.
//! - [`offer`]: from the list to a checked file.
//! - [`install`]: what each system does with it.
//!
//! gh is not asked: the repository is public, and gh is no tool a Linux or
//! Windows machine has.

pub mod cask;
pub mod changelog;
pub mod channel;
pub mod fetch;
pub mod install;
pub mod offer;
pub mod release;
pub mod said;
pub mod state;
pub mod target;
pub mod verify;
pub mod version;
