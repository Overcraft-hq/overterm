//! Two plans of one root and workspace side by side: what the newer one does that the
//! older one didn't, by address. A value that is sensitive in both is never said to be the
//! same or another, and one that is in one of them alone isn't shown from the other.

use std::collections::{BTreeMap, BTreeSet};

use crate::plan::{Action, OutputChange, Plan, ResourceChange};
use crate::value::{Path, Step, Value};

/// So many values are compared for each resource.
const MOST_VALUES: usize = 40;
/// How far in a value is taken apart.
const DEEPEST: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difference {
    /// Planned now and not before.
    New,
    /// Planned in both, to be done otherwise.
    Action,
    /// The same action with other values.
    Values,
    /// Planned before and no more.
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub address: String,
    pub what: Difference,
    pub before: Option<Action>,
    pub now: Option<Action>,
    /// By their paths, as each plan has them. `None` where one hasn't got it.
    pub values: Vec<(Path, Option<Value>, Option<Value>)>,
    /// There are more than are listed.
    pub has_more: bool,
    /// Sensitive in both.
    pub not_compared: Vec<Path>,
    /// Sensitive in one of them, and written out in the other.
    pub in_one_alone: Vec<Path>,
}

impl Changed {
    /// Whether something would be gone now that wouldn't have been before.
    pub fn is_riskier(&self) -> bool {
        self.now.is_some_and(Action::is_risky) && !self.before.is_some_and(Action::is_risky)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputChanged {
    pub name: String,
    pub what: Difference,
    pub before: Option<OutputChange>,
    pub now: Option<OutputChange>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// What is riskier now first, then by what became of it.
    pub resources: Vec<Changed>,
    pub outputs: Vec<OutputChanged>,
    /// Planned in both, and the same.
    pub same: usize,
}

impl Comparison {
    pub fn of(older: &Plan, newer: &Plan) -> Self {
        let mut comparison = Self::default();
        let (before, now) = (planned(older), planned(newer));
        for address in before.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
            match resource(address, before.get(address).copied(), now.get(address).copied()) {
                Some(changed) => comparison.resources.push(changed),
                None => comparison.same += 1,
            }
        }
        let key = |one: &Changed| (!one.is_riskier(), one.what);
        comparison.resources.sort_by_key(key);
        let (before, now) = (outputs(older), outputs(newer));
        for name in before.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
            comparison.outputs.extend(output(name, before.get(name), now.get(name)));
        }
        comparison
    }

    pub fn is_same(&self) -> bool {
        self.resources.is_empty() && self.outputs.is_empty()
    }

    /// "2 new, 1 gone, 1 with another action, 3 with other values; 1 output".
    pub fn said(&self) -> String {
        if self.is_same() {
            return format!("the same changes ({} planned in both)", self.same);
        }
        let count = |what| self.resources.iter().filter(|one| one.what == what).count();
        let mut parts = Vec::new();
        for (what, word) in [
            (Difference::New, "new"),
            (Difference::Gone, "gone"),
            (Difference::Action, "with another action"),
            (Difference::Values, "with other values"),
        ] {
            if let count @ 1.. = count(what) {
                parts.push(format!("{count} {word}"));
            }
        }
        if let count @ 1.. = self.outputs.len() {
            parts.push(format!("{count} output{}", if count == 1 { "" } else { "s" }));
        }
        parts.join(", ")
    }
}

/// An object that a replacement left behind has the address of the one that is there.
type Key<'p> = (&'p str, Option<&'p str>);

fn planned(plan: &Plan) -> BTreeMap<Key<'_>, &ResourceChange> {
    let changes = plan.changes.iter().filter(|change| change.action != Action::None);
    changes.map(|change| ((&*change.address, change.deposed.as_deref()), change)).collect()
}

fn outputs(plan: &Plan) -> BTreeMap<&str, &OutputChange> {
    let changes = plan.outputs.iter().filter(|output| output.action != Action::None);
    changes.map(|output| (&*output.name, output)).collect()
}

fn resource(
    (address, _): &Key<'_>,
    before: Option<&ResourceChange>,
    now: Option<&ResourceChange>,
) -> Option<Changed> {
    let mut changed = Changed {
        address: (*address).to_owned(),
        what: Difference::Values,
        before: before.map(|change| change.action),
        now: now.map(|change| change.action),
        values: Vec::new(),
        has_more: false,
        not_compared: Vec::new(),
        in_one_alone: Vec::new(),
    };
    let (Some(before), Some(now)) = (before, now) else {
        changed.what = if now.is_some() { Difference::New } else { Difference::Gone };
        return Some(changed);
    };
    changed.compare(before.after.as_ref(), now.after.as_ref());
    if before.action != now.action {
        changed.what = Difference::Action;
    } else if changed.values.is_empty()
        && changed.in_one_alone.is_empty()
        && before.changed == now.changed
        && before.more_changed == now.more_changed
    {
        return None;
    }
    Some(changed)
}

impl Changed {
    fn compare(&mut self, before: Option<&Value>, now: Option<&Value>) {
        let (before, now) = (leaves(before), leaves(now));
        // What one of them hides whole may be an object in the other, told or hidden itself.
        let mut covered = Vec::new();
        for (its, others) in [(&before, &now), (&now, &before)] {
            for (path, _) in its.iter().filter(|(_, value)| ***value == Value::Sensitive) {
                let inside = others.range::<Path, _>(path..);
                let inside = inside.take_while(|(it, _)| it.0.starts_with(&path.0));
                let inside: Vec<_> = inside.map(|(it, value)| (it, *value)).collect();
                let is_told = |value: &Value| {
                    !matches!(value, Value::Sensitive | Value::Unknown | Value::Null)
                };
                if inside.iter().any(|(_, value)| is_told(value)) {
                    self.in_one_alone.push(path.clone());
                } else if inside
                    .iter()
                    .any(|(it, value)| *it != path && **value == Value::Sensitive)
                {
                    self.not_compared.push(path.clone());
                } else {
                    continue;
                }
                covered.push(path.clone());
            }
        }
        for path in before.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
            let (was, is) = (before.get(path).copied(), now.get(path).copied());
            match (was, is) {
                (Some(Value::Sensitive), Some(Value::Sensitive)) => {
                    self.not_compared.push(path.clone());
                }
                _ if was == is => {}
                _ if covered.iter().any(|it| path.0.starts_with(&it.0)) => {}
                _ if self.values.len() == MOST_VALUES => {
                    self.has_more = true;
                    break;
                }
                _ => self.values.push((path.clone(), was.cloned(), is.cloned())),
            }
        }
    }
}

fn output(
    name: &str,
    before: Option<&&OutputChange>,
    now: Option<&&OutputChange>,
) -> Option<OutputChanged> {
    let what = match (before, now) {
        (None, _) => Difference::New,
        (_, None) => Difference::Gone,
        (Some(before), Some(now)) if before.is_sensitive && now.is_sensitive => return None,
        (Some(before), Some(now)) if before.action != now.action => Difference::Action,
        (Some(before), Some(now)) if before != now => Difference::Values,
        _ => return None,
    };
    let is_sensitive = [before, now].into_iter().flatten().any(|output| output.is_sensitive);
    let own = |output: Option<&&OutputChange>| {
        let output = (*output?).clone();
        Some(match is_sensitive {
            true => OutputChange { is_sensitive, before: None, after: None, ..output },
            false => output,
        })
    };
    Some(OutputChanged { name: name.to_owned(), what, before: own(before), now: own(now) })
}

/// What a value has at its ends, by the way there.
fn leaves(value: Option<&Value>) -> BTreeMap<Path, &Value> {
    let mut leaves = BTreeMap::new();
    let mut next: Vec<(Path, &Value)> = value.map(|it| (Path::default(), it)).into_iter().collect();
    while let Some((path, value)) = next.pop() {
        let inside = |step| {
            let mut path = path.clone();
            path.0.push(step);
            path
        };
        match value {
            Value::Object(fields) if path.0.len() < DEEPEST && !fields.is_empty() => {
                let field = |(name, value)| (inside(Step::Name(String::clone(name))), value);
                next.extend(fields.iter().map(|(name, value)| field((name, value))));
            }
            Value::List(items) if path.0.len() < DEEPEST && !items.is_empty() => {
                next.extend(items.iter().enumerate().map(|(at, it)| (inside(Step::Place(at)), it)));
            }
            _ => _ = leaves.insert(path, value),
        }
    }
    leaves
}
