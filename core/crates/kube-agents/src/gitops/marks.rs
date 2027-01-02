//! Argo CD's apps by the marks it leaves on their objects, where no Application here says
//! them: the workloads' rows, then the few objects that may not be well themselves.
//!
//! That nothing is marked is said only where everything was looked at.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use overterm_bridge::{Call, ToolError};
use overterm_kube_gitops::above::{Above, When};
use overterm_kube_gitops::app::{App, AppKey, Member, MemberKey};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::{Beside, Marks, Reason};
use overterm_kube_gitops::health::{Health, Kind};
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::lists::{self, Looked, Pace, looked_in};
use overterm_kube_gitops::reading::Reading;
use overterm_kube_gitops::section::{Read as Of, Row, Section};
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::{Kind as ApiKind, escaped};
use overterm_kube_rows::list::List;
use overterm_kube_rows::scope::Scope;

use super::{Listed, Wanted, by_state, joined, within};
use crate::place::{Place, is_name};
use crate::reads::{Failed, Read};
use crate::text::{age, plural};

/// So many objects are asked for by themselves, for so long.
const GETS: usize = 20;
const GETTING: Duration = Duration::from_secs(20);
/// So many apps have a line.
const LINES: usize = 100;

const HEALTH: &str = "Health is Argo CD's built-in rules applied to what is here (custom health checks configured \
     in Argo CD aren't known): Failed is its Degraded, Paused its Suspended, Ready its Healthy; \
     an app none of whose workloads was read is Unknown, never Ready.";

#[derive(Default)]
pub(super) struct Told {
    pub lines: Vec<String>,
    /// For the end of the answer.
    pub hint: Option<String>,
}

/// What was read.
pub(super) struct Found {
    pub apps: Apps,
    pub reading: Reading,
    settled: usize,
    pub notes: Vec<String>,
    /// An app may be run by a Rollout that nobody saw.
    are_rollouts_unread: bool,
}

impl Place {
    /// `is_only`: nothing but these apps is asked for.
    pub(super) fn marked(
        &self,
        call: &Call,
        discovery: &Discovery,
        listed: &Listed,
        is_only: bool,
        wanted: &Wanted,
    ) -> Result<Told, ToolError> {
        let is_needed = matches!(listed.marks(discovery, &Apps::default()), Marks::All(_));
        if !is_needed {
            if !is_only {
                return Ok(Told::default());
            }
            if let Listed::Unsaid | Listed::Cut(_) = listed {
                let why = match listed {
                    Listed::Cut(why) => why,
                    _ => "weren't all read",
                };
                let line = format!(
                    "Argo CD's Applications are served here and {why}: which marked apps have \
                     none here can't be told. The GitOps section on the Kubernetes page says it \
                     (it reads every Application's name)."
                );
                return Ok(Told { lines: vec![line], hint: None });
            }
        }
        let found = self.look_for_marks(call, discovery)?;
        let marks = listed.marks(discovery, &found.apps);
        let lines = self.say(&found, &marks, listed, is_only, wanted);
        Ok(Told { lines, hint: None })
    }

    pub(super) fn look_for_marks(
        &self,
        call: &Call,
        discovery: &Discovery,
    ) -> Result<Found, ToolError> {
        let mut looked = looked_in(discovery);
        looked.retain(|it| it.kind.may_hide());
        let client = self.client();
        let mut read: Vec<(Kind, Follow)> = Vec::new();
        let may = &self.settings().accessible_namespaces;
        for (kind, follow) in lists::follow(&looked, &self.scope, Pace::Seldom, 0, 0) {
            let first = self.listed(call, &client, follow)?;
            let again = lists::instead(&first, may, 0);
            let follow = match again {
                Some(again) => self.listed(call, &client, again)?,
                None => first,
            };
            read.push((kind, follow));
        }
        let of = read.iter().map(|(kind, follow)| (kind, follow));
        let reading = Reading::of(&self.scope, &looked, of);

        let mut members = Vec::new();
        for (kind, follow) in &read {
            let Some(rows) = follow.list().rows() else { continue };
            let rows = rows.iter().filter(|it| self.scope.includes(it.id().namespace));
            members
                .extend(rows.filter_map(|it| Member::of_row(kind, it.row(), it.list().columns())));
        }
        let mut apps = Apps::default();
        apps.merge(members, &[]);
        let (settled, notes) = self.settle(call, &looked, &mut apps)?;
        let are_rollouts_unread = looked.iter().filter(|it| it.kind == Kind::Rollout).any(|it| {
            let list = read.iter().find(|(kind, _)| *kind == it.kind).map(|it| it.1.list());
            let is_whole = |list: &List| {
                let rows = list.rows();
                rows.is_some_and(|it| !it.is_cut())
                    && !list.is_refused()
                    && list.refused().next().is_none()
                    && covers(list.scope(), &self.scope)
            };
            !list.is_some_and(is_whole)
        });
        Ok(Found { apps, reading, settled, notes, are_rollouts_unread })
    }

    /// Follows a list until it is there or won't be.
    pub(super) fn listed(
        &self,
        call: &Call,
        client: &overterm_kube::Client,
        follow: Follow,
    ) -> Result<Follow, ToolError> {
        let kind = follow.list().kind().clone();
        let scope = follow.list().scope().clone();
        let none = move || Follow::new(List::new(kind.clone(), scope.clone()), 0);
        let (kept, runs) = client.follow(follow, || {});
        kept.with(|it, now| it.look(true, now));
        let nothing = none();
        let read = self.runs(call, (kept, runs), |it| {
            let list = it.list();
            let is_over = list.rows().is_some() || list.is_refused() || it.stopped().is_some();
            is_over.then(|| std::mem::replace(it, none()))
        });
        match read {
            Ok(follow) => Ok(follow),
            Err(why @ Failed::GivenUp(_)) => Err(why.into()),
            // One whose list never came says so itself.
            Err(_) => Ok(nothing),
        }
    }

    /// Asks for what may not be well, what Argo CD changed last first.
    fn settle(
        &self,
        call: &Call,
        looked: &[Looked],
        apps: &mut Apps,
    ) -> Result<(usize, Vec<String>), ToolError> {
        let members = apps.iter().flat_map(|app| &app.members);
        let mut doubtful: Vec<Member> = members
            .filter(|it| it.key.kind.may_hide() && it.marks.is_argo_marked())
            .filter(|it| it.finding.as_ref().and_then(|it| it.health) != Some(Health::Healthy))
            .cloned()
            .collect();
        doubtful.sort_by_cached_key(|it| {
            let at = it.marks.argo_changed.or(it.created).unwrap_or(i64::MIN);
            (std::cmp::Reverse(at), it.key.clone())
        });
        let clock = self.ways.clock();
        let until = clock.now().since + GETTING;
        let (mut settled, mut failed, mut asked) = (Vec::new(), 0, 0);
        for member in doubtful.iter().take(GETS) {
            if clock.now().since >= until {
                break;
            }
            asked += 1;
            let list = looked.iter().find(|it| it.kind == member.key.kind);
            let Some(list) = list.and_then(|it| it.list.as_ref()) else { continue };
            match self.workload(call, list, &member.key) {
                Ok(object) => settled.push(member.clone().settled(object, None)),
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(_) => failed += 1,
            }
        }
        let count = settled.len();
        apps.merge(settled, &[]);

        let mut notes = Vec::new();
        let left = &doubtful[asked..];
        let rollouts = left.iter().filter(|it| it.key.kind == Kind::Rollout).count();
        let why = format!(" (an agent reads {GETS} objects at most)");
        if rollouts > 0 {
            let (whose, says) = match rollouts {
                1 => ("1 Argo Rollout's phase".to_owned(), "its app says"),
                _ => (format!("{rollouts} Argo Rollouts' phases"), "their apps say"),
            };
            notes.push(format!("{whose} not read{why}: {says} Unknown."));
        }
        let others = left.len() - rollouts;
        if others > 0 {
            let rows = if others == 1 { "its row" } else { "their rows" };
            let workloads = plural(others, "workload");
            notes.push(format!(
                "{workloads} not ready by {rows} not settled by Argo CD's rule{why}."
            ));
        }
        if failed > 0 {
            let rows = if failed == 1 { "its row" } else { "their rows" };
            notes.push(format!("{} couldn't be read: from {rows}.", plural(failed, "object")));
        }
        Ok((count, notes))
    }

    fn workload(&self, call: &Call, list: &ApiKind, key: &MemberKey) -> Read<Workload> {
        let namespace = key.namespace.as_deref();
        if !is_name(&key.name) || !namespace.is_none_or(is_name) {
            return Err(Failed::Said("its name is none".into()));
        }
        let path = format!("{}/{}", list.path(namespace), escaped(&key.name));
        let answer = self.get(call, Ask { path, accept: overterm_kube_detail::JSON })?;
        let object = Workload::read(&answer).ok().flatten();
        let object = object.filter(|it| {
            (&it.kind, &it.namespace, &it.name) == (&key.kind, &key.namespace, &key.name)
        });
        object.ok_or_else(|| Failed::Said("the answer isn't what was asked for".into()))
    }

    fn say(
        &self,
        found: &Found,
        marks: &Marks,
        listed: &Listed,
        is_only: bool,
        wanted: &Wanted,
    ) -> Vec<String> {
        let context = &self.context.name;
        let Found { apps, reading, .. } = found;
        let is_probable = apps.is_probable() && apps.iter().next().is_some();
        let source = source(found);
        let section = Section::of(&Of {
            objects: &[],
            lists: &[],
            refused: &HashSet::new(),
            apps,
            marks,
            scope: &self.scope,
            now: self.now(),
        });
        let above = Above {
            context,
            served: &[],
            objects: When::Never,
            apps,
            marks,
            reading,
            marks_read: Some(self.now()),
            section: &section,
            now: self.now(),
        };
        let ended = |line: String| if line.ends_with('.') { line } else { line + "." };
        let mut notes: Vec<_> = above.notes().into_iter().map(ended).collect();
        notes.extend(found.notes.iter().cloned());
        notes.extend(left_out(apps));

        if *marks == Marks::Nothing {
            let count = apps.iter().count();
            let line = if count == 0 {
                match reading.is_whole() {
                    true => format!(
                        "Argo CD's Applications are read here (k8s_gitops lists them), and none \
                         of the workloads carries a mark. {}",
                        reading.nothing()
                    ),
                    false => ended(reading.nothing()),
                }
            } else if is_probable {
                let these = match count {
                    1 => "the 1 app grouped by app.kubernetes.io/instance is".to_owned(),
                    _ => format!("the {count} apps grouped by app.kubernetes.io/instance are"),
                };
                format!(
                    "No object read carries Argo CD's tracking id or its instance label: {these} \
                     only probably Argo CD's — a label Helm and kustomize set too —, so beside \
                     the Applications read here none is listed, nor said to lack one."
                )
            } else {
                let apps = plural(count, "app");
                format!(
                    "Every marked app read here ({apps}) has an Application of its name here: \
                     k8s_gitops lists them."
                )
            };
            return vec![source, line];
        }

        let is_all_listed = matches!(listed, Listed::All(_));
        let rows = section.rows.iter().filter_map(|row| {
            let app = apps.get(row.of.app()?)?.clone();
            Some(Shown::of(row.clone(), app, found.are_rollouts_unread))
        });
        let mut shown: Vec<_> = rows.collect();
        // One that became Unknown isn't where it was.
        shown.sort_by_key(|it| it.state);
        if shown.is_empty() {
            let nothing = above.nothing().unwrap_or_else(|| {
                "No marked app is said to lack its Application here: each has one of its name, \
                 or its Application's namespace couldn't be read."
                    .into()
            });
            let mut lines = vec![ended(nothing), source];
            lines.append(&mut notes);
            return lines;
        }
        let mut lines = vec![opening(marks, context, is_probable), HEALTH.into(), source];
        if wanted.only_problems {
            shown.retain(|it| it.state.is_problem());
        }
        lines.push(counts(&shown, reading, &self.scope, wanted.only_problems));
        let ready = shown.iter().filter(|it| it.state == State::Ready).count();
        if !(wanted.every && is_only) {
            shown.retain(|it| it.state != State::Ready);
        }
        let most = wanted.most.min(LINES);
        let line = |it: &Shown| it.line(is_all_listed, self.now());
        lines.extend(shown.iter().take(most).map(line));
        if shown.len() > most {
            let rest: Vec<_> = shown[most..].iter().map(|it| it.state).collect();
            lines.push(format!(
                "… {} more not listed ({}): narrow it with a namespace or failing_only.",
                rest.len(),
                by_state(&rest)
            ));
        }
        if ready > 0 && !(wanted.every && is_only) {
            lines.push(format!(
                "{} counted, not listed: kind marks with state all lists them.",
                plural(ready, "Ready app")
            ));
        }
        lines.append(&mut notes);
        lines
    }
}

fn covers(read: &Scope, wanted: &Scope) -> bool {
    read.is_all() || (!wanted.is_all() && wanted.names().all(|it| read.includes(Some(it))))
}

fn source(found: &Found) -> String {
    let kinds: Vec<_> = found.reading.kinds().map(Kind::plural).collect();
    let kinds = match kinds.split_last() {
        None => "the workloads".into(),
        Some((last, [])) => last.clone(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
    };
    format!(
        "Read for this answer: the marks on {kinds} as rows (5000 objects or 16 MB a kind at \
         most), then {} settled by Argo CD's rule, a GET each ({GETS} at most: those not ready by \
         their rows and Argo Rollouts' phases, the most recently changed first); every other \
         state is from its row. Services, Ingresses, claims, CronJobs, Jobs and HPAs aren't read \
         for an agent: their health isn't in these apps', and an app made only of them isn't \
         listed — the GitOps section on the Kubernetes page reads them.",
        plural(found.settled, "object")
    )
}

/// Why it is by marks that they are known.
fn opening(marks: &Marks, context: &str, is_probable: bool) -> String {
    const TAIL: &str = "apps read from the marks on their objects; no sync status, repository or \
                        revision.";
    if is_probable {
        return "No object read carries Argo CD's tracking id or its instance label: these apps \
                are only probably Argo CD's, grouped by app.kubernetes.io/instance — a label Helm \
                and kustomize set too; no sync status, repository or revision."
            .into();
    }
    let why = match marks {
        Marks::All(Reason::NotServed) => {
            "Argo CD runs in another cluster (not in the kubeconfig); ".into()
        }
        Marks::All(Reason::None) => "Argo CD's Applications for these aren't in this cluster \
                                     (none is listed here); "
            .into(),
        Marks::All(Reason::Undiscovered) => format!(
            "Couldn't tell whether Argo CD runs in {context} (argoproj.io didn't answer \
             discovery); "
        ),
        Marks::All(Reason::Refused) => {
            format!("Argo CD's Applications can't be read in {context} (forbidden); ")
        }
        _ => "Argo CD's Applications are read here; these marked apps have none of their name \
              here — "
            .into(),
    };
    why + TAIL
}

fn counts(shown: &[Shown], reading: &Reading, scope: &Scope, only_problems: bool) -> String {
    let place = within(scope);
    let is_whole = reading.is_whole();
    let read = match is_whole || reading.unread().is_empty() {
        true => String::new(),
        false => format!(", from what could be read ({})", reading.unread().join("; ")),
    };
    if shown.is_empty() {
        let failing = if only_problems { " failing" } else { "" };
        return format!("No{failing} app read from marks {place}{read}.");
    }
    let what = plural(shown.len(), if only_problems { "failing app" } else { "app" });
    let what = if is_whole { what } else { format!("At least {what}") };
    let states: Vec<_> = shown.iter().map(|it| it.state).collect();
    let mut said = by_state(&states);
    let is_from_rows = |it: &&Shown| it.state == State::Ready && it.row.is_from_rows;
    let from_rows = shown.iter().filter(is_from_rows).count();
    if from_rows > 0 {
        let ready = states.iter().filter(|it| **it == State::Ready).count();
        let ready = format!("{ready} Ready");
        said = said.replace(&ready, &format!("{ready} ({from_rows} from rows only)"));
    }
    format!("{what} read from marks {place}{read}, problems first: {said}.")
}

fn left_out(apps: &Apps) -> Vec<String> {
    let left = apps.left_out();
    let mut lines = Vec::new();
    if left.copied > 0 {
        lines.push(format!(
            "{} carry another object's mark (copied by a controller or an operator): not members.",
            plural(left.copied, "object")
        ));
    }
    if left.unreadable > 0 {
        let marks = plural(left.unreadable, "mark");
        lines.push(format!("{marks} Argo CD wouldn't write: counted, never shown."));
    }
    if left.helms > 0 {
        let workloads = plural(left.helms, "workload");
        lines.push(format!("{workloads} with Helm's instance label alone: not Argo CD's apps."));
    }
    lines
}

/// One app, as it is told.
struct Shown {
    row: Row,
    app: Arc<App>,
    state: State,
    /// It isn't known whether a Rollout runs what a Deployment at nothing doesn't.
    is_rollout_unread: bool,
}

impl Shown {
    fn of(row: Row, app: Arc<App>, are_rollouts_unread: bool) -> Self {
        let has_rollout = app.members.iter().any(|it| it.key.kind == Kind::Rollout);
        let is_at_nothing = app.members.iter().any(|it| {
            let is_none = it.finding.as_ref().is_some_and(|it| it.is_scaled_to_zero);
            it.key.kind == Kind::Deployment && is_none
        });
        let is_unread = are_rollouts_unread && is_at_nothing && !has_rollout;
        let is_rollout_unread = is_unread && row.state == State::Ready;
        let state = if is_rollout_unread { State::Unknown } else { row.state };
        Self { row, app, state, is_rollout_unread }
    }

    /// `marks  Failed  payments/checkout-api  ns=payments  2 Deploy 1 Svc  rollout stalled:
    /// Deployment checkout-api  for 4m  image=checkout-api:4.12.0`.
    fn line(&self, is_all_listed: bool, now: i64) -> String {
        const NAMES: usize = 5;
        let (row, app) = (&self.row, &self.app);
        let health = &app.health;
        let mut word = match health.health {
            Health::Unknown if row.state != State::Unknown => {
                format!("Unknown (ranked {})", row.state)
            }
            _ => self.state.to_string(),
        };
        if row.is_from_rows {
            word += " (from rows)";
        }
        let mut parts = vec!["marks".to_owned(), word, app.key.to_string()];
        let names = app.namespaces();
        if !names.is_empty() {
            let first: Vec<_> = names.iter().take(NAMES).copied().collect();
            let more = names.len().saturating_sub(NAMES);
            let more = if more > 0 { format!(" +{more}") } else { String::new() };
            parts.push(format!("ns={}{more}", first.join(",")));
        }
        let counts = app.counts();
        let counts = counts.iter().map(|(kind, count)| format!("{count} {}", kind.short()));
        parts.push(counts.collect::<Vec<_>>().join(" "));
        let causes = health.causes.iter();
        let causes = causes.map(|it| format!("{}: {}", it.why, it.member.said(app.is_spread())));
        let mut causes: Vec<_> = causes.collect();
        if health.more > 0 && !causes.is_empty() {
            causes.push(format!("and {} more", health.more));
        }
        parts.push(match self.is_rollout_unread {
            true => "a Deployment of it is at 0, and Argo Rollouts, which may run it, weren't \
                     read whole"
                .into(),
            false if causes.is_empty() => health.why.clone(),
            false => causes.join("; "),
        });
        if let Some(since) = health.since.filter(|_| self.state != State::Ready) {
            parts.push(format!("for {}", age(since.at, now)));
        }
        if !row.source.is_empty() {
            parts.push(format!("image={}", row.source));
        }
        let tags = tags(row, app, is_all_listed);
        if !tags.is_empty() {
            parts.push(format!("({})", tags.join(", ")));
        }
        joined(&parts)
    }
}

/// How its Application stands, and how sure its marks are.
fn tags(row: &Row, app: &App, is_all_listed: bool) -> Vec<String> {
    let mut tags = Vec::new();
    let AppKey { installation, .. } = &app.key;
    let mut is_said = false;
    match &row.beside {
        Some(Beside::Missing) => tags.push(match is_all_listed {
            true => "no Application of its name in this cluster".to_owned(),
            false => "no Application of its name where they were read".to_owned(),
        }),
        Some(Beside::Maybe(id)) => tags.push(format!("may be {}", id.as_ref())),
        Some(Beside::OtherInstallation) => {
            is_said = true;
            tags.extend(installation.iter().map(|it| format!("installation {it}")));
        }
        Some(Beside::Unread) | None => {}
    }
    if !is_said {
        tags.extend(installation.iter().map(|it| format!("installation {it}")));
    }
    if row.is_probable {
        tags.push("probably: app.kubernetes.io/instance".into());
    } else if app.by_label() > 0 {
        tags.push(match app.by_label() == app.members.len() {
            true => "label only".into(),
            false => format!("{} label only", app.by_label()),
        });
    }
    if !app.hooks.is_empty() {
        tags.push(format!("{} not counted", plural(app.hooks.len(), "hook")));
    }
    tags
}
