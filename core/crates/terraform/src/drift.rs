//! What changed outside Terraform, by a plan that only looks: `plan -refresh-only`. To
//! accept it is to apply that plan, which writes the state and changes nothing else.

use std::fmt;

use crate::plan::{Action, OutputChange, Plan, ResourceChange};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drift<'p> {
    /// Objects that are other than the state has them.
    pub changed: Vec<&'p ResourceChange>,
    /// Those that are there no more. The state forgets them.
    pub gone: Vec<&'p ResourceChange>,
    /// The same objects under a new address. Nobody changed them.
    pub moved: Vec<&'p ResourceChange>,
    pub outputs: Vec<&'p OutputChange>,
    /// Whether that is all there is. Not after an error, nor where a part of the plan
    /// wasn't understood: then nothing found isn't no drift.
    pub is_whole: bool,
    can_be_accepted: bool,
}

impl<'p> Drift<'p> {
    /// `None` for a plan that would change more than the state: it was asked for
    /// something else, and to accept it would be to apply that.
    pub fn of(plan: &'p Plan) -> Option<Self> {
        let is_quiet = |change: &ResourceChange| {
            matches!(change.action, Action::None | Action::Read) && change.import.is_none()
        };
        if !plan.changes.iter().all(is_quiet) || !plan.actions.is_empty() {
            return None;
        }
        let of = |is_one: fn(&ResourceChange) -> bool| {
            plan.drift.iter().filter(|change| is_one(change)).collect::<Vec<_>>()
        };
        let is_gone = |change: &ResourceChange| change.action == Action::Delete;
        let gone = of(is_gone);
        let changed = of(|change| !matches!(change.action, Action::None | Action::Delete));
        let moved = of(|change| change.action == Action::None && change.is_move());
        let outputs: Vec<_> =
            plan.outputs.iter().filter(|output| output.action != Action::None).collect();
        let is_any = [&changed, &gone, &moved].iter().any(|all| !all.is_empty());
        let is_any = is_any || !outputs.is_empty();
        Some(Self {
            is_whole: !plan.has_errored && plan.is_complete && plan.not_understood.is_empty(),
            // An older Terraform doesn't say.
            can_be_accepted: !plan.has_errored && plan.is_applyable.unwrap_or(is_any),
            changed,
            gone,
            moved,
            outputs,
        })
    }

    /// Whether anything was found.
    pub fn is_any(&self) -> bool {
        self.objects() + self.moved.len() + self.outputs.len() > 0
    }

    /// Whether the state would be another after it. That may be so where nothing is named
    /// here, and isn't after an error: terraform applies no such plan.
    pub fn can_be_accepted(&self) -> bool {
        self.can_be_accepted
    }

    fn objects(&self) -> usize {
        self.changed.len() + self.gone.len()
    }
}

/// "3 objects changed outside Terraform, 1 of them gone; 1 output changed". When that was
/// is for the caller to say, and that it is no longer so once the state was written.
impl fmt::Display for Drift<'_> {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let many = |count: usize| if count == 1 { "" } else { "s" };
        let (objects, gone) = (self.objects(), self.gone.len());
        let mut parts = Vec::new();
        if objects > 0 {
            let of_them = match gone {
                0 => String::new(),
                _ if gone < objects => format!(", {gone} of them gone"),
                1 => ", and is gone".to_owned(),
                _ => ", and are gone".to_owned(),
            };
            parts.push(format!(
                "{objects} object{} changed outside Terraform{of_them}",
                many(objects)
            ));
        }
        if !self.moved.is_empty() {
            let moved = self.moved.len();
            parts.push(format!("{moved} object{} moved to another address", many(moved)));
        }
        if !self.outputs.is_empty() {
            let outputs = self.outputs.len();
            parts.push(format!("{outputs} output{} changed", many(outputs)));
        }
        match (parts.is_empty(), self.is_whole) {
            (true, true) => out.write_str("no drift"),
            (true, false) => out.write_str("no drift found, but not everything was looked at"),
            (false, true) => out.write_str(&parts.join("; ")),
            (false, false) => write!(out, "at least {}", parts.join("; ")),
        }
    }
}
