//! What the disk holds, with no interface.

pub mod checkout;
pub mod checkouts;
pub mod classify;
pub mod cleaner;
mod files;
pub mod filter;
pub mod git;
pub mod grew;
pub mod history;
pub mod kept;
#[cfg(test)]
mod made;
pub mod place;
pub mod question;
pub mod reclaim;
pub mod report;
pub mod review;
pub mod rules;
pub mod shared;
pub mod space;
pub mod system;
pub mod text;
pub mod tree;
pub mod treemap;
pub mod walk;
