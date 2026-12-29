//! One state for Argo CD's objects and Flux's alike: the first rule that holds.
//!
//! Every time in it is the object's own, never when it was first seen here. So
//! the same objects are judged again as time goes by, with nothing read, and
//! come out the same whenever somebody began to look. That one waits for another
//! is seen from the others that were read, and nothing is read for it.

use std::collections::HashMap;
use std::fmt;

use overterm_kube_rows::time;

use crate::message;
use crate::object::{Application, Condition, Flux, Key, Object, Own, Role};
use crate::revision::{all_shown, shown};

/// How an object is, what needs a person first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum State {
    Failed,
    /// It waits for another that isn't well.
    Blocked,
    /// It has been at it for too long.
    Stuck,
    /// The cluster isn't as git has it, and nothing will change that by itself.
    Drift,
    Progressing,
    /// A person stopped it.
    Paused,
    Ready,
    Unknown,
}

impl State {
    pub const ALL: [Self; 8] = [
        Self::Failed,
        Self::Blocked,
        Self::Stuck,
        Self::Drift,
        Self::Progressing,
        Self::Paused,
        Self::Ready,
        Self::Unknown,
    ];

    /// Whether to ask why.
    pub fn is_problem(self) -> bool {
        matches!(self, Self::Failed | Self::Blocked | Self::Stuck)
    }
}

/// `Failed`.
impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub state: State,
    /// Why, in one short line.
    pub why: String,
    /// Since when, by the object's own times.
    pub since: Option<i64>,
    pub tags: Vec<Tag>,
}

/// What is worth saying beside a state, and is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tag {
    /// Synced by hand, which somebody chose.
    Manual,
    SeveralSources,
    /// One of its sources has only values for the others.
    ValuesFromRepository,
    /// The sync of an older revision failed, then.
    LastSyncFailed(Option<i64>),
    /// What it was when it was paused.
    Last(String),
    /// Its controller isn't well, so what it says may be old.
    MayBeStale,
    /// Argo CD last looked at it so many seconds before it was read.
    NotReconciledFor(i64),
}

impl Tag {
    pub fn said(&self, now: i64) -> String {
        match self {
            Self::Manual => "manual".into(),
            Self::SeveralSources => "several sources".into(),
            Self::ValuesFromRepository => "values from a repository".into(),
            Self::LastSyncFailed(Some(at)) => format!("last sync failed {} ago", age(now, *at)),
            Self::LastSyncFailed(None) => "last sync failed".into(),
            Self::Last(state) => format!("last: {state}"),
            Self::MayBeStale => "may be stale".into(),
            Self::NotReconciledFor(seconds) => {
                format!("not reconciled for {}", time::said(*seconds))
            }
        }
    }
}

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
/// An Argo CD operation that runs for longer is stuck.
const OPERATION: i64 = 10 * MINUTE;
/// How often Argo CD looks at an Application, where nobody changed that.
const RECONCILE: i64 = 3 * MINUTE;
/// Flux is stuck after twice its interval, and no sooner than this.
const STUCK: i64 = 5 * MINUTE;
/// How soon Flux looks at a change.
const NOTICED: i64 = MINUTE;
/// How far a chain of dependencies is followed.
const LINKS: usize = 5;

/// The others that were read, each by its key.
#[derive(Clone, Debug, Default)]
pub struct Peers<'a>(HashMap<&'a Key, &'a Object>);

impl<'a> Peers<'a> {
    pub fn of(objects: impl IntoIterator<Item = &'a Object>) -> Self {
        Self(objects.into_iter().map(|object| (&object.key, object)).collect())
    }

    pub fn get(&self, key: &Key) -> Option<&'a Object> {
        self.0.get(key).copied()
    }

    /// In no order.
    pub fn iter(&self) -> impl Iterator<Item = &'a Object> {
        self.0.values().copied()
    }
}

impl Verdict {
    /// How `object` is at `now`, in milliseconds since 1970.
    pub fn of(object: &Object, now: i64, peers: &Peers) -> Self {
        let mut verdict = match &object.own {
            Own::Application(app) => application(object, app, now),
            Own::ApplicationSet => application_set(object),
            Own::Flux(flux) => flux_object(object, flux, now, peers),
        };
        // The messages it quotes may be long, and have lines.
        verdict.why = message::line(&verdict.why);
        if object.key.role == Role::Application {
            verdict.tags.extend((object.sources.len() > 1).then_some(Tag::SeveralSources));
            let has_values = object.sources.iter().any(|source| source.values_for.is_some());
            verdict.tags.extend(has_values.then_some(Tag::ValuesFromRepository));
        }
        verdict
    }

    fn new(state: State, why: impl Into<String>, since: Option<i64>) -> Self {
        Self { state, why: why.into(), since, tags: Vec::new() }
    }
}

/// How long ago; none for what is yet to come by this computer's clock.
pub(crate) fn age(now: i64, then: i64) -> String {
    time::said(now.saturating_sub(then).max(0) / SECOND)
}

/// `: ` and the text, where there is one.
fn more(text: Option<&String>) -> String {
    text.map(|text| format!(": {text}")).unwrap_or_default()
}

fn application(object: &Object, app: &Application, now: i64) -> Verdict {
    let mut tags = Vec::new();
    if !app.syncs_itself() {
        tags.push(Tag::Manual);
    }
    let unseen = app.reconciled.map_or(0, |at| object.read_at.saturating_sub(at));
    if unseen > 3 * RECONCILE {
        tags.push(Tag::NotReconciledFor(unseen / SECOND));
    }
    let verdict = unwell(object, app).unwrap_or_else(|| {
        let failed = app.operation.as_ref().filter(|operation| operation.has_failed());
        if let Some(old) = failed.filter(|_| !is_of_wanted(object, app)) {
            tags.push(Tag::LastSyncFailed(old.finished));
        }
        syncing(object, app, now)
    });
    Verdict { tags, ..verdict }
}

impl Application {
    fn syncs_itself(&self) -> bool {
        self.auto_sync.is_some_and(|auto| auto.is_on)
    }
}

/// Whether the last operation was for what git has now.
fn is_of_wanted(object: &Object, app: &Application) -> bool {
    let wanted = &object.revisions.wanted;
    !wanted.is_empty() && app.operation.as_ref().is_some_and(|last| last.revisions == *wanted)
}

/// What Argo CD says is wrong with an Application, whatever its sync does.
fn unwell(object: &Object, app: &Application) -> Option<Verdict> {
    if let Some(error) = object.conditions.iter().find(|has| has.kind.ends_with("Error")) {
        let why = format!("{}{}", error.kind, more(error.message.as_ref()));
        return Some(Verdict::new(State::Failed, why, error.since));
    }
    let what = match (app.health.as_deref()?, app.sync.as_deref()) {
        ("Degraded", _) => "Degraded",
        ("Missing", Some("Synced")) => "Missing while Synced",
        _ => return None,
    };
    let why = format!("{what}{}", more(app.health_message.as_ref()));
    Some(Verdict::new(State::Failed, why, None))
}

fn syncing(object: &Object, app: &Application, now: i64) -> Verdict {
    let operation = app.operation.as_ref();
    let is_auto = app.syncs_itself();
    let is_of_wanted = is_of_wanted(object, app);
    let wanted = all_shown(&object.revisions.wanted);
    let is_out_of_sync = app.sync.as_deref() == Some("OutOfSync");
    let running = operation.filter(|operation| operation.phase == "Running");

    if let Some(failed) = operation.filter(|operation| operation.has_failed() && is_of_wanted) {
        // It tries a commit once, or as often as it is told to.
        let what = match is_auto && app.retry_limit.is_none() {
            true => format!("auto-sync failed for {wanted} and won't retry it"),
            false => format!("sync failed for {wanted}"),
        };
        let why = format!("{what}{}", more(failed.message.as_ref()));
        return Verdict::new(State::Failed, why, failed.finished);
    }
    if let Some(again) = running.filter(|operation| operation.retries > 0) {
        let attempt = again.retries.saturating_add(1);
        let why = format!("retrying (attempt {attempt}){}", more(again.message.as_ref()));
        return Verdict::new(State::Failed, why, again.started);
    }
    let ending = operation.filter(|operation| operation.phase == "Terminating");
    if let Some(long) = running.or(ending)
        && let Some(started) = long.started
        && now.saturating_sub(started) > OPERATION
    {
        let doing = if running.is_some() { "syncing" } else { "terminating" };
        let why = format!("{doing} {}{}", age(now, started), more(long.message.as_ref()));
        return Verdict::new(State::Stuck, why, long.started);
    }
    if is_out_of_sync && let Some(drift) = drift(object, app, now, is_of_wanted, &wanted) {
        return drift;
    }

    if app.health.as_deref() == Some("Progressing") {
        let why = format!("Progressing{}", more(app.health_message.as_ref()));
        return Verdict::new(State::Progressing, why, None);
    }
    if let Some(running) = running {
        let mut words = vec!["syncing".to_owned(), all_shown(&running.revisions)];
        words.extend(running.started.map(|started| age(now, started)));
        words.retain(|word| !word.is_empty());
        return Verdict::new(State::Progressing, words.join(" "), running.started);
    }
    if is_out_of_sync {
        let why = format!("auto-sync on, syncing {} soon", or_new(&wanted));
        return Verdict::new(State::Progressing, why, None);
    }
    match (app.sync.as_deref(), app.health.as_deref()) {
        (Some("Synced"), Some("Healthy") | None) => {
            Verdict::new(State::Ready, "Synced, Healthy", None)
        }
        (Some("Synced"), Some("Suspended")) => {
            Verdict::new(State::Ready, "Synced, Suspended", None)
        }
        (Some("Unknown"), _) => {
            let why = "Argo CD can't compare it with its source (sync Unknown)";
            Verdict::new(State::Unknown, why, None)
        }
        (None, None) => Verdict::new(State::Unknown, "Argo CD says nothing of it yet", None),
        (sync, health) => {
            let words: Vec<&str> = [sync, health].into_iter().flatten().collect();
            Verdict::new(State::Unknown, words.join(", "), None)
        }
    }
}

/// Why nothing will bring an Application that is out of sync back to what git
/// has; `None` where something may.
fn drift(
    object: &Object,
    app: &Application,
    now: i64,
    is_of_wanted: bool,
    wanted: &str,
) -> Option<Verdict> {
    let drift = |why: String, since| Some(Verdict::new(State::Drift, why, since));
    let to_prune = object.managed.as_ref().map_or(0, |managed| managed.to_prune);
    if to_prune > 0 && !app.auto_sync.is_some_and(|auto| auto.prunes) {
        let need = if to_prune == 1 { "resource needs" } else { "resources need" };
        return drift(format!("{to_prune} {need} pruning; prune is off"), None);
    }
    if !app.syncs_itself() {
        return drift("OutOfSync, auto-sync off".into(), None);
    }
    let last = app.operation.as_ref();
    if last.is_some_and(|last| last.phase == "Running") {
        return None;
    }
    let finished = last.and_then(|last| last.finished);
    if is_of_wanted {
        last.filter(|last| last.phase == "Succeeded")?;
        let because = match app.auto_sync.is_some_and(|auto| auto.heals) {
            true => "a difference Argo CD doesn't ignore",
            false => "self-heal is off, or a difference isn't ignored",
        };
        return drift(format!("OutOfSync after syncing {wanted}: {because}"), finished);
    }
    let since = finished.or(object.created);
    if since.is_some_and(|since| now.saturating_sub(since) <= RECONCILE) {
        return None;
    }
    drift(format!("auto-sync on, not started for {}", or_new(wanted)), since)
}

fn or_new(revision: &str) -> &str {
    if revision.is_empty() { "the new revision" } else { revision }
}

fn application_set(object: &Object) -> Verdict {
    let is_true = |kind| object.condition(kind).filter(|condition| condition.is_true());
    if let Some(error) = is_true("ErrorOccurred") {
        let why = error.message.as_ref().or(error.reason.as_ref());
        let why = why.map_or("ErrorOccurred", |why| why);
        return Verdict::new(State::Failed, why, error.since);
    }
    if let Some(rollout) = is_true("RolloutProgressing") {
        let why = rollout.message.as_deref().unwrap_or("rolling out");
        return Verdict::new(State::Progressing, why, rollout.since);
    }
    match is_true("ResourcesUpToDate") {
        Some(done) => Verdict::new(State::Ready, "its Applications are up to date", done.since),
        None => Verdict::new(State::Unknown, "no condition yet", None),
    }
}

/// What one of Flux's objects takes from, the nearest first: a HelmRelease its
/// chart, which it names or which is made for it from its template, and that
/// one's source; any other its source.
pub fn upstream(object: &Object) -> Vec<Key> {
    let Some(flux) = object.flux() else { return Vec::new() };
    if object.key.role != Role::HelmRelease {
        return flux.source.iter().cloned().collect();
    }
    if let Some(chart) = &flux.chart {
        return vec![chart.clone()];
    }
    let Some(source) = &flux.source else { return Vec::new() };
    let namespace = object.key.namespace.as_deref().unwrap_or_default();
    let made = format!("{namespace}-{}", object.key.name);
    vec![Key::new(Role::HelmChart, source.namespace.as_deref(), &made), source.clone()]
}

fn flux_object(object: &Object, flux: &Flux, now: i64, peers: &Peers) -> Verdict {
    let ready = object.condition("Ready");
    let applied = object.revisions.applied.first().map(|revision| shown(revision));
    // Whatever its conditions say.
    if let Some(suspended) = &flux.suspended {
        return paused(flux, suspended, ready, applied, now);
    }
    if let Some(blocked) = blocked(object, ready, peers) {
        return blocked;
    }
    if let Some(failed) = failed(object, ready) {
        return failed;
    }

    let reconciling = object.condition("Reconciling").filter(|condition| condition.is_true());
    if let Some(long) = reconciling
        && let Some(since) = long.since
        && now.saturating_sub(since) > flux.interval.unwrap_or(0).saturating_mul(2).max(STUCK)
    {
        let why = format!("reconciling for {}{}", age(now, since), more(long.message.as_ref()));
        return Verdict::new(State::Stuck, why, long.since);
    }

    let fetched = untried(object, peers);
    if let Some((revision, updated)) = &fetched
        && let Some(updated) = updated
    {
        let interval = flux.interval.unwrap_or(0);
        let patience = interval.saturating_add(flux.retry_interval.unwrap_or(interval));
        if now.saturating_sub(*updated) > patience {
            let release = object.revisions.release.as_ref();
            let now_there = match object.key.role {
                Role::HelmRelease => release
                    .and_then(|release| release.chart_version.as_ref())
                    .map(|version| format!("; {version} deployed")),
                _ => applied.map(|applied| format!("; {applied} applied")),
            };
            let now_there = now_there.unwrap_or_default();
            let why = format!("fetched {}, not applied{now_there}", shown(revision));
            return Verdict::new(State::Drift, why, Some(*updated));
        }
    }

    if let Some(reconciling) = reconciling {
        let why = format!("reconciling{}", more(reconciling.message.as_ref()));
        return Verdict::new(State::Progressing, why, reconciling.since);
    }
    if let Some(ready) = ready.filter(|ready| ready.status == "Unknown") {
        let why = ready.message.as_ref().or(ready.reason.as_ref());
        return Verdict::new(
            State::Progressing,
            why.map_or("Ready Unknown", |why| why),
            ready.since,
        );
    }
    if let Some((revision, updated)) = fetched {
        let why = format!("fetched {}, applying it", shown(&revision));
        return Verdict::new(State::Progressing, why, updated);
    }
    // Its controller hasn't looked at the last change yet.
    let (made, seen) = (object.generation, object.observed_generation);
    let lag = made.zip(seen).filter(|(made, seen)| (0..*made).contains(seen));
    if let Some((made, seen)) = lag {
        let changed = object.spec_changed;
        return match changed.is_some_and(|changed| now.saturating_sub(changed) <= NOTICED) {
            true => {
                let why = "Flux is looking at its latest change";
                Verdict::new(State::Progressing, why, changed)
            }
            false => {
                let why = format!("not yet looked at (generation {made}, last looked at {seen})");
                Verdict::new(State::Unknown, why, changed)
            }
        };
    }
    let Some(ready) = ready.filter(|ready| ready.is_true()) else {
        return Verdict::new(State::Unknown, "no Ready condition yet", None);
    };
    let release = object.revisions.release.as_ref();
    let why = match object.key.role {
        Role::Kustomization => applied.map(|applied| format!("applied {applied}")),
        Role::HelmRelease => release
            .and_then(|release| release.chart_version.as_ref())
            .map(|version| format!("{version} deployed")),
        _ => artifact(flux).map(|revision| format!("fetched {revision}")),
    };
    Verdict::new(State::Ready, why.unwrap_or_else(|| "Ready".into()), ready.since)
}

/// The revision a source holds, as it is shown.
fn artifact(flux: &Flux) -> Option<String> {
    Some(shown(flux.artifact.as_ref()?.revision.as_ref()?))
}

fn paused(
    flux: &Flux,
    suspended: &crate::object::Suspension,
    ready: Option<&Condition>,
    applied: Option<String>,
    now: i64,
) -> Verdict {
    let before = ready.and_then(|ready| {
        if ready.is_false() {
            return Some(ready.reason.clone().unwrap_or_else(|| "Ready False".into()));
        }
        let what = applied.or_else(|| artifact(flux));
        ready.is_true().then(|| format!("Ready {}", what.unwrap_or_default()).trim_end().into())
    });
    let mut why = "suspended".to_owned();
    if let Some(at) = suspended.at {
        why += &format!(" {} ago", age(now, at));
    }
    if let Some(by) = &suspended.by {
        why += &format!(" by {by}");
    }
    let verdict = Verdict::new(State::Paused, why, suspended.at);
    Verdict { tags: before.map(Tag::Last).into_iter().collect(), ..verdict }
}

/// Whether what it takes from, or waits for, isn't well: whatever reason it gives
/// itself.
fn blocked(object: &Object, ready: Option<&Condition>, peers: &Peers) -> Option<Verdict> {
    for key in upstream(object) {
        let Some(peer) = peers.get(&key) else { continue };
        let unwell = |kind, is: fn(&Condition) -> bool| peer.condition(kind).filter(|has| is(has));
        let not_ready = unwell("Ready", Condition::is_false);
        let stalled = unwell("Stalled", Condition::is_true);
        let is_paused = peer.flux().is_some_and(|flux| flux.suspended.is_some());
        if is_paused || (not_ready.is_none() && stalled.is_none()) {
            continue;
        }
        let conditions = [peer.condition("Ready"), peer.condition("Stalled")];
        let mut conditions = conditions.into_iter().flatten();
        let cause = conditions.clone().find_map(|condition| condition.reason.as_ref());
        let cause = cause.or(peer.last_error.as_ref()).map_or("not Ready", |cause| cause);
        let what = if key.role == Role::HelmChart { "chart" } else { "source" };
        let since = conditions.find_map(|condition| condition.since);
        let why = format!("{what} {}: {cause}", key.name);
        return Some(Verdict::new(State::Blocked, why, since));
    }
    let waits = ready.filter(|ready| ready.is_false() && ready.waits())?;
    let why = chain(object, peers)
        .unwrap_or_else(|| format!("dependency not ready{}", more(waits.message.as_ref())));
    Some(Verdict::new(State::Blocked, why, waits.since))
}

impl Condition {
    fn waits(&self) -> bool {
        self.reason.as_deref() == Some("DependencyNotReady")
    }
}

/// `dependency acme-infra ← cert-manager: HealthCheckFailed`: the first that
/// isn't ready, and the one that waits for, as far as they were read. `None`
/// where none was.
fn chain(object: &Object, peers: &Peers) -> Option<String> {
    let mut links = vec![object];
    let mut cause = None;
    while cause.is_none() && links.len() <= LINKS {
        let waited_for = links[links.len() - 1].flux().map_or(&[][..], |flux| &flux.depends_on);
        let mut waited_for = waited_for.iter().filter_map(|key| peers.get(key));
        let next = waited_for
            .find(|peer| !peer.condition("Ready").is_some_and(Condition::is_true))
            .filter(|next| links.iter().all(|link| link.key != next.key));
        let Some(next) = next else { break };
        links.push(next);
        let ready = next.condition("Ready");
        if !ready.is_some_and(Condition::waits) {
            let is_paused = next.flux().is_some_and(|flux| flux.suspended.is_some());
            let or_else = if is_paused { "suspended" } else { "not Ready" };
            cause = Some(ready.and_then(|ready| ready.reason.as_deref()).unwrap_or(or_else));
        }
    }
    let names: Vec<&str> = links[1..].iter().map(|link| &*link.key.name).collect();
    let cause = cause.unwrap_or("not ready");
    (!names.is_empty()).then(|| format!("dependency {}: {cause}", names.join(" ← ")))
}

fn failed(object: &Object, ready: Option<&Condition>) -> Option<Verdict> {
    let revisions = &object.revisions;
    let release = revisions.release.as_ref();
    let version = release.and_then(|release| release.chart_version.as_ref());
    let failed = |why: String, since| Some(Verdict::new(State::Failed, why, since));
    if let Some(ready) = ready.filter(|ready| ready.is_false()) {
        let reason = ready.reason.as_deref();
        let after = match reason {
            Some("RollbackSucceeded") => {
                let to = version.map(|version| format!(" to {version}")).unwrap_or_default();
                Some(format!("rolled back{to}"))
            }
            Some("UninstallSucceeded") => Some("uninstalled".into()),
            _ => None,
        };
        if let Some(after) = after.filter(|_| object.key.role == Role::HelmRelease) {
            let to = revisions.attempted.as_ref().map(|to| format!(" to {}", shown(to)));
            let why = format!("upgrade{} failed; {after}", to.unwrap_or_default());
            return failed(why, ready.since);
        }
        if object.key.role == Role::Kustomization
            && let (Some(tried), Some(applied)) = (&revisions.attempted, revisions.applied.first())
            && tried != applied
        {
            let reason = reason.map(|reason| format!(" ({reason})")).unwrap_or_default();
            let (tried, applied) = (shown(tried), shown(applied));
            return failed(format!("{tried} failed{reason}; {applied} still applied"), ready.since);
        }
        let why = object.last_error.as_deref().or(reason).unwrap_or("Ready False");
        return failed(why.into(), ready.since);
    }
    if let Some(stalled) = object.condition("Stalled").filter(|condition| condition.is_true()) {
        let why = format!("stalled{}", more(stalled.said().as_ref()));
        return failed(why, stalled.since);
    }
    let reconciling = object.condition("Reconciling");
    if let Some(again) = reconciling.filter(|condition| condition.is_retrying()) {
        let after = again.message.as_deref().unwrap_or("a failure");
        return failed(format!("retrying after: {after}"), again.since);
    }
    let status = release.and_then(|release| release.status.as_deref());
    if object.key.role == Role::HelmRelease && status == Some("failed") {
        let version = version.map(|version| format!("{version} ")).unwrap_or_default();
        let why = format!("{version}failed{}", more(object.last_error.as_ref()));
        return failed(why, ready.and_then(|ready| ready.since));
    }
    None
}

/// What the source of a Kustomization or a HelmRelease fetched, and when, where
/// that one hasn't tried it.
///
/// An OCI repository's revision is a tag and a digest, and the tag needn't be the
/// chart's version: so the digests are compared.
pub(crate) fn untried(object: &Object, peers: &Peers) -> Option<(String, Option<i64>)> {
    if !matches!(object.key.role, Role::Kustomization | Role::HelmRelease) {
        return None;
    }
    let source = upstream(object).into_iter().next()?;
    let artifact = peers.get(&source)?.flux()?.artifact.as_ref()?;
    let fetched = artifact.revision.as_ref()?;
    let tried = object.revisions.attempted.as_ref()?;
    let is_tried = match (object.key.role, source.role) {
        (Role::HelmRelease, Role::OciRepository) => {
            let (_, digest) = fetched.rsplit_once('@')?;
            digest == object.revisions.attempted_digest.as_ref()?
        }
        _ => fetched == tried,
    };
    (!is_tried).then(|| (fetched.clone(), artifact.updated))
}
