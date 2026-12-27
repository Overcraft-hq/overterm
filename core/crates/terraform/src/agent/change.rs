//! One resource of a plan, and two plans side by side, as an agent reads them.

use std::collections::BTreeSet;

use super::{ForAgent, LONG, MASKED, risk};
use crate::compare::{Comparison, Difference};
use crate::plan::{Action, Import, OutputChange, Plan, ResourceChange};
use crate::said::{SHORT, cut, escaped};
use crate::value::{Path, Value};

/// What becomes of the resource at `address`, by its attributes, and who reads it. `None`
/// where the plan has none: [`near`] may help.
pub fn change(plan: &ForAgent<Plan>, address: &str) -> Option<String> {
    const MOST: usize = 200;
    let change = plan.changes.iter().chain(&plan.drift).find(|change| change.address == address)?;
    let head = match change.action {
        action if action.is_risky() => risk(change, plan),
        Action::None => format!("{} stays as it is", escaped(&change.address)),
        action => {
            let reason = change.reason.as_deref().map(|it| format!(" — {}", escaped(it)));
            let sign = if action == Action::Create { '+' } else { '~' };
            format!("{sign} {}  {}{}", escaped(address), action.word(), reason.unwrap_or_default())
        }
    };
    let mut out = vec![head];
    if !plan.changes.iter().any(|one| std::ptr::eq(one, change)) {
        out.push("Changed outside Terraform (drift).".into());
    }
    if let Some(from) = change.previous_address.as_ref().filter(|_| change.is_move()) {
        out.push(format!("Moved from {}.", escaped(from)));
    }
    if let Some(import) = &change.import {
        let from = match import {
            Import::Id(id) => cut(&escaped(id), SHORT).into_owned(),
            Import::Identity => "its identity".into(),
            Import::Later => "an ID known after apply".into(),
        };
        out.push(format!("Imported by {from}."));
    }
    out.push(format!("Provider: {}", escaped(&change.provider)));
    let forces = |path: &Path| change.replace_paths.iter().any(|one| path.0.starts_with(&one.0));
    for path in change.changed.iter().take(MOST) {
        let (before, after) = (at(change.before.as_ref(), path), at(change.after.as_ref(), path));
        let forces = if forces(path) { "   forces replacement" } else { "" };
        out.push(format!("  {path}: {} → {}{forces}", said(before), said(after)));
    }
    let more = change.changed.len().saturating_sub(MOST);
    if more > 0 || change.more_changed {
        out.push("  … and more that isn't listed".into());
    }
    out.push(read_by(change, plan));
    out.push(MASKED.into());
    Some(out.join("\n"))
}

/// Addresses of the plan that look like `address`.
pub fn near<'p>(
    addresses: impl IntoIterator<Item = &'p str>,
    address: &str,
) -> impl Iterator<Item = &'p str> {
    let is_near =
        move |one: &&str| !address.is_empty() && (one.contains(address) || address.contains(*one));
    addresses.into_iter().filter(is_near).take(8)
}

/// What `path` leads to. Of something sensitive nobody knows what is in it.
fn at<'v>(value: Option<&'v Value>, path: &Path) -> Option<&'v Value> {
    use crate::value::Step;
    path.0.iter().try_fold(value?, |value, step| match (value, step) {
        (Value::Sensitive | Value::Unknown, _) => Some(value),
        (_, Step::Name(name)) => value.field(name),
        (Value::List(items), Step::Place(place)) => items.get(*place),
        _ => None,
    })
}

fn said(value: Option<&Value>) -> String {
    value.map_or_else(|| "(none)".into(), |value| value.said(SHORT))
}

/// Who names it in the code of its own module: what goes through a module's output isn't
/// followed.
fn read_by(change: &ResourceChange, plan: &Plan) -> String {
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
    let readers: BTreeSet<String> =
        blocks.chain(outputs.map(|(name, _)| format!("output {}", escaped(name)))).collect();
    match readers.len() {
        0 => "Read by nothing in its module's code.".into(),
        _ => {
            let readers = readers.into_iter().collect::<Vec<_>>().join(", ");
            format!("Read in its module's code by: {}", cut(&readers, LONG))
        }
    }
}

/// What the plan called `newer` does that the one called `older` didn't.
pub fn comparison(
    older: (&str, &ForAgent<Plan>),
    newer: (&str, &ForAgent<Plan>),
    most_lines: usize,
) -> String {
    const VALUES: usize = 12;
    let comparison = Comparison::of(older.1, newer.1);
    let head = format!("{} → {}: {}.", escaped(older.0), escaped(newer.0), comparison.said());
    let word = |action: Option<Action>| action.map_or("—", Action::word);
    let resources = comparison.resources.iter().map(|one| {
        let riskier = if one.is_riskier() { " (riskier)" } else { "" };
        let (before, now) = (word(one.before), word(one.now));
        let what = match one.what {
            Difference::New => "new",
            Difference::Gone => "gone",
            Difference::Action => "another action",
            Difference::Values => "other values",
        };
        let mut lines =
            vec![format!("{what}: {}  {before} → {now}{riskier}", escaped(&one.address))];
        let values = one.values.iter().take(VALUES);
        lines.extend(values.map(|(path, before, now)| {
            let path = if path.0.is_empty() { "(all of it)".into() } else { path.to_string() };
            format!("    {path}: {} → {}", said(before.as_ref()), said(now.as_ref()))
        }));
        if one.values.len() > VALUES || one.has_more {
            lines.push("    … and more values".into());
        }
        if one.what == Difference::Values && one.values.is_empty() {
            lines.push("    what changes in it is another".into());
        }
        if !one.not_compared.is_empty() {
            let paths: Vec<_> = one.not_compared.iter().take(8).map(Path::to_string).collect();
            lines.push(format!("    sensitive in both, not compared: {}", paths.join(", ")));
        }
        lines
    });
    let mut lines = super::Lines { out: vec![head], room: most_lines };
    lines.section("Resources:", resources.collect());
    let output =
        |output: &Option<OutputChange>| output.as_ref().map_or_else(|| "—".into(), super::output);
    let outputs = comparison.outputs.iter();
    let outputs =
        outputs.map(|one| vec![format!("{} → {}", output(&one.before), output(&one.now))]);
    lines.section("Outputs:", outputs.collect());
    lines.out.push(MASKED.into());
    lines.out.join("\n")
}
