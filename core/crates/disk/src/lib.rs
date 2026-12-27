//! What the disk holds, with no interface.

pub mod agents;
pub mod caches;
pub mod census;
pub mod checkout;
pub mod checkouts;
pub mod classify;
pub mod clean_up;
pub mod cleaner;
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
