//! One of Argo CD's apps, as its objects say it: which they are, and how it is by
//! Argo CD's rule, which goes by the worst of them.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use overterm_kube_rows::kind::{Kind as Listed, escaped};
use overterm_kube_rows::row::Row;
use overterm_kube_rows::table::Columns;

use crate::health::{Finding, Health, Kind, Since, Told};
use crate::ladder::State;
use crate::manifests::Named;
use crate::marked::{Marked, Tracking};
use crate::owner::Mark;
use crate::tracking::{Identity, Instance, is_name};
use crate::workload::{Workload, images_in};

/// Which app: one name that two Argo CDs mark is two apps.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AppKey {
    /// Which Argo CD, where its marks say it.
    pub installation: Option<String>,
    pub app: Instance,
}

/// `acme-shop`, `team-a/acme-shop`.
impl fmt::Display for AppKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(namespace) = &self.app.namespace {
            write!(f, "{namespace}/")?;
        }
        f.write_str(&self.app.name)
    }
}

/// Which object, in the order in which an app's are shown.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MemberKey {
    pub kind: Kind,
    /// `None` for an object that is in none.
    pub namespace: Option<String>,
    pub name: String,
}

/// `Deployment checkout-api`.
impl fmt::Display for MemberKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.kind.name(), self.name)
    }
}

impl MemberKey {
    /// As it is named among an app's others, where they may be spread over several
    /// namespaces ([`App::is_spread`]): `Deployment payments/checkout-api`.
    pub fn said(&self, is_spread: bool) -> String {
        match &self.namespace {
            Some(namespace) if is_spread => {
                format!("{} {namespace}/{}", self.kind.name(), self.name)
            }
            _ => self.to_string(),
        }
    }

    /// As a mark names it.
    pub(crate) fn identity(&self) -> Identity<'_> {
        Identity {
            group: self.kind.group(),
            kind: self.kind.name(),
            namespace: self.namespace.as_deref(),
            name: &self.name,
        }
    }

    /// As a manifest names it.
    pub(crate) fn named(&self) -> Named {
        let (group, kind) = (self.kind.group().into(), self.kind.name().into());
        Named { group, kind, namespace: self.namespace.clone(), name: self.name.clone() }
    }

    /// Where it is asked for, of a server that has its kind so. A name that is
    /// none, `..` say, is asked for of nobody.
    pub(crate) fn path(&self, list: &Listed) -> Option<String> {
        let namespace = self.namespace.as_deref();
        let is_named = is_name(&self.name) && namespace.is_none_or(is_name);
        is_named.then(|| list.path(namespace) + "/" + &escaped(&self.name))
    }

    /// Whether what came back is what was asked for.
    pub(crate) fn is_of(&self, object: &Workload) -> bool {
        (&self.kind, &self.namespace, &self.name) == (&object.kind, &object.namespace, &object.name)
    }
}

/// An object that carries marks, and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: MemberKey,
    pub marks: Marked,
    /// `None` for a kind without a rule.
    pub finding: Option<Finding>,
    pub images: Vec<String>,
    pub created: Option<i64>,
    /// The Deployment an Argo Rollout stands for, once its object was read.
    pub stands_for: Option<String>,
}

impl Member {
    /// Whether it carries an id of its own, and not only a label.
    pub(crate) fn is_tracked(&self) -> bool {
        matches!(self.marks.tracking, Tracking::Own(_))
    }

    /// As its row says it. `None` for a row of a list that kept no marks.
    pub fn of_row(kind: &Kind, row: &Row, columns: &Columns) -> Option<Self> {
        Some(Self::marked(Marked::of_row(row, kind)?, kind, row, columns))
    }

    /// The same where its marks are read already.
    pub(crate) fn marked(marks: Marked, kind: &Kind, row: &Row, columns: &Columns) -> Self {
        let finding = Finding::of_row(kind, row, columns, marks.is_deleting);
        let images = columns.find("Images").map(|at| images_in(row.cell(at).text));
        Self {
            key: MemberKey {
                kind: kind.clone(),
                namespace: row.namespace().map(Into::into),
                name: row.name().into(),
            },
            marks,
            finding,
            images: images.unwrap_or_default(),
            created: row.created(),
            stands_for: None,
        }
    }

    /// With what its object says in place of its cells. What it is since then, its
    /// row may know better: a StatefulSet's object has no time of its own.
    ///
    /// `changed`: when its row was first read here, or last changed.
    pub fn settled(self, object: Workload, changed: Option<i64>) -> Self {
        let row = self.finding.as_ref().and_then(|finding| finding.since);
        let since = row.or(changed.map(|at| Since { at, by: Told::Row }));
        let finding = object.finding.map(|finding| finding.or_since(since));
        Self {
            finding: finding.or(self.finding),
            images: if object.images.is_empty() { self.images } else { object.images },
            stands_for: object.stands_for,
            ..self
        }
    }
}

/// One app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub key: AppKey,
    /// By their keys.
    pub members: Vec<Member>,
    /// Those that are made for a sync, and are no part of how the app is.
    pub hooks: Vec<Member>,
    /// Those that carry the mark of one of its objects, and are nobody's.
    pub copies: Vec<Member>,
    /// The surest mark any of them has.
    pub mark: Mark,
    /// The namespace its Application deploys to, where the mark of an object that
    /// is in none says it.
    pub destination: Option<String>,
    pub health: AppHealth,
}

impl App {
    /// Where its objects live, and where its Application deploys to.
    pub fn namespaces(&self) -> BTreeSet<&str> {
        let members = self.members.iter().filter_map(|member| member.key.namespace.as_deref());
        members.chain(self.destination.as_deref()).collect()
    }

    /// Whether two of its objects may have one name.
    pub fn is_spread(&self) -> bool {
        self.namespaces().len() > 1
    }

    /// How many it has of each kind, in the kinds' order.
    pub fn counts(&self) -> BTreeMap<&Kind, usize> {
        let mut counts = BTreeMap::new();
        for member in &self.members {
            *counts.entry(&member.key.kind).or_default() += 1;
        }
        counts
    }

    /// Those that only a label puts here.
    pub fn by_label(&self) -> usize {
        self.members.iter().filter(|member| !member.is_tracked()).count()
    }

    /// Its objects' images, each once, as they are found.
    pub fn images(&self) -> Vec<&str> {
        let mut seen = HashSet::new();
        let images = self.members.iter().flat_map(|member| &member.images);
        images.map(|image| &**image).filter(|image| seen.insert(*image)).collect()
    }

    /// Its members, and how each counts.
    pub fn counted(&self) -> impl Iterator<Item = (&Member, Counted<'_>)> {
        let counting = Counting::of(&self.members);
        self.members.iter().map(move |member| (member, counting.how(member)))
    }

    pub(crate) fn new(key: AppKey) -> Self {
        Self {
            key,
            members: Vec::new(),
            hooks: Vec::new(),
            copies: Vec::new(),
            mark: Mark::AppInstance,
            destination: None,
            health: AppHealth::default(),
        }
    }

    pub(crate) fn lists(&mut self) -> [&mut Vec<Member>; 3] {
        [&mut self.members, &mut self.hooks, &mut self.copies]
    }

    /// Whether anything is its own: a copy alone makes no app.
    pub(crate) fn is_there(&self) -> bool {
        !(self.members.is_empty() && self.hooks.is_empty())
    }

    /// After something came or went.
    pub(crate) fn put_right(&mut self) {
        for list in self.lists() {
            list.sort_by(|a, b| a.key.cmp(&b.key));
        }
        let own = || self.members.iter().chain(&self.hooks);
        self.mark = if own().any(Member::is_tracked) {
            Mark::TrackingId
        } else if own().any(|member| member.marks.argo_instance.is_some()) {
            Mark::ArgoInstance
        } else {
            Mark::AppInstance
        };
        let destination = own().find_map(|member| match &member.marks.tracking {
            Tracking::Own(id) if member.key.namespace.is_none() && !id.namespace.is_empty() => {
                Some(id.namespace.clone())
            }
            _ => None,
        });
        self.destination = destination;
        self.health = AppHealth::of(&self.members, self.hooks.len());
    }
}

/// How an app is; unless something of it was read, nobody knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHealth {
    /// Argo CD's word for it, its worst object's.
    pub health: Health,
    /// Where it is listed. One of which something isn't known goes by the worst
    /// that is, so it is never hidden among those that are well.
    pub state: State,
    /// In one line: what is worst, of which object, and how many more there are.
    pub why: String,
    /// The first few that aren't well, as Argo CD names them.
    pub causes: Vec<Cause>,
    /// How many more there are.
    pub more: usize,
    /// Something of it only a row says that may hide more, or nothing says yet.
    pub is_from_rows: bool,
    pub since: Option<Since>,
    /// What was counted and what wasn't, a sentence each.
    pub notes: Vec<String>,
}

/// An object that isn't well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    pub member: MemberKey,
    pub health: Health,
    pub why: String,
    pub detail: Option<String>,
}

/// How an object counts for its app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted<'a> {
    As(&'a Finding),
    /// Not said yet, neither by its cells nor by itself.
    Unread,
    /// A Rollout has it at nothing and runs its pods itself.
    ByItsRollout,
    /// It has no rule, or somebody said not to count it.
    Not,
}

/// How many causes are named, and objects in a sentence.
const NAMED: usize = 3;

const CELLS_HIDE: &str = "cells alone can hide a paused Deployment or a stuck rollout whose old \
                          pods still serve";

const NO_RULE: &str = "no member here has a health check; Argo CD shows such an app Healthy";

const NO_WORKLOAD: &str = "no Deployment, StatefulSet, DaemonSet, CronJob or Argo Rollout of it \
                           was read: its workload may be a kind not read here (a Job, a custom \
                           resource)";

/// How the members of an app count, which for some goes by the others.
struct Counting<'a> {
    /// What Rollouts stand for.
    stood_for: HashSet<(Option<&'a str>, &'a str)>,
    /// Where there is a Rollout of which nobody knows yet what it stands for.
    unread: HashSet<Option<&'a str>>,
}

impl<'a> Counting<'a> {
    fn of(members: &'a [Member]) -> Self {
        let mut counting = Self { stood_for: HashSet::new(), unread: HashSet::new() };
        for rollout in members.iter().filter(|member| member.key.kind == Kind::Rollout) {
            let namespace = rollout.key.namespace.as_deref();
            if let Some(name) = &rollout.stands_for {
                counting.stood_for.insert((namespace, name));
            } else if is_unread(rollout) {
                counting.unread.insert(namespace);
            }
        }
        counting
    }

    fn how(&self, member: &'a Member) -> Counted<'a> {
        if member.marks.is_health_ignored {
            return Counted::Not;
        }
        if is_unread(member) {
            return Counted::Unread;
        }
        let Some(finding) = &member.finding else { return Counted::Not };
        let namespace = member.key.namespace.as_deref();
        let is_a_rollouts = self.unread.contains(&namespace)
            || self.stood_for.contains(&(namespace, &*member.key.name));
        match member.key.kind == Kind::Deployment && finding.is_scaled_to_zero && is_a_rollouts {
            true => Counted::ByItsRollout,
            false => Counted::As(finding),
        }
    }
}

/// Whether there is a rule for it, and nothing yet that it could go by.
fn is_unread(member: &Member) -> bool {
    match &member.finding {
        Some(finding) => finding.health.is_none(),
        None => !matches!(member.key.kind, Kind::Other { .. }),
    }
}

impl Default for AppHealth {
    fn default() -> Self {
        Self {
            health: Health::Unknown,
            state: State::Unknown,
            why: String::new(),
            causes: Vec::new(),
            more: 0,
            is_from_rows: false,
            since: None,
            notes: Vec::new(),
        }
    }
}

impl AppHealth {
    /// The word it is listed with.
    pub fn word(&self) -> String {
        match self.health {
            Health::Unknown => self.health.to_string(),
            _ => self.state.to_string(),
        }
    }

    fn of(members: &[Member], hooks: usize) -> Self {
        let counting = Counting::of(members);
        let mut read = Vec::new();
        let (mut unread, mut of_rows) = (Vec::new(), Vec::new());
        let (mut ignored, mut by_rollouts) = (0, 0);
        for member in members {
            ignored += usize::from(member.marks.is_health_ignored);
            match counting.how(member) {
                Counted::Unread => unread.push(&member.key),
                Counted::ByItsRollout => by_rollouts += 1,
                Counted::Not => {}
                Counted::As(finding) => {
                    // An autoscaler's row says all there is, and nothing else does.
                    if finding.is_from_row && member.key.kind.may_hide() {
                        of_rows.push(&member.key);
                    }
                    read.extend(finding.health.map(|health| (health, member, finding)));
                }
            }
        }

        let mut notes = Vec::new();
        if ignored > 0 {
            notes.push(format!("{ignored} with ignore-healthcheck: not counted, as in Argo CD"));
        }
        if hooks > 0 {
            let what = if hooks == 1 { "hook" } else { "hooks" };
            notes.push(format!("{hooks} {what}: not counted, as in Argo CD"));
        }
        let (scalers, others): (Vec<_>, Vec<_>) =
            unread.iter().partition(|key| key.kind == Kind::Autoscaler);
        for (keys, what) in [(scalers, "an HPA's state wasn't read"), (others, "not read yet")] {
            if !keys.is_empty() {
                notes.push(format!("{what}: {}", named(&keys)));
            }
        }
        if !of_rows.is_empty() {
            let are = if of_rows.len() == 1 { "is from its row" } else { "are from their rows" };
            let who = named(&of_rows);
            notes.push(format!("{who} {are}: {CELLS_HIDE}"));
        }

        let mut app = Self {
            is_from_rows: !(unread.is_empty() && of_rows.is_empty()),
            notes,
            ..Self::default()
        };
        if read.is_empty() && unread.is_empty() && by_rollouts == 0 {
            app.notes.push(NO_RULE.into());
            app.well(members, "no member with a health check".into());
            return app;
        }
        // A Service is well whatever is behind it, and what a Rollout has at
        // nothing says nothing: of such an app nobody knows.
        if !read.iter().any(|(_, member, _)| member.key.kind.is_workload()) {
            let is_waiting = unread.iter().any(|key| key.kind.is_workload());
            app.why = if is_waiting { "not read yet" } else { NO_WORKLOAD }.into();
            return app;
        }

        let count = read.len() + by_rollouts;
        read.retain(|(health, ..)| *health != Health::Healthy);
        read.sort_by_key(|(health, member, _)| (rank(*health), &member.key));
        let Some((_, first, finding)) = read.first() else {
            let what = if count == 1 { "object" } else { "objects" };
            app.well(members, format!("{count} {what} ready"));
            return app;
        };
        let all = || read.iter().map(|(health, ..)| *health);
        app.health = all().max().unwrap_or(Health::Unknown);
        let is_known = |health: &Health| !matches!(health, Health::Unknown | Health::Missing);
        app.state = match app.health {
            Health::Unknown => all().filter(is_known).max().unwrap_or(Health::Unknown).state(),
            health => health.state(),
        };
        app.why = format!("{} · {}", finding.why, first.key);
        if read.len() > 1 {
            app.why += &format!(" · and {} more", read.len() - 1);
        }
        app.since = finding.since;
        app.notes.insert(0, format!("Argo CD's rule: {}", app.health));
        app.more = read.len().saturating_sub(NAMED);
        let cause = |(health, member, finding): &(Health, &Member, &Finding)| Cause {
            member: member.key.clone(),
            health: *health,
            why: finding.why.clone(),
            detail: finding.detail.clone(),
        };
        app.causes = read.iter().take(NAMED).map(cause).collect();
        app
    }

    /// Nothing is wrong with it, since Argo CD last changed something of it.
    fn well(&mut self, members: &[Member], why: String) {
        (self.health, self.state, self.why) = (Health::Healthy, State::Ready, why);
        self.notes.insert(0, format!("Argo CD's rule: {}", self.health));
        let since = |at: Option<i64>, by| at.map(|at| Since { at, by });
        let changed = members.iter().filter_map(|member| member.marks.argo_changed).max();
        self.since = since(changed, Told::ArgoCd);
        if self.since.is_none() {
            let newest = members.iter().filter_map(|member| member.created).max();
            self.since = since(newest, Told::Newest);
            self.notes.push("Argo CD's last change isn't readable here".into());
        }
    }
}

/// The order of causes: what failed, then what nobody knows, then what may still
/// come right.
fn rank(health: Health) -> u8 {
    match health {
        Health::Degraded => 0,
        Health::Unknown => 1,
        Health::Progressing => 2,
        Health::Missing => 3,
        Health::Suspended => 4,
        Health::Healthy => 5,
    }
}

/// `Deployment a, Deployment b, Deployment c and 2 more`.
fn named(keys: &[&MemberKey]) -> String {
    let mut names: Vec<String> = keys.iter().take(NAMED).map(ToString::to_string).collect();
    if keys.len() > NAMED {
        names.push(format!("{} more", keys.len() - NAMED));
    }
    let last = names.pop().unwrap_or_default();
    if names.is_empty() { last } else { format!("{} and {last}", names.join(", ")) }
}
