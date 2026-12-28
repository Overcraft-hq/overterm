//! What the disk holds, with no interface: what a folder is and whose, what
//! removing it frees, what may go and what is asked first.
//!
//! - [`walk`]: the one walk under every figure; [`tree`], what it finds, and
//!   [`shared`], what of that something else holds too.
//! - [`classify`]: a checkout's folders by [`rules`], and by [`git`], which has
//!   the last word. [`report`]: its size by class.
//! - One of each for the app, and none of them does anything while nobody
//!   looks: [`census::Census`] reads folders, [`meter::Meter`] the tools'
//!   [`caches`] and what [`agents`] keep, [`guard::Guard`] the [`space`] left.
//! - What the screen shows: [`checkout`] and [`checkouts`] with their
//!   [`filter`], a folder's [`rows`] and [`treemap`], what [`grew`]. A feature's
//!   own rows come through [`sources`], as the [`simulators`]' do; [`snapshots`]
//!   are Time Machine's. [`history`] and [`kept`]: what is written down of it.
//! - [`cleaner::Cleaner`] is the one way that anything is moved or deleted. It
//!   holds everything to [`reclaim`]'s rules, by where it really is ([`place`]),
//!   and takes the person's answer to a [`question`]: about a checkout's folders
//!   ([`review`]) or several caches ([`plan`]). [`clean_up`]: what Clean Up
//!   Merged says of a worktree that stays.
//! - [`clone`]: a checkout's dependencies in a new worktree, for no room at all.
//! - [`tools`]: what agents may ask, and may ask for.
//! - [`system`]: what is asked of the computer.
//!
//! What can't be read is said to be so and never counted as nothing. A figure
//! that is less than all is "at least", and what goes frees no more than is
//! known.

pub mod agents;
pub mod caches;
pub mod census;
pub mod checkout;
pub mod checkouts;
pub mod classify;
pub mod clean_up;
pub mod cleaner;
pub mod clone;
mod files;
pub mod filter;
pub mod git;
pub mod grew;
pub mod guard;
pub mod history;
pub mod kept;
#[cfg(test)]
mod made;
pub mod meter;
pub mod place;
pub mod plan;
pub mod question;
pub mod reclaim;
pub mod report;
pub mod review;
pub mod rows;
pub mod rules;
pub mod shared;
pub mod simulators;
pub mod snapshots;
pub mod sources;
pub mod space;
pub mod system;
pub mod text;
pub mod tools;
pub mod tree;
pub mod treemap;
pub mod walk;
