//! The health of what is in some namespaces, or in all: the objects of a few lists, each
//! asked for once and no longer than its bound, and the checks over them.
//!
//! - **An answer is taken apart as it comes**, and what the checks don't need is passed
//!   over: an environment's values, annotations, whatever else an object carries.
//! - **A check passes only where all of what it needs was read whole**, and otherwise says
//!   nothing. What couldn't be read is said.

use std::collections::{BTreeMap, HashSet, VecDeque};

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Discovery, Verb};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use serde_json::{Value, json};

use super::{Check, Finding, Looked, Owner, Severity, failed_runs, link, look, picked};
use super::{selects_none, slim, unanswered};
use crate::JSON;
use crate::log::answered;
use crate::object::{Link, asked, plural, text};
use crate::runs::{self, Run};

/// A list by its group and resource.
type Name = (&'static str, &'static str);

const PODS: Name = ("", "pods");
const SERVICES: Name = ("", "services");
const QUOTAS: Name = ("", "resourcequotas");
const DEPLOYMENTS: Name = ("apps", "deployments");
const STATEFUL_SETS: Name = ("apps", "statefulsets");
const DAEMON_SETS: Name = ("apps", "daemonsets");
const REPLICA_SETS: Name = ("apps", "replicasets");
const CRON_JOBS: Name = ("batch", "cronjobs");
const JOBS: Name = ("batch", "jobs");
const INGRESSES: Name = ("networking.k8s.io", "ingresses");
const BUDGETS: Name = ("policy", "poddisruptionbudgets");
const AUTOSCALERS: Name = ("autoscaling", "horizontalpodautoscalers");
const APPLICATIONS: Name = ("argoproj.io", "applications");
const READY: [Name; 5] = [
    APPLICATIONS,
    ("kustomize.toolkit.fluxcd.io", "kustomizations"),
    ("helm.toolkit.fluxcd.io", "helmreleases"),
    ("source.toolkit.fluxcd.io", "gitrepositories"),
    ("cert-manager.io", "certificates"),
];
/// Whoever makes something before what it makes.
const MAKERS: [&[Name]; 3] =
    [&[DEPLOYMENTS, STATEFUL_SETS, DAEMON_SETS, CRON_JOBS], &[REPLICA_SETS, JOBS], &[PODS]];

/// All that is read, in this order: never a Secret, never a ConfigMap.
fn all() -> impl Iterator<Item = Name> {
    let first = [
        PODS,
        DEPLOYMENTS,
        STATEFUL_SETS,
        DAEMON_SETS,
        CRON_JOBS,
        REPLICA_SETS,
        JOBS,
        SERVICES,
        INGRESSES,
        BUDGETS,
        AUTOSCALERS,
        QUOTAS,
    ];
    first.into_iter().chain(READY)
}

fn most(name: Name) -> usize {
    if name == PODS { 200 } else { 500 }
}

/// `pods`, `deployments.apps`.
fn said((group, resource): Name) -> String {
    if group.is_empty() { resource.into() } else { format!("{resource}.{group}") }
}

/// As many lists are asked for at once.
const AT_ONCE: usize = 4;

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The worst first.
    pub findings: Vec<Finding>,
    /// How many objects were looked at.
    pub checked: usize,
    /// What wasn't read, or not whole.
    pub notes: Vec<String>,
    /// The checks that had all they need.
    pub ran: Vec<Check>,
    /// How many of those found nothing.
    pub passed: usize,
}

impl Report {
    /// How many of Argo CD's and Flux's objects failed, and how many drifted or are stuck.
    pub fn deploys(&self) -> (usize, usize) {
        let count = |is: fn(&Finding) -> bool| self.findings.iter().filter(|it| is(it)).count();
        let failed = count(|it| it.check == Check::SyncFailed || it.is_flux_failing);
        (failed, count(|it| it.check == Check::Drifted))
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.findings.iter().filter(|it| it.check.severity() == severity).count()
    }

    /// The findings of each check, the worst check first.
    pub fn by_check(&self) -> impl Iterator<Item = (Check, &[Finding])> {
        self.findings.chunk_by(|a, b| a.check == b.check).map(|it| (it[0].check, it))
    }

    /// `3 problems, 12 warnings`, or that there is nothing.
    pub fn said(&self) -> String {
        let of = |severity, one| {
            let count = self.count(severity);
            (count > 0).then(|| plural(count, one))
        };
        let parts = [of(Severity::Error, "problem"), of(Severity::Warning, "warning")];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        if parts.is_empty() {
            return format!("No finding in {}", plural(self.checked, "object"));
        }
        parts.join(", ")
    }
}

/// What the checks need of an object beside what it says of itself.
#[derive(Debug)]
enum Kept {
    Nothing,
    /// Its labels.
    Pod(Value),
    /// Its type, its selector and its ports.
    Service(Value),
    /// Where it sends.
    Ingress(Value),
    /// Its uid.
    CronJob(Option<String>),
    /// The uid of who made it.
    Job(Vec<String>, Run),
}

#[derive(Debug)]
struct Fact {
    about: Link,
    looked: Looked,
    kept: Kept,
}

impl Fact {
    fn of(name: Name, object: &Value, now: i64) -> Self {
        let spec = &object["spec"];
        let uid = |it: &Value| text(&it["uid"]).map(Into::into);
        let kept = match name {
            PODS => Kept::Pod(json!({ "metadata": { "labels": object["metadata"]["labels"] } })),
            SERVICES => Kept::Service(json!({ "spec": {
                "type": spec["type"], "selector": spec["selector"], "ports": spec["ports"],
            } })),
            INGRESSES => Kept::Ingress(json!({ "spec": {
                "defaultBackend": spec["defaultBackend"], "rules": spec["rules"],
            } })),
            CRON_JOBS => Kept::CronJob(uid(&object["metadata"])),
            JOBS => {
                let owners = crate::object::each(&object["metadata"]["ownerReferences"]);
                Kept::Job(owners.filter_map(uid).collect(), Run::of(object))
            }
            _ => Kept::Nothing,
        };
        Self { about: link(object), looked: look(object, now), kept }
    }
}

#[derive(Debug, Default)]
struct List {
    facts: Vec<Fact>,
    /// Each namespace answered, and none was cut.
    is_whole: bool,
}

struct Read {
    name: Name,
    /// One of its objects: `Deployment`. A list's items don't say.
    kind: Kind,
    title: String,
    namespace: Option<String>,
}

/// Reads the lists once, and says what the checks found.
pub struct Checkup {
    scope: Scope,
    waits: VecDeque<Read>,
    out: Vec<(Request, Read)>,
    last: Request,
    lists: BTreeMap<Name, List>,
    notes: Vec<String>,
    report: Option<Report>,
}

impl Checkup {
    pub fn new(scope: Scope, discovery: &Discovery) -> Self {
        let mut waits = VecDeque::new();
        for name in all() {
            let mut served = discovery.kinds().iter();
            let served = served.find(|it| (it.kind.group.as_str(), &*it.kind.resource) == name);
            let Some(served) = served.filter(|it| it.verbs.has(Verb::List)) else { continue };
            for namespace in scope.reads(&served.kind) {
                waits.push_back(Read {
                    name,
                    kind: served.kind.clone(),
                    title: served.name.clone(),
                    namespace: namespace.map(Into::into),
                });
            }
        }
        let mut lists = BTreeMap::new();
        for read in &waits {
            lists.insert(read.name, List { is_whole: true, ..List::default() });
        }
        let last = Request::default();
        let (out, notes) = (Vec::new(), Vec::new());
        let report = waits.is_empty().then(Report::default);
        Self { scope, waits, out, last, lists, notes, report }
    }

    /// `None` until all of it was read.
    pub fn report(&self) -> Option<&Report> {
        self.report.as_ref()
    }

    pub fn next(&mut self, _: Now) -> Option<Step> {
        let read = self.waits.pop_front_if(|_| self.out.len() < AT_ONCE)?;
        let all = read.kind.path(read.namespace.as_deref());
        let ask = Ask { path: format!("{all}?limit={}", most(read.name)), accept: JSON };
        self.last = self.last.after();
        self.out.push((self.last, read));
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let Some(at) = self.out.iter().position(|it| it.0 == request) else { return };
        let read = self.out.swap_remove(at).1;
        let place = match (&read.namespace, read.kind.namespaced && !self.scope.is_all()) {
            (Some(namespace), _) => format!("namespace {namespace}"),
            (None, true) => "the namespaces picked".into(),
            (None, false) => "every namespace".into(),
        };
        let name = said(read.name);
        let note = match answered(heard) {
            Err(why) => Some(format!("The {name} in {place} couldn't be listed: {}", why.message)),
            Ok(answer) => match self.came(&read, answer, now.clock) {
                None => {
                    Some(format!("The {name} in {place} couldn't be read: the answer is no list."))
                }
                Some(true) => {
                    let most = most(read.name);
                    Some(format!("More than {most} {name} in {place}: only {most} were checked."))
                }
                Some(false) => None,
            },
        };
        if let Some(note) = note {
            self.notes.push(note);
            self.lists.entry(read.name).or_default().is_whole = false;
        }
        if self.out.is_empty() && self.waits.is_empty() {
            self.report = Some(self.reported());
            self.lists.clear();
        }
    }

    /// Whether there is more than came; `None` when it is no list.
    fn came(&mut self, read: &Read, answer: &[u8], now: i64) -> Option<bool> {
        let mut list: Value = slim::read(answer).filter(Value::is_object)?;
        let is_cut = text(&list["metadata"]["continue"]).is_some();
        let Value::Array(items) = list["items"].take() else { return None };
        let Kind { group, version, .. } = &read.kind;
        let version = if group.is_empty() { version.clone() } else { format!("{group}/{version}") };
        let into = self.lists.entry(read.name).or_default();
        for mut item in items {
            let namespace = item["metadata"]["namespace"].as_str();
            if !item.is_object() || !self.scope.includes(namespace) {
                continue;
            }
            item["kind"] = json!(read.title);
            item["apiVersion"] = json!(version);
            into.facts.push(Fact::of(read.name, &item, now));
        }
        Some(is_cut)
    }

    fn facts(&self, name: Name) -> &[Fact] {
        self.lists.get(&name).map_or(&[], |it| &it.facts)
    }

    fn is_whole(&self, name: Name) -> bool {
        self.lists.get(&name).is_some_and(|it| it.is_whole)
    }

    fn reported(&mut self) -> Report {
        let mut findings = Vec::new();
        let mut done: HashSet<Owner> = HashSet::new();
        for tier in MAKERS {
            let mut tiers = Vec::new();
            for fact in tier.iter().flat_map(|it| self.facts(*it)) {
                // One that is made by what wasn't read answers for its containers itself.
                let is_left = fact.looked.owner.as_ref().is_some_and(|it| done.contains(it));
                if !is_left {
                    findings.extend_from_slice(&fact.looked.containers);
                }
                tiers.push(Owner::itself(&fact.about));
            }
            done.extend(tiers);
        }
        findings.extend(
            self.lists.values().flat_map(|it| &it.facts).flat_map(|it| &it.looked.own).cloned(),
        );
        let has_services = !self.facts(SERVICES).is_empty();
        if self.is_whole(PODS) {
            findings.extend(self.without_pods());
        } else if self.lists.contains_key(&PODS) && has_services {
            let note = "What the Services select isn't checked: not every pod was read.";
            self.notes.push(note.into());
        }
        if self.is_whole(JOBS) {
            findings.extend(self.runs());
        }
        if self.is_whole(SERVICES) {
            findings.extend(self.ingresses());
        }
        Finding::sort(&mut findings);
        let ran: Vec<_> = Check::ALL.into_iter().filter(|it| self.has_run(*it)).collect();
        let is_passed = |check: &&Check| !findings.iter().any(|it| it.check == **check);
        let passed = ran.iter().filter(is_passed).count();
        let checked = self.lists.values().map(|it| it.facts.len()).sum();
        Report { findings, checked, notes: std::mem::take(&mut self.notes), ran, passed }
    }

    /// The Services that pick none of the pods.
    fn without_pods(&self) -> Vec<Finding> {
        // Of thousands of Services each looks at its own namespace's pods only.
        let mut pods: BTreeMap<Option<&str>, Vec<&Value>> = BTreeMap::new();
        for fact in self.facts(PODS) {
            if let Kept::Pod(pod) = &fact.kept {
                pods.entry(fact.about.namespace.as_deref()).or_default().push(pod);
            }
        }
        let one = |fact: &Fact| {
            let Kept::Service(service) = &fact.kept else { return None };
            let selector = picked(service)?;
            // One that can't be read selects who knows what.
            asked(selector)?;
            let mut its = pods.get(&fact.about.namespace.as_deref()).into_iter().flatten();
            let is_answered = its.any(|pod| crate::object::picks(selector, pod));
            (!is_answered).then(|| selects_none(&fact.about, selector))
        };
        self.facts(SERVICES).iter().filter_map(one).collect()
    }

    fn runs(&self) -> Vec<Finding> {
        let mut by_uid: BTreeMap<&str, Vec<Run>> = BTreeMap::new();
        for fact in self.facts(JOBS) {
            if let Kept::Job(owners, run) = &fact.kept {
                for owner in owners {
                    by_uid.entry(owner).or_default().push(run.clone());
                }
            }
        }
        let one = |fact: &Fact| {
            let Kept::CronJob(Some(uid)) = &fact.kept else { return None };
            let mut runs = by_uid.get(&**uid)?.clone();
            runs::sort(&mut runs);
            failed_runs(&fact.about, &runs)
        };
        self.facts(CRON_JOBS).iter().filter_map(one).collect()
    }

    fn ingresses(&self) -> Vec<Finding> {
        let mut services = BTreeMap::new();
        for fact in self.facts(SERVICES) {
            if let Kept::Service(service) = &fact.kept {
                services.insert((fact.about.namespace.as_deref(), &*fact.about.name), service);
            }
        }
        let one = |fact: &Fact| {
            let Kept::Ingress(ingress) = &fact.kept else { return Vec::new() };
            let namespace = fact.about.namespace.as_deref();
            unanswered(ingress, &fact.about, |name| services.get(&(namespace, name)).copied())
        };
        self.facts(INGRESSES).iter().flat_map(one).collect()
    }

    /// Whether all that `check` needs was read whole.
    fn has_run(&self, check: Check) -> bool {
        let whole = |names: &[Name]| names.iter().all(|it| self.is_whole(*it));
        // One that isn't served has nothing in it to look at.
        let or_none = |names: &[Name]| {
            names.iter().all(|it| self.is_whole(*it) || !self.lists.contains_key(it))
        };
        match check {
            Check::NoReadinessProbe
            | Check::NoLivenessProbe
            | Check::NoRequests
            | Check::NoLimits
            | Check::LatestImage => whole(&[PODS]) && MAKERS.iter().all(|it| or_none(it)),
            Check::SelectsNoPod => whole(&[PODS, SERVICES]),
            Check::MissingService | Check::MissingPort => whole(&[SERVICES, INGRESSES]),
            Check::NoDisruption => whole(&[BUDGETS]),
            Check::AtMaximum => whole(&[AUTOSCALERS]),
            Check::QuotaUsedUp => whole(&[QUOTAS]),
            Check::Restarted | Check::Pending => whole(&[PODS]),
            Check::RunsFailed => whole(&[CRON_JOBS, JOBS]),
            Check::NotReady => or_none(&READY) && READY.into_iter().any(|it| self.is_whole(it)),
            Check::SyncFailed | Check::Drifted => whole(&[APPLICATIONS]),
        }
    }
}
