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
//! How the Rust preview will find its own releases, which file each system
//! takes, and how a download is checked before it is used is docs/rust.md,
//! Updates. gh is not asked: the repository is public, and gh is no tool a
//! Linux or Windows machine has.

pub mod cask;
pub mod changelog;
pub mod release;
pub mod said;
pub mod version;
