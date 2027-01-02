//! What an agent is given of a plan and a state: less than a person sees, and as
//! text.
//!
//! Every text here takes a [`ForAgent`], which only masking once more makes, so
//! none can be written from what a person sees.

mod brief;
mod change;
mod summary;

use std::collections::BTreeMap;
use std::ops::Deref;

pub use brief::{Doing, Failure, Fate, failure};
pub use change::{change, comparison, near};
pub use summary::{Titled, summary};

use crate::names;
use crate::plan::{Action, Import, OutputChange, Plan, ResourceChange, folded};
use crate::said::{SHORT, cut, escaped};
use crate::state::{Resource, State, grouped};
use crate::value::{Path, Value};

/// A plan or a state as an agent may read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForAgent<T>(T);

impl<T> Deref for ForAgent<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl Plan {
    pub fn for_agent(&self) -> ForAgent<Plan> {
        ForAgent(self.without(names::is_secret_to_agents))
    }
}

impl State {
    pub fn for_agent(&self) -> ForAgent<State> {
        ForAgent(self.without(names::is_secret_to_agents))
    }
}

const MASKED: &str = "Masked by Terraform's sensitive marks and Overterm's rules: a value marked \
                      sensitive is never shown.";

/// How long a line with several things in it is.
const LONG: usize = 600;

/// What a plan is said to be of.
#[derive(Debug, Clone, Default)]
pub struct Of<'a> {
    pub root: &'a str,
    /// The file it was read from, where an agent named one.
    pub file: Option<&'a str>,
    /// Why something is replaced or destroyed, by its address.
    pub causes: BTreeMap<&'a str, &'a str>,
}

/// How many lines are written of what changes; the rest is counted.
pub const MOST_LINES: usize = 400;

/// Lines under their titles, as many as there is room for.
struct Lines {
    out: Vec<String>,
    room: usize,
}

impl Lines {
    /// `title`, then the lines, those of one thing together; what there is no
    /// room for is counted.
    fn section(&mut self, title: &str, things: Vec<Vec<String>>) {
        if things.is_empty() {
            return;
        }
        self.out.push(String::new());
        self.out.push(title.into());
        let all = things.len();
        let mut said = 0;
        for lines in things {
            if lines.len() > self.room {
                self.room = 0;
                break;
            }
            self.room -= lines.len();
            self.out.extend(lines);
            said += 1;
        }
        if said < all {
            self.out.push(format!("… {} more left out", all - said));
        }
    }
}

/// The plan: how many of what, then what is destroyed, replaced or forgotten and
/// what forces it, and everything else by its address and the paths that change.
pub fn plan(plan: &ForAgent<Plan>, of: &Of, most_lines: usize) -> String {
    let counts = plan.counts();
    let mut head = format!("Plan of {}", escaped(of.root));
    if let Some(file) = of.file {
        head.push_str(&format!(" ({})", escaped(file)));
    }
    if let Some(version) = &plan.terraform_version {
        head.push_str(&format!(", made by Terraform {}", escaped(version)));
    }
    if let Some(timestamp) = &plan.timestamp {
        head.push_str(&format!(" at {}", escaped(timestamp)));
    }
    let mut out = vec![head + ".", format!("{}   {}", counts.bar(), counts.sentence())];
    if plan.has_errored {
        out.push("The plan errored: it can't be applied.".into());
    }
    if !plan.is_complete {
        out.push("Partial: not every change is in it (-target, or deferred changes).".into());
    }
    if plan.prior_state.is_none() {
        out.push("No prior state: everything in it is created anew.".into());
    }
    if !plan.not_understood.is_empty() {
        let parts = escaped(&plan.not_understood.join(", ")).into_owned();
        out.push(format!("Partly understood: Overterm doesn't read {parts} — left out."));
    }
    let mut lines = Lines { out, room: most_lines };

    let mut risky: Vec<&ResourceChange> =
        plan.changes.iter().filter(|change| change.action.is_risky()).collect();
    risky.sort_by_key(|change| match change.action {
        Action::Unknown => 0,
        Action::Delete => 2,
        Action::Forget => 3,
        _ => 1,
    });
    let mut things: Vec<Vec<String>> = Vec::new();
    for change in risky {
        let mut said = vec![risk(change, plan)];
        if let Some(cause) = of.causes.get(&*change.address).filter(|cause| !cause.is_empty()) {
            said.push(format!("    why: {}", cut(&escaped(cause), LONG)));
        }
        things.push(said);
    }
    things.extend(plan.actions.iter().map(|action| {
        let mut line = format!("⚡ {} ({})", escaped(&action.address), escaped(&action.kind));
        if let Some(trigger) = &action.trigger {
            line.push_str(&format!(" — {}", escaped(trigger)));
        }
        if let Some(config) = &action.config {
            line.push_str(&format!("; config {}", config.said(SHORT)));
        }
        vec![line]
    }));
    lines.section("Destroys, replaces and forgets first:", things);

    let grown = |change: &&ResourceChange| matches!(change.action, Action::Create | Action::Update);
    let updates = folded(plan.changes.iter().filter(grown)).into_iter().map(|group| {
        let first = group[0];
        let sign = if first.action == Action::Create { '+' } else { '~' };
        let mut line = format!("{sign} {}", escaped(&first.address));
        if group.len() > 1 {
            let all: Vec<&str> = group.iter().map(|change| &*change.address).collect();
            line.push_str(&format!(" ×{} ({})", group.len(), escaped(&all.join(", "))));
        }
        if first.action == Action::Update {
            // Before the addresses are cut, so what changes is always said.
            line = cut(&line, LONG).into_owned() + &paths(first);
        }
        vec![cut(&line, 2 * LONG).into_owned()]
    });
    lines.section("Creates and updates:", updates.collect());

    let moves = plan.changes.iter().filter(|change| change.is_move()).map(|change| {
        let from = change.previous_address.as_deref().unwrap_or("?");
        vec![format!("→ {} ← {}", escaped(&change.address), escaped(from))]
    });
    lines.section("Moved:", moves.collect());

    let imports = plan.changes.iter().filter_map(|change| {
        let from = match change.import.as_ref()? {
            Import::Id(id) => cut(&escaped(id), SHORT).into_owned(),
            Import::Identity => "by its identity".into(),
            Import::Later => "known after apply".into(),
        };
        Some(vec![format!("⇣ {} ← {from}", escaped(&change.address))])
    });
    lines.section("Imported:", imports.collect());

    let drift = plan.drift.iter().map(|change| {
        vec![format!("⚠ {} {}{}", escaped(&change.address), change.action.word(), paths(change))]
    });
    lines.section("Changed outside Terraform (drift):", drift.collect());

    let mut out = lines.out;
    if counts.reads > 0 {
        out.push(format!("Data sources read during apply: {}.", counts.reads));
    }
    if !plan.outputs.is_empty() {
        let all: Vec<String> = plan.outputs.iter().map(output).collect();
        out.push(String::new());
        out.push(format!("Outputs: {}", all.join("; ")));
    }
    if !plan.variables.is_empty() {
        let all = plan.variables.iter().map(|variable| {
            let sensitive = if variable.is_sensitive { " (sensitive)" } else { "" };
            let ephemeral = if variable.is_ephemeral { " (ephemeral)" } else { "" };
            format!("{}{sensitive}{ephemeral}", escaped(&variable.name))
        });
        out.push(format!("Variables (names only): {}", all.collect::<Vec<_>>().join(", ")));
    }
    let failing = plan.checks.iter().filter(|check| check.status != "pass");
    let failing: Vec<String> = failing
        .map(|check| format!("{} {}", escaped(&check.address), escaped(&check.status)))
        .collect();
    match (plan.checks.len(), failing.is_empty()) {
        (0, _) => {}
        (all, true) => out.push(format!("Checks: {all} pass.")),
        (_, false) => out.push(format!("Checks not passing: {}", failing.join(", "))),
    }
    out.extend([String::new(), MASKED.into()]);
    out.join("\n")
}

/// ` — tags.a, size`, the first few.
fn paths(change: &ResourceChange) -> String {
    const FIRST: usize = 12;
    let first: Vec<String> = change.changed.iter().take(FIRST).map(Path::to_string).collect();
    match (first.is_empty(), change.changed.len() > FIRST || change.more_changed) {
        (true, _) => String::new(),
        (_, is_more) => {
            format!(" — {}{}", cut(&first.join(", "), LONG), if is_more { ", …" } else { "" })
        }
    }
}

/// What is destroyed, replaced or forgotten, and what forces it.
fn risk(change: &ResourceChange, plan: &Plan) -> String {
    let (sign, what) = match change.action {
        Action::DeleteThenCreate => ('±', "replace (delete, then create)"),
        Action::CreateThenDelete => ('±', "replace (create, then delete)"),
        Action::CreateThenForget | Action::ForgetThenCreate => {
            ('±', "replaced, the old one left behind: kept in the cloud, out of state")
        }
        Action::Forget => ('⊘', "forget: kept in the cloud, out of state"),
        Action::Unknown => ('?', "an action Overterm doesn't know: it may destroy it"),
        _ => ('-', "delete"),
    };
    let mut line = format!("{sign} {}", escaped(&change.address));
    if let Some(key) = &change.deposed {
        line.push_str(&format!(" (deposed object {}, left by a replacement)", escaped(key)));
    }
    line.push_str(&format!("  {what}"));
    if let Some(reason) = &change.reason {
        line.push_str(&format!(" — {}", escaped(reason)));
    }
    let forced = change.replace_paths.iter().take(4).map(|path| {
        let attributes = plan.references.get(&change.block);
        let read = path.attribute().and_then(|attribute| attributes?.get(attribute));
        let mut chain = vec![path.to_string()];
        chain.extend(read.into_iter().flatten().take(3).map(|read| escaped(read).into_owned()));
        chain.join(" ← ")
    });
    let forced: Vec<String> = forced.collect();
    if !forced.is_empty() {
        line.push_str(&format!("; forced by {}", forced.join("; ")));
    }
    cut(&line, LONG).into_owned()
}

fn output(output: &OutputChange) -> String {
    let head = format!("{} {}", escaped(&output.name), output.action.word());
    match (&output.after, output.is_sensitive) {
        (_, true) => head + " (sensitive)",
        (Some(value), _) => format!("{head} = {}", value.said(SHORT)),
        (None, _) => head,
    }
}

/// The addresses in a state, by their modules.
pub fn addresses<'a>(
    root: &str,
    addresses: impl IntoIterator<Item = &'a str>,
    most_lines: usize,
) -> String {
    let addresses: Vec<&str> = addresses.into_iter().collect();
    let all = addresses.len();
    let head = format!("State of {}: {all} resource{}.", escaped(root), plural(all));
    let mut lines = Lines { out: vec![head], room: most_lines };
    for group in grouped(addresses, "") {
        let title = format!("{}:", escaped(group.module.unwrap_or("root module")));
        let line = |address: &&str| vec![format!("  {}", escaped(address))];
        lines.section(&title, group.addresses.iter().map(line).collect());
    }
    lines.out.join("\n")
}

/// The object at `address` with its attributes; `None` where there is none.
pub fn resource(state: &ForAgent<State>, address: &str, root: &str) -> Option<String> {
    const MOST: usize = 400;
    let resource: &Resource = state.resource(address)?;
    let mut out = vec![format!(
        "{} in {} ({}{}, {})",
        escaped(&resource.address),
        escaped(root),
        if resource.is_data { "data source, " } else { "" },
        escaped(&resource.kind),
        escaped(&resource.provider)
    )];
    if resource.is_tainted {
        out.push("Tainted: the next apply replaces it.".into());
    }
    if let Some(key) = &resource.deposed {
        out.push(format!(
            "Deposed object {}: left by a create-before-destroy; the next apply deletes it.",
            escaped(key)
        ));
    }
    let attributes = resource.attributes();
    if attributes.is_empty() {
        out.push("No attributes in the state.".into());
    }
    out.extend(attributes.iter().take(MOST).map(|(name, value)| format!("  {name} = {value}")));
    if attributes.len() > MOST {
        out.push(format!("  … {} more", attributes.len() - MOST));
    }
    if !resource.depends_on.is_empty() {
        let all = resource.depends_on.join(", ");
        out.push(format!("Depends on: {}", cut(&escaped(&all), 2 * LONG)));
    }
    out.push(MASKED.into());
    Some(out.join("\n"))
}

/// The outputs, each with its type, and its value where it isn't sensitive.
pub fn outputs(state: &ForAgent<State>, root: &str) -> String {
    const MOST: usize = 500;
    let outputs = &state.outputs;
    if outputs.is_empty() {
        return format!("{} has no outputs in its state.", escaped(root));
    }
    let mut out = vec![format!("Outputs of {} ({}):", escaped(root), outputs.len())];
    out.extend(outputs.iter().take(MOST).map(|output| {
        let head = format!("  {} ({})", escaped(&output.name), escaped(&output.kind));
        match output.value.as_ref().filter(|value| **value != Value::Sensitive) {
            Some(value) => format!("{head} = {}", value.said(SHORT)),
            None => format!("{head}: sensitive — never shown"),
        }
    }));
    if outputs.len() > MOST {
        out.push(format!("  … {} more", outputs.len() - MOST));
    }
    out.push("A sensitive output's value is never given, and no tool reads one.".into());
    out.join("\n")
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}
