//! Databases (issue-tracker #173, #174). A scenario is a file here, named below;
//! what the Swift scenarios asked is in docs/scenarios. `saved` is what they
//! set up and read alike.

mod agent;
mod saved;

crate::scenarios![
    page,
    sqlite,
    found,
    redis,
    storage,
    observability,
    database,
    database_agents,
    database_console,
    database_schema
];
