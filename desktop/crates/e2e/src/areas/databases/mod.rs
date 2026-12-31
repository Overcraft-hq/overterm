//! Databases (issue-tracker #173, #174). A scenario is a file here, named below;
//! what the Swift scenarios asked is in docs/scenarios. `saved` is what they
//! set up and read alike.

mod saved;

crate::scenarios![page, sqlite, found, redis, storage, observability];
