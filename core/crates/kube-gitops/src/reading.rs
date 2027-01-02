//! What could be read of the lists in which marks are looked for, and so what may
//! be said of what was found: that nothing carries a mark only where everything
//! was looked at, and otherwise what wasn't.

use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::scope::Scope;

use crate::health::Kind;
use crate::lists::Looked;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// Where it is looked.
    scope: Scope,
    parts: Vec<Part>,
}

/// One kind's list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    kind: Kind,
    /// How many rows there are; `None` where there is no list.
    rows: Option<usize>,
    gaps: Vec<Gap>,
}

/// Why some of a list isn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Gap {
    /// Its first list is still to come.
    Waiting,
    /// The part of the server that would know didn't say whether it has the kind.
    Undiscovered,
    /// It may not be listed across the cluster.
    Refused,
    /// The same, and it was read in these namespaces.
    Only(Vec<String>),
    RefusedIn(Vec<String>),
    /// It was longer than is kept.
    Cut,
    /// Why, in words.
    Failed(String),
}

impl Reading {
    /// `lists`: how the lists of what is `looked` in are followed. One that was
    /// refused across the cluster may be there as what is read
    /// [`instead`](crate::lists::instead).
    pub fn of<'a>(
        scope: &Scope,
        looked: &[Looked],
        lists: impl IntoIterator<Item = (&'a Kind, &'a Follow)>,
    ) -> Self {
        let lists: Vec<_> = lists.into_iter().collect();
        let part = |looked: &Looked| {
            let list = lists.iter().find(|(kind, _)| **kind == looked.kind);
            let (rows, gaps) = match (&looked.list, list) {
                (None, _) => (None, vec![Gap::Undiscovered]),
                (_, None) => (None, vec![Gap::Waiting]),
                (_, Some((_, follow))) => read(scope, follow),
            };
            Part { kind: looked.kind.clone(), rows, gaps }
        };
        Self { scope: scope.clone(), parts: looked.iter().map(part).collect() }
    }

    /// Which are looked at.
    pub fn kinds(&self) -> impl Iterator<Item = &Kind> {
        self.parts.iter().map(|part| &part.kind)
    }

    fn workloads(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| part.kind.may_hide())
    }

    /// Whether a workloads' first list is still to come.
    pub fn is_reading(&self) -> bool {
        self.workloads().any(|part| part.gaps.contains(&Gap::Waiting))
    }

    /// Whether every workload there is was looked at.
    pub fn is_whole(&self) -> bool {
        self.workloads().next().is_some()
            && self.workloads().all(|part| part.rows.is_some() && part.gaps.is_empty())
    }

    /// Which workloads weren't looked at, a sentence's part each.
    pub fn unread(&self) -> Vec<String> {
        self.workloads().flat_map(Part::said).collect()
    }

    /// The same of what is no workload: what an app has besides.
    pub fn unread_besides(&self) -> Vec<String> {
        self.parts.iter().filter(|part| !part.kind.may_hide()).flat_map(Part::said).collect()
    }

    /// How many apps there are, or at least; `None` while the first lists come.
    pub fn count(&self, apps: usize) -> Option<String> {
        if self.is_reading() {
            return None;
        }
        let what = if apps == 1 { "app" } else { "apps" };
        Some(match self.is_whole() {
            true => format!("{apps} {what}"),
            false => {
                let unread = self.unread().join("; ");
                format!("At least {apps} {what}, from what could be read: {unread}")
            }
        })
    }

    /// What is said where no app was found: that there is none only where all was
    /// looked at.
    pub fn nothing(&self) -> String {
        let kinds = || self.workloads().map(|part| &part.kind);
        if self.is_reading() {
            return format!("Reading the marks on {}…", listed(kinds().map(Kind::plural), "and"));
        }
        if !self.is_whole() {
            let unread = self.unread().join("; ");
            return format!("No Argo CD marks found in what could be read: {unread}");
        }
        let kinds = listed(kinds().map(|kind| kind.name().into()), "or");
        format!("No {kinds} in {} carries Argo CD's marks.", self.scope)
    }
}

fn read(scope: &Scope, follow: &Follow) -> (Option<usize>, Vec<Gap>) {
    let list = follow.list();
    let mut gaps = Vec::new();
    if list.scope() != scope {
        gaps.push(Gap::Only(list.scope().names().map(Into::into).collect()));
    }
    let refused: Vec<_> = list.refused().map(|(namespace, _)| namespace).collect();
    if refused.contains(&None) {
        gaps.push(Gap::Refused);
    } else if !refused.is_empty() {
        gaps.push(Gap::RefusedIn(refused.into_iter().flatten().map(Into::into).collect()));
    }
    if let Some(status) = follow.stopped() {
        gaps.push(Gap::Failed(status.to_string()));
    }
    let rows = list.rows();
    if rows.is_none() && follow.stopped().is_none() && !list.is_refused() {
        gaps.push(Gap::Waiting);
    }
    if rows.is_some_and(|rows| rows.is_cut()) {
        gaps.push(Gap::Cut);
    }
    (rows.map(|rows| rows.len()), gaps)
}

impl Part {
    fn said(&self) -> impl Iterator<Item = String> {
        let kinds = self.kind.plural();
        self.gaps.iter().filter_map(move |gap| {
            Some(match gap {
                Gap::Waiting => return None,
                Gap::Undiscovered => {
                    format!("{kinds} not read: the server didn't say whether it has them")
                }
                Gap::Refused => format!("{kinds} refused across the cluster"),
                Gap::Only(names) => {
                    format!("{kinds} refused across the cluster; read in {}", names.join(", "))
                }
                Gap::RefusedIn(names) => {
                    let what = if names.len() == 1 { "namespace" } else { "namespaces" };
                    format!("{kinds} refused in {} {what} ({})", names.len(), names.join(", "))
                }
                Gap::Cut => {
                    let rows = self.rows.unwrap_or(0);
                    format!("{kinds}: the list stopped at {rows}; the rest not read")
                }
                Gap::Failed(why) => format!("{kinds} not read: {why}"),
            })
        })
    }
}

/// `a, b or c`.
pub(crate) fn listed(names: impl Iterator<Item = String>, last_by: &str) -> String {
    let mut names: Vec<_> = names.collect();
    let last = names.pop().unwrap_or_default();
    if names.is_empty() { last } else { format!("{} {last_by} {last}", names.join(", ")) }
}
