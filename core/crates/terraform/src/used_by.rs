//! Who uses what a plan takes away: in the code of its module, in the state, and in the
//! checkout's other roots. Names alone, each to be shown as it is.

use std::collections::BTreeSet;

use crate::backend::DEFAULT;
use crate::disk::{Checkout, Root};
use crate::plan::{Plan, ResourceChange};
use crate::said::escaped;
use crate::state::State;

/// Who names it in the code of its own module, outputs behind the rest: `acme_host.web`,
/// `output url`. What goes through a module's output isn't followed.
pub fn in_code(plan: &Plan, change: &ResourceChange) -> Vec<String> {
    let data = if change.is_data { "data." } else { "" };
    let own = format!("{data}{}.{}", change.kind, change.name);
    let module = change.block.strip_suffix(&own).unwrap_or_default();
    let is_it = |read: &String| {
        read.strip_prefix(&own).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
    };
    let blocks = plan.references.iter().filter(|(block, reads)| {
        let is_beside = block.strip_prefix(module).is_some_and(|rest| !rest.starts_with("module."));
        is_beside && **block != change.block && reads.values().flatten().any(is_it)
    });
    let outputs = plan
        .output_references
        .iter()
        .filter(|(_, reads)| module.is_empty() && reads.iter().any(is_it));
    let blocks = blocks.map(|(block, _)| escaped(block).into_owned());
    let outputs = outputs.map(|(name, _)| format!("output {}", escaped(name)));
    blocks.collect::<BTreeSet<_>>().into_iter().chain(outputs).collect()
}

/// What depends on it in `state`, other than itself.
pub fn in_state(state: &State, change: &ResourceChange) -> Vec<String> {
    let depends = state.resources.iter().filter(|one| one.depends_on.contains(&change.block));
    let named: BTreeSet<_> = depends.map(|one| escaped(&one.address).into_owned()).collect();
    named.into_iter().collect()
}

/// Which of `others` in the checkout read the state of `root`, which is at `path`, as far as
/// they say it in their text. Each is read for it: not where a window is drawn.
pub fn in_roots<'r>(
    checkout: &Checkout,
    (path, root): (&str, &Root),
    others: impl IntoIterator<Item = &'r str>,
) -> Vec<String> {
    let own = root.backend().zip(root.workspace.name());
    let own = own
        .and_then(|(backend, workspace)| backend.identity(workspace, &checkout.top().join(path)));
    let Some(own) = own else { return Vec::new() };
    let reads = others.into_iter().filter(|other| *other != path).filter(|other| {
        let folder = checkout.top().join(other);
        let states = checkout.root(other).map(|root| root.config.remote_states);
        states.into_iter().flatten().any(|state| {
            let workspace = state.workspace.as_deref().unwrap_or(DEFAULT);
            state.backend.and_then(|it| it.identity(workspace, &folder)).as_ref() == Some(&own)
        })
    });
    reads.map(str::to_owned).collect()
}
