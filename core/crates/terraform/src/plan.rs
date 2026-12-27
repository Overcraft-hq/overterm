//! A plan: `terraform show -json` of a plan's file.
//!
//! What is read of it is what `wire` names. Of a value that is never shown, a
//! variable's, one in the state before, only what is marked sensitive is taken,
//! to be found where it stands unmarked.

mod wire;

use std::collections::BTreeMap;

use crate::hidden::Hidden;
pub use crate::read::Error;
use crate::read::Reader;
use crate::value::{Path, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub terraform_version: Option<String>,
    /// When it was made, as Terraform writes it.
    pub timestamp: Option<String>,
    /// Whether applying it would do something; an older Terraform doesn't say.
    pub is_applyable: Option<bool>,
    /// Whether every change is in it: not with `-target`, nor where some wait.
    pub is_complete: bool,
    pub has_errored: bool,
    pub changes: Vec<ResourceChange>,
    /// What changed outside Terraform.
    pub drift: Vec<ResourceChange>,
    pub outputs: Vec<OutputChange>,
    pub variables: Vec<Variable>,
    pub actions: Vec<ActionInvocation>,
    pub checks: Vec<Check>,
    /// The state it was made from; `None` where there was none.
    pub prior_state: Option<PriorState>,
    /// What each attribute reads, by the resource's address in the
    /// configuration and the attribute's name.
    pub references: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// What each output of the root reads.
    pub output_references: BTreeMap<String, Vec<String>>,
    /// The parts of it that this doesn't know or can't read. What they say isn't
    /// shown anywhere else.
    pub not_understood: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorState {
    pub terraform_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceChange {
    pub address: String,
    /// The address without the keys of its instances, as `references` has it.
    pub block: String,
    pub previous_address: Option<String>,
    /// `None` in the root module.
    pub module: Option<String>,
    pub is_data: bool,
    pub kind: String,
    pub name: String,
    /// Its instance's key, a text in quotes.
    pub index: Option<String>,
    pub provider: String,
    /// The key of an object that a replacement left behind.
    pub deposed: Option<String>,
    pub action: Action,
    /// Why, by Terraform's word for it.
    pub reason: Option<String>,
    /// What can't be changed in place.
    pub replace_paths: Vec<Path>,
    pub import: Option<Import>,
    /// `None` where there is none, and for what stays as it is.
    pub before: Option<Value>,
    pub after: Option<Value>,
    /// What differs, by its path alone.
    pub changed: Vec<Path>,
    /// More differs than `changed` names.
    pub more_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    /// It stays; its address may be new, or it is imported.
    None,
    Create,
    Read,
    Update,
    DeleteThenCreate,
    CreateThenDelete,
    /// Replaced, and the old one is left where it is, out of the state.
    CreateThenForget,
    ForgetThenCreate,
    Delete,
    /// Kept where it is, and out of the state.
    Forget,
    /// None that this knows: it may do anything.
    Unknown,
}

impl Action {
    fn of(words: &[String]) -> Self {
        let words: Vec<&str> = words.iter().map(|word| &**word).collect();
        match *words {
            ["no-op"] => Self::None,
            ["create"] => Self::Create,
            ["read"] => Self::Read,
            ["update"] => Self::Update,
            ["delete", "create"] => Self::DeleteThenCreate,
            ["create", "delete"] => Self::CreateThenDelete,
            ["create", "forget"] => Self::CreateThenForget,
            ["forget", "create"] => Self::ForgetThenCreate,
            ["delete"] => Self::Delete,
            ["forget"] => Self::Forget,
            _ => Self::Unknown,
        }
    }

    pub fn is_replace(self) -> bool {
        matches!(self, Self::DeleteThenCreate | Self::CreateThenDelete) || self.leaves_the_old_one()
    }

    /// Whether it is replaced and the old one is still there after it.
    pub fn leaves_the_old_one(self) -> bool {
        matches!(self, Self::CreateThenForget | Self::ForgetThenCreate)
    }

    /// Whether something is gone after it, or may be.
    pub fn is_risky(self) -> bool {
        self.is_replace() || matches!(self, Self::Delete | Self::Forget | Self::Unknown)
    }

    pub fn sign(self) -> char {
        match self {
            Self::None => '·',
            Self::Create => '+',
            Self::Read => '≡',
            Self::Update => '~',
            Self::Delete => '-',
            Self::Forget => '⊘',
            Self::Unknown => '?',
            _ => '±',
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::None => "no-op",
            Self::Create => "create",
            Self::Read => "read",
            Self::Update => "update",
            Self::DeleteThenCreate
            | Self::CreateThenDelete
            | Self::CreateThenForget
            | Self::ForgetThenCreate => "replace",
            Self::Delete => "delete",
            Self::Forget => "forget",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Import {
    Id(String),
    /// By the attributes that identify it.
    Identity,
    /// By what is known once it is applied.
    Later,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputChange {
    pub name: String,
    pub action: Action,
    /// Then there is neither value.
    pub is_sensitive: bool,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// A variable of the root module. Its value isn't kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub is_sensitive: bool,
    pub is_ephemeral: bool,
}

/// An action that is run beside the changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionInvocation {
    pub address: String,
    pub kind: String,
    /// `AfterUpdate of terraform_data.api`.
    pub trigger: Option<String>,
    pub config: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub address: String,
    pub status: String,
}

impl ResourceChange {
    pub fn is_move(&self) -> bool {
        self.previous_address.as_ref().is_some_and(|previous| *previous != self.address)
    }

    /// Why, in words of ours: `None` for a reason that this doesn't know.
    pub fn reason_said(&self) -> Option<&'static str> {
        Some(match self.reason.as_deref()? {
            "replace_because_cannot_update" => "can't change in place",
            "replace_because_tainted" => "tainted",
            "replace_by_request" => "-replace asked for it",
            "replace_by_triggers" => "replace_triggered_by",
            "delete_because_no_resource_config" => "its block is gone from the configuration",
            "delete_because_wrong_repetition" => "count or for_each changed",
            "delete_because_count_index" => "its count index is gone",
            "delete_because_each_key" => "its for_each key is gone",
            "delete_because_no_module" => "its module call is gone",
            "delete_because_no_move_target" => "a moved block's target is gone",
            "read_because_config_unknown" => "its configuration is known only after apply",
            "read_because_dependency_pending" => "a dependency changes first",
            "read_because_check_nested" => "a check block reads it",
            _ => return None,
        })
    }

    /// Whether this and `other` are instances of one resource that change alike.
    pub fn is_as(&self, other: &Self) -> bool {
        let of = |change: &Self| {
            (change.action, change.is_data, change.deposed.is_some(), change.more_changed)
        };
        of(self) == of(other)
            && self.module == other.module
            && self.kind == other.kind
            && self.name == other.name
            && self.changed == other.changed
            && self.replace_paths == other.replace_paths
    }
}

/// `changes` with those that are [`ResourceChange::is_as`] one in one group, each
/// where its first is.
pub fn folded<'c>(
    changes: impl IntoIterator<Item = &'c ResourceChange>,
) -> Vec<Vec<&'c ResourceChange>> {
    folded_by(changes, |change| change)
}

/// The same for things that each stand for a change.
pub(crate) fn folded_by<'c, T: Copy>(
    things: impl IntoIterator<Item = T>,
    change: impl Fn(T) -> &'c ResourceChange,
) -> Vec<Vec<T>> {
    let mut groups: Vec<Vec<T>> = Vec::new();
    let mut of_block: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for thing in things {
        let of_block = of_block.entry(&change(thing).block).or_default();
        match of_block.iter().find(|&&group| change(groups[group][0]).is_as(change(thing))) {
            Some(&group) => groups[group].push(thing),
            None => {
                of_block.push(groups.len());
                groups.push(vec![thing]);
            }
        }
    }
    groups
}

/// How many of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub create: usize,
    pub update: usize,
    pub delete: usize,
    pub replace: usize,
    /// Of `replace`, those whose old one is kept.
    pub replace_and_forget: usize,
    pub forget: usize,
    pub unknown: usize,
    pub moved: usize,
    pub imported: usize,
    pub drift: usize,
    pub actions: usize,
    pub reads: usize,
}

impl Counts {
    /// `+5 ~1 -3 ±2 →4 ⇣1 ⚠1 ⚡1`: the last ones only where there are any.
    pub fn bar(&self) -> String {
        let mut bar =
            format!("+{} ~{} -{} ±{}", self.create, self.update, self.delete, self.replace);
        for (sign, count) in [
            ('⊘', self.forget),
            ('?', self.unknown),
            ('→', self.moved),
            ('⇣', self.imported),
            ('⚠', self.drift),
            ('⚡', self.actions),
        ] {
            if count > 0 {
                bar.push_str(&format!(" {sign}{count}"));
            }
        }
        bar
    }

    /// As Terraform says it, so the numbers are the same: what is replaced is one
    /// to add and one to destroy, or to forget.
    pub fn sentence(&self) -> String {
        let mut said = String::from("Plan: ");
        if self.imported > 0 {
            said.push_str(&format!("{} to import, ", self.imported));
        }
        said.push_str(&format!(
            "{} to add, {} to change, {} to destroy.",
            self.create + self.replace,
            self.update,
            self.delete + self.replace - self.replace_and_forget
        ));
        let forget = self.forget + self.replace_and_forget;
        if forget > 0 {
            said.push_str(&format!(" {forget} to forget."));
        }
        if self.actions > 0 {
            said.push_str(&format!(" Actions: {} to invoke.", self.actions));
        }
        if self.unknown > 0 {
            said.push_str(&format!(" {} by an action Overterm doesn't know.", self.unknown));
        }
        said
    }
}

impl Plan {
    /// Reads `terraform show -json` of a plan. How many bytes it may have is up
    /// to who has them: what is kept grows with them.
    pub fn read(json: &[u8]) -> Result<Self, Error> {
        Self::read_with_hidden(json).map(|(plan, _)| plan)
    }

    /// The plan, and what must be masked in all that is said while it is applied.
    pub fn read_with_hidden(json: &[u8]) -> Result<(Self, Hidden), Error> {
        let parts = wire::Parts::of(json)?;
        let hidden = parts.hidden()?;
        Ok((parts.plan(&Reader::new(&hidden))?, hidden))
    }

    pub fn counts(&self) -> Counts {
        let mut counts =
            Counts { drift: self.drift.len(), actions: self.actions.len(), ..Counts::default() };
        for change in &self.changes {
            counts.moved += usize::from(change.is_move());
            counts.imported += usize::from(change.import.is_some());
            match change.action {
                Action::None => {}
                Action::Create => counts.create += 1,
                Action::Read => counts.reads += 1,
                Action::Update => counts.update += 1,
                Action::DeleteThenCreate | Action::CreateThenDelete => counts.replace += 1,
                Action::CreateThenForget | Action::ForgetThenCreate => {
                    counts.replace += 1;
                    counts.replace_and_forget += 1;
                }
                Action::Delete => counts.delete += 1,
                Action::Forget => counts.forget += 1,
                Action::Unknown => counts.unknown += 1,
            }
        }
        counts
    }

    /// The plan without what `is_secret` says of a name is secret.
    pub(crate) fn without(&self, is_secret: fn(&str) -> bool) -> Self {
        let mut plan = self.clone();
        for change in plan.changes.iter_mut().chain(&mut plan.drift) {
            for value in [&mut change.before, &mut change.after].into_iter().flatten() {
                *value = value.without(is_secret);
            }
        }
        for output in &mut plan.outputs {
            output.is_sensitive |= is_secret(&output.name);
            for value in [&mut output.before, &mut output.after] {
                *value = value
                    .take()
                    .filter(|_| !output.is_sensitive)
                    .map(|value| value.without(is_secret));
            }
        }
        for config in plan.actions.iter_mut().filter_map(|action| action.config.as_mut()) {
            *config = config.without(is_secret);
        }
        plan
    }
}
