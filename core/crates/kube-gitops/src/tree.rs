//! An app's objects as its page shows them: each with what is under it, by who
//! owns whom.
//!
//! A pod has its own health and never counts toward the app's, as in Argo CD.
//! What carries a copy of an object's mark is shown under that object and said
//! to be no member, and what is made for a sync is apart.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::app::{App, Counted, Member, MemberKey};
use crate::children::{Child, What, each_once};
use crate::health::{Finding, Health, Kind};
use crate::hover::BY_ITS_ROLLOUT;
use crate::marked::Tracking;
use crate::tracking::{Identity, TrackingId};

/// How many pods are shown under one object, and Jobs under a CronJob.
const PODS: usize = 50;
const JOBS: usize = 5;

/// What an object is to the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// One of its own, which counts.
    Member,
    /// One of its own that somebody said not to count.
    Ignored,
    /// Made by what it is under.
    Owned,
    /// It carries another's mark.
    Copy,
    Hook,
}

/// Which node: an object may be there twice, as what it is and as a copy.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Id {
    pub role: Role,
    pub object: MemberKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: Id,
    /// How it is by Argo CD's rule; `None` where there is none for its kind.
    pub finding: Option<Finding>,
    pub note: Option<String>,
    pub below: Vec<Node>,
    /// What else is under it and isn't shown: `11 more pods`.
    pub more: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    /// Its members in their order, then the copies that name none of them.
    pub members: Vec<Node>,
    pub hooks: Vec<Node>,
}

const NOT_READ: &str = "not read yet";

const NOT_COUNTED: &str = "not counted, as in Argo CD";

pub(crate) const ROLLOUTS_VERBS: &str = "promote and abort are Argo Rollouts' — not here";

impl Node {
    fn new(role: Role, object: MemberKey) -> Self {
        let id = Id { role, object };
        Self { id, finding: None, note: None, below: Vec::new(), more: None }
    }

    /// `Degraded`, or why there is no such word.
    pub fn word(&self) -> String {
        match &self.finding {
            Some(Finding { health: Some(health), .. }) => health.to_string(),
            Some(_) => NOT_READ.into(),
            None => "no health rule here".into(),
        }
    }

    /// Whether Argo CD may set it back when somebody changes it: only what it
    /// deploys itself, never what a controller made of that, nor a hook, of which
    /// it keeps no state.
    pub fn may_be_undone(&self) -> bool {
        matches!(self.id.role, Role::Member | Role::Ignored)
    }

    /// `Deployment acme-cart — Degraded: rollout stalled`. `is_spread`: with its
    /// namespace, where the app has objects in several.
    pub fn said(&self, is_spread: bool) -> String {
        let mut line = self.id.object.said(is_spread);
        if self.id.role != Role::Copy {
            line += &format!(" — {}", self.word());
            let finding = self.finding.as_ref();
            if let Some(finding) = finding.filter(|finding| !finding.why.is_empty()) {
                line += &format!(": {}", finding.why);
            }
            // Of what is under it nothing else is ever read.
            let is_by_row = |finding: &Finding| finding.is_from_row && finding.health.is_some();
            if self.may_be_undone() && finding.is_some_and(is_by_row) {
                line += " (from its row)";
            }
        }
        if let Some(note) = &self.note {
            line += &format!(" — {note}");
        }
        line
    }

    fn walk<'a>(&'a self, depth: usize, into: &mut Vec<(usize, &'a Self)>) {
        into.push((depth, self));
        for node in &self.below {
            node.walk(depth + 1, into);
        }
    }
}

impl Tree {
    pub fn of<'a>(app: &App, children: impl IntoIterator<Item = &'a Child>) -> Self {
        let mut owned = Owned::of(children);
        let node = |(member, how): (&Member, Counted)| {
            let mut node = self::member(member, how);
            (node.below, node.more) = owned.below(&member.key);
            node
        };
        let mut members: Vec<Node> = app.counted().map(node).collect();
        let at: HashMap<Identity, usize> =
            app.members.iter().map(|member| member.key.identity()).zip(0..).collect();
        for member in &app.copies {
            // It is under what made it, which is better than what it names.
            if owned.placed.contains(&member.key) {
                continue;
            }
            let of = match &member.marks.tracking {
                Tracking::Copied(id) => named(id).into_iter().find_map(|named| at.get(&named)),
                _ => None,
            };
            let list = match of {
                Some(at) => &mut members[*at].below,
                None => &mut members,
            };
            list.push(copy(member));
        }
        Self { members, hooks: app.hooks.iter().map(hook).collect() }
    }

    /// Every node as it is drawn, each with how deep it is; the hooks last.
    pub fn walk(&self) -> Vec<(usize, &Node)> {
        let mut nodes = Vec::new();
        for node in self.members.iter().chain(&self.hooks) {
            node.walk(0, &mut nodes);
        }
        nodes
    }

    /// The node `by` further than `from`, and no further than there are; the
    /// first where `from` is none of them.
    pub fn step(&self, from: Option<&Id>, by: isize) -> Option<&Id> {
        let nodes = self.walk();
        let at = from.and_then(|from| nodes.iter().position(|(_, node)| node.id == *from));
        let last = nodes.len().checked_sub(1)?;
        let to = at.map_or(0, |at| at.saturating_add_signed(by).min(last));
        Some(&nodes[to].1.id)
    }
}

/// The objects a mark may name: one that is in no namespace has its Application's
/// in it.
fn named(id: &TrackingId) -> [Identity<'_>; 2] {
    let of = |namespace| Identity { group: &id.group, kind: &id.kind, namespace, name: &id.name };
    [of(Some(&*id.namespace)), of(None)]
}

fn member(member: &Member, how: Counted) -> Node {
    let is_ignored = member.marks.is_health_ignored;
    let is_tracked = matches!(member.marks.tracking, Tracking::Own(_));
    let finding = match how {
        Counted::As(finding) => Some(finding.clone()),
        Counted::ByItsRollout => Some(Finding::new(Health::Healthy, BY_ITS_ROLLOUT)),
        // No cell says it, or there was none.
        Counted::Unread => Some(member.finding.clone().unwrap_or_default()),
        Counted::Not => member.finding.clone(),
    };
    let note = if is_ignored {
        Some(format!("ignore-healthcheck: {NOT_COUNTED}"))
    } else if member.key.kind == Kind::Rollout {
        Some(ROLLOUTS_VERBS.into())
    } else {
        (!is_tracked && member.marks.argo_instance.is_some()).then(|| "label only".into())
    };
    let role = if is_ignored { Role::Ignored } else { Role::Member };
    Node { finding, note, ..Node::new(role, member.key.clone()) }
}

fn copy(member: &Member) -> Node {
    let whose = match &member.marks.tracking {
        Tracking::Copied(id) => format!("{} {}'s", id.kind, id.name),
        _ => "another object's".into(),
    };
    let note = Some(format!("carries {whose} mark — a copy, not a member"));
    Node { note, ..Node::new(Role::Copy, member.key.clone()) }
}

fn hook(member: &Member) -> Node {
    let when = member.marks.hook.as_deref().filter(|when| !when.is_empty());
    let note = Some(format!("a hook ({}): {NOT_COUNTED}", when.unwrap_or("Argo CD")));
    Node { finding: member.finding.clone(), note, ..Node::new(Role::Hook, member.key.clone()) }
}

fn child(child: &Child) -> Node {
    let copied = child.copied.as_ref();
    let note = copied.map(|id| format!("a copy of {} {}'s mark: not a member", id.kind, id.name));
    let finding = Some(child.finding.clone().unwrap_or_default());
    Node { finding, note, ..Node::new(Role::Owned, child.key()) }
}

/// The children by what made them.
struct Owned<'a> {
    by: HashMap<(What, &'a str, &'a str, &'a str), Vec<&'a Child>>,
    /// Those that are under a member.
    placed: HashSet<MemberKey>,
}

impl<'a> Owned<'a> {
    fn of(children: impl IntoIterator<Item = &'a Child>) -> Self {
        let mut by: HashMap<_, Vec<&Child>> = HashMap::new();
        for child in each_once(children) {
            let Some((kind, name)) = &child.owner else { continue };
            by.entry((child.what, &*child.namespace, &**kind, &**name)).or_default().push(child);
        }
        for children in by.values_mut() {
            children.sort_by_key(|child| (Reverse(child.created), &child.name));
        }
        Self { by, placed: HashSet::new() }
    }

    /// What `what` there is that `owner` made, the newest first.
    fn made_by(&mut self, owner: &MemberKey, what: What) -> Vec<&'a Child> {
        let Some(namespace) = &owner.namespace else { return Vec::new() };
        let of = (what, &**namespace, owner.kind.name(), &*owner.name);
        let children = self.by.get(&of).cloned().unwrap_or_default();
        self.placed.extend(children.iter().map(|child| child.key()));
        children
    }

    /// What is shown under `member`, and what is only counted.
    fn below(&mut self, member: &MemberKey) -> (Vec<Node>, Option<String>) {
        match member.kind {
            Kind::Deployment | Kind::Rollout => {
                let sets = self.made_by(member, What::ReplicaSet);
                let is_running = |set: &Child| {
                    set.finding.as_ref().is_none_or(|finding| !finding.is_scaled_to_zero)
                };
                let mut nodes = Vec::new();
                let mut old = 0;
                for (at, set) in sets.into_iter().enumerate() {
                    // An old one that still has pods is what serves while a rollout
                    // is stuck.
                    if at > 0 && !is_running(set) {
                        old += 1;
                        continue;
                    }
                    let mut node = child(set);
                    (node.below, node.more) = self.pods(&node.id.object);
                    nodes.push(node);
                }
                let what = What::ReplicaSet.called(old);
                (nodes, (old > 0).then(|| format!("{old} older {what}, scaled to 0")))
            }
            Kind::StatefulSet | Kind::DaemonSet | Kind::Job => self.pods(member),
            Kind::CronJob => {
                let jobs = self.made_by(member, What::Job);
                let old = jobs.len().saturating_sub(JOBS);
                let nodes = jobs.into_iter().take(JOBS).map(child).collect();
                (nodes, (old > 0).then(|| format!("{old} older {}", What::Job.called(old))))
            }
            _ => (Vec::new(), None),
        }
    }

    fn pods(&mut self, owner: &MemberKey) -> (Vec<Node>, Option<String>) {
        let pods = self.made_by(owner, What::Pod);
        let more = pods.len().saturating_sub(PODS);
        let nodes = pods.into_iter().take(PODS).map(child).collect();
        (nodes, (more > 0).then(|| format!("{more} more {}", What::Pod.called(more))))
    }
}
