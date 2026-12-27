//! Whether a plan may be applied, and what a person agrees to when it is.
//!
//! Terraform itself refuses a plan whose state has moved on, and nothing here repeats
//! that. What terraform wouldn't notice is looked at: that a plan holds less than it seems
//! to, that it starts from nothing where there should be a state, that it takes a state to
//! a newer Terraform.
//!
//! **A yes is to a [`Question`], word by word.** Whoever applies looks at everything again
//! after it, and where the question would be another by then, it is asked again.

use std::fmt;

use crate::drift::Drift;
use crate::marked::{Judged, Mark};
use crate::plan::{Action, Plan, ResourceChange};
use crate::said::escaped;
use crate::value::{Step, Value};
use crate::version::Version;

/// What a plan was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Change,
    Destroy,
    /// Only to look what changed outside Terraform. Applied, it writes the state.
    Drift,
}

/// A plan, and what it was asked for.
#[derive(Clone, Copy, Debug)]
pub struct Planned<'p> {
    pub plan: &'p Plan,
    pub purpose: Purpose,
    /// It was asked for some addresses alone. An older Terraform doesn't say so in the plan.
    pub is_of_some: bool,
    /// Its run warned that a provider was replaced (`dev_overrides`).
    pub has_overrides: bool,
}

impl Planned<'_> {
    /// Whether changes are missing from it.
    fn is_partial(&self) -> bool {
        self.is_of_some || !self.plan.is_complete
    }
}

/// Why a plan isn't applied, whatever a person says to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfit {
    PlanOnly,
    Errored,
    /// Terraform says so.
    NotApplicable,
    /// With `-target`, or with changes that wait, on production.
    Partial,
    /// Parts of it that Overterm doesn't read, by name.
    NotUnderstood(Vec<String>),
    /// A provider that no lock file checks.
    Overrides,
    NothingToAccept,
    /// It was to look only, and would do more.
    MoreThanDrift,
}

impl fmt::Display for Unfit {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(match self {
            Self::PlanOnly => "you have marked this root as one that is only planned",
            Self::Errored => "the plan ended with an error",
            Self::NotApplicable => "terraform says that this plan can't be applied",
            Self::Partial => {
                "it is a part of the changes only, and this counts as production: plan the whole root"
            }
            Self::NotUnderstood(parts) => {
                let parts: Vec<_> = parts.iter().map(|part| escaped(part)).collect();
                return write!(
                    out,
                    "Overterm doesn't read all of this plan ({}): apply it in a terminal",
                    parts.join(", ")
                );
            }
            Self::Overrides => {
                "a provider is replaced by one that no lock file checks (dev_overrides): apply it \
                 in a terminal"
            }
            Self::NothingToAccept => "nothing has changed outside Terraform",
            Self::MoreThanDrift => "it was to look only, and would change more than the state",
        })
    }
}

/// What makes a plan unfit, whoever asks.
pub fn unfit(planned: &Planned<'_>, mark: Mark) -> Option<Unfit> {
    let Planned { plan, purpose, .. } = *planned;
    if mark.is_writable == Some(false) {
        return Some(Unfit::PlanOnly);
    }
    if plan.has_errored {
        return Some(Unfit::Errored);
    }
    if !plan.not_understood.is_empty() {
        return Some(Unfit::NotUnderstood(plan.not_understood.clone()));
    }
    if planned.has_overrides {
        return Some(Unfit::Overrides);
    }
    if purpose == Purpose::Drift {
        match Drift::of(plan) {
            None => return Some(Unfit::MoreThanDrift),
            Some(drift) if !drift.can_be_accepted() => return Some(Unfit::NothingToAccept),
            Some(_) => {}
        }
    }
    if plan.is_applyable == Some(false) {
        return Some(Unfit::NotApplicable);
    }
    (planned.is_partial() && mark.is_production).then_some(Unfit::Partial)
}

/// Where a plan is applied.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    /// `envs/prod`, as a person calls it.
    pub root: &'a str,
    /// The folder of its checkout.
    pub checkout: &'a str,
    pub workspace: &'a str,
    /// `s3 acme-state/prod.tfstate`; `None` where the settings don't say.
    pub state: Option<&'a str>,
    pub judged: &'a Judged,
    /// Another worktree that has the state of this root, where this one has none.
    pub state_elsewhere: Option<&'a str>,
}

/// What a person reads before a plan is applied, and says yes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    /// Which root and state.
    pub scope: String,
    /// One below the other. What begins with two spaces belongs to the line above it.
    pub lines: Vec<String>,
    /// What they type: the root's name, on production, and where everything goes or is
    /// made.
    pub typed: Option<String>,
    /// A sentence to agree to by itself: nobody on an older Terraform can go on after it.
    pub moves: Option<String>,
    pub button: &'static str,
    pub is_production: bool,
    /// Something is gone after it, so Return isn't a yes.
    pub is_destructive: bool,
}

/// What stands in a question beside the plan.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// What the code runs or reaches, a sentence for each.
    pub risks: Vec<String>,
    /// Whose credentials it has, as far as variables say it.
    pub account: Option<String>,
    /// The line that is run.
    pub command: String,
    /// Of how it runs on this system.
    pub notes: Vec<String>,
}

/// So many addresses are named, of what goes and of what is risky.
const NAMED: usize = 50;

impl Question {
    pub fn of(planned: &Planned<'_>, place: &Place<'_>, beside: Beside) -> Self {
        let Planned { plan, purpose, .. } = *planned;
        let root = escaped(place.root);
        let everything = creates_everything(plan, purpose, place);
        let Mark { is_production, is_not_known, .. } = place.judged.mark();
        let is_typed = is_production || purpose == Purpose::Destroy || everything.is_some();

        let mut lines = vec![format!("In {}", escaped(place.checkout))];
        lines.extend(place.judged.words().map(sentence));
        match purpose {
            Purpose::Drift => {
                if let Some(drift) = Drift::of(plan) {
                    lines.push(format!("{drift}."));
                }
                lines.push("Only the state is written: nothing that is there changes.".to_owned());
            }
            Purpose::Change | Purpose::Destroy => {
                let counts = plan.counts();
                lines.push(format!("{}  {}", counts.sentence(), counts.bar()));
            }
        }
        if planned.is_partial() {
            lines.push("It is a part of the changes only: the others aren't made.".to_owned());
        }
        lines.extend(everything);
        let gone = gone(plan, purpose);
        named(&mut lines, "Destroyed, replaced, forgotten, invoked", &gone);
        named(&mut lines, "Changes that can be the worst, by their names", &risky(plan));
        named(&mut lines, "What the code does beside that", &beside.risks);
        lines.extend(beside.account.map(|account| format!("With {}", escaped(&account))));
        lines.push(beside.command);
        lines.extend(beside.notes);

        let state = place.state.map(|state| format!(" · {}", escaped(state)));
        let kind = match (is_production, is_not_known) {
            (_, true) => "MAY BE PRODUCTION · ",
            (true, _) => "PRODUCTION · ",
            _ => "",
        };
        let workspace = escaped(place.workspace);
        Self {
            title: match purpose {
                Purpose::Destroy => format!("Destroy everything in {root}?"),
                Purpose::Drift => format!("Accept what changed into the state of {root}?"),
                Purpose::Change if is_not_known => {
                    format!("Apply this plan to {root}, which may be production?")
                }
                Purpose::Change if is_production => {
                    format!("Apply this plan to production, {root}?")
                }
                Purpose::Change => format!("Apply this plan to {root}?"),
            },
            scope: format!("{kind}{root} · {workspace}{}", state.unwrap_or_default()),
            lines,
            typed: is_typed.then(|| typed(place.root, place.workspace)),
            moves: moves(plan, place.root),
            button: match purpose {
                Purpose::Destroy => "Destroy",
                Purpose::Drift => "Accept",
                Purpose::Change => "Apply",
            },
            is_production,
            is_destructive: purpose == Purpose::Destroy || !gone.is_empty(),
        }
    }
}

/// "Production: account 123456789012".
fn sentence(words: String) -> String {
    let (first, rest) = words.split_at(words.chars().next().map_or(0, char::len_utf8));
    format!("{}{rest}", first.to_uppercase())
}

/// `envs/prod`, or `envs/prod@eu` for another workspace than the default one.
pub fn typed(root: &str, workspace: &str) -> String {
    match workspace {
        crate::backend::DEFAULT => root.to_owned(),
        workspace => format!("{root}@{workspace}"),
    }
}

/// A plan from no state is one of a first time, or of the wrong workspace or folder.
fn creates_everything(plan: &Plan, purpose: Purpose, place: &Place<'_>) -> Option<String> {
    if plan.prior_state.is_some() || purpose == Purpose::Drift {
        return None;
    }
    let workspace = place.workspace;
    match place.state_elsewhere {
        Some(other) => Some(format!(
            "It creates everything: there is no state here, and {} has one. Look whether this is \
             the state you mean.",
            escaped(other)
        )),
        None if workspace != crate::backend::DEFAULT => Some(format!(
            "It creates everything: the workspace {} has no state. Look whether it is the one you \
             mean.",
            escaped(workspace)
        )),
        None => None,
    }
}

/// Terraform reads no state that a newer one has written.
fn moves(plan: &Plan, root: &str) -> Option<String> {
    let version = |text: &Option<String>| Version::parse(text.as_deref()?);
    let (made, before) = (
        version(&plan.terraform_version)?.minor(),
        version(&plan.prior_state.as_ref()?.terraform_version)?.minor(),
    );
    (made > before).then(|| {
        format!(
            "This takes the state of {} to Terraform {}.{}. Whoever has {}.{} can't plan it any \
             more.",
            escaped(root),
            made.0,
            made.1,
            before.0,
            before.1
        )
    })
}

fn gone(plan: &Plan, purpose: Purpose) -> Vec<String> {
    if purpose == Purpose::Drift {
        return Vec::new();
    }
    let gone = plan.changes.iter().filter(|change| change.action.is_risky());
    let gone =
        gone.map(|change| format!("{} ({})", escaped(&change.address), change.action.word()));
    let actions = plan.actions.iter().map(|one| format!("{} (action)", escaped(&one.address)));
    gone.chain(actions).collect()
}

/// Changes in place that nobody sees in a count: a protection that goes, an address that
/// is open to all. By their names alone, so it is a hint.
fn risky(plan: &Plan) -> Vec<String> {
    let updates = plan.changes.iter().filter(|change| change.action == Action::Update);
    let said = |change: &ResourceChange| {
        let why = why_risky(change);
        (!why.is_empty()).then(|| format!("{}: {}", escaped(&change.address), why.join(", ")))
    };
    updates.filter_map(said).collect()
}

fn why_risky(change: &ResourceChange) -> Vec<&'static str> {
    const NAMES: [&str; 6] = [
        "cidr_blocks",
        "deletion_protection",
        "force_destroy",
        "ingress",
        "prevent_destroy",
        "skip_final_snapshot",
    ];
    let names = || {
        change.changed.iter().flat_map(|path| &path.0).filter_map(|step| match step {
            Step::Name(name) => Some(name.to_ascii_lowercase()),
            Step::Place(_) => None,
        })
    };
    let mut why: Vec<&str> =
        NAMES.into_iter().filter(|risky| names().any(|name| name == *risky)).collect();
    if names().any(|name| name.contains("policy")) {
        why.push("policy");
    }
    let is_reach = names().any(|name| name.contains("cidr") || name.contains("ingress"));
    if is_reach && change.after.as_ref().is_some_and(is_open) {
        why.push("open to everybody");
    }
    why
}

/// Whether every address of the internet stands in it.
fn is_open(value: &Value) -> bool {
    match value {
        Value::Text(text) => matches!(&**text, "0.0.0.0/0" | "::/0"),
        Value::List(items) => items.iter().any(is_open),
        Value::Object(fields) => fields.iter().any(|(_, value)| is_open(value)),
        _ => false,
    }
}

fn named(lines: &mut Vec<String>, what: &str, all: &[String]) {
    if all.is_empty() {
        return;
    }
    lines.push(format!("{what} ({}):", all.len()));
    lines.extend(all.iter().take(NAMED).map(|one| format!("  {one}")));
    if let more @ 1.. = all.len().saturating_sub(NAMED) {
        lines.push(format!("  and {more} more"));
    }
}
