//! One name for one thing in every tool. The groups of tools grew names of
//! their own: a text to look for is Docker's `contains`, Kubernetes' `grep` and
//! `filter`. An agent that learnt one is understood by all of them. A tool keeps
//! its own name, in its schema and its code.

use serde_json::{Map, Value};

/// Names that mean the same.
const GROUPS: [&[&str]; 4] = [
    &["contains", "grep", "filter"],
    &["limit", "tail"],
    &["max_chars", "max_body_chars", "max_bytes"],
    &["sql", "statement"],
];

/// What the server's introduction says of them.
pub(crate) const SAID: &str = "Argument names are shared across these tools: one that takes contains, grep or filter takes any of the three; limit or tail, either; max_chars, max_body_chars or max_bytes, any; db_query's sql is also statement.";

/// `arguments` with another name of a group read as the one that the tool takes,
/// by its schema's `properties`. The tool's own wins where both are given; a
/// group of which it takes two names, or none, is left alone.
pub(crate) fn read(
    mut arguments: Map<String, Value>,
    takes: impl Fn(&str) -> bool,
) -> Map<String, Value> {
    for group in GROUPS {
        let mut own = group.iter().filter(|name| takes(name));
        let (Some(own), None) = (own.next(), own.next()) else { continue };
        for alias in group.iter().filter(|name| *name != own) {
            if let Some(value) = arguments.remove(*alias)
                && !arguments.contains_key(*own)
            {
                arguments.insert((*own).to_owned(), value);
            }
        }
    }
    arguments
}
