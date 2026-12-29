//! `k8s_gitops`: what Argo CD and Flux deploy, a line each, what needs a person first.
//!
//! It is read once for the answer, a few objects a page, and never followed. Of an object
//! only what [`overterm_kube_gitops`] keeps of it is ever held: no value, patch or manifest.

mod marks;

use std::collections::{BTreeSet, HashMap, HashSet};

use overterm_bridge::{Call, ToolError};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::{Applications, Marks};
use overterm_kube_gitops::controllers::{ARGO_CD, FLUX};
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::object::{Key, Object, Page, Role, Tool};
use overterm_kube_gitops::section::{Read as Of, Row, Section};
use overterm_kube_gitops::summary::{is_any_served, judged, served};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Discovery, Stands};
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::row::Id;
use overterm_kube_rows::scope::Scope;

use crate::Agents;
use crate::place::{Place, number, text};
use crate::reads::{Failed, Read};
use crate::text::{finished, short};
use crate::why::role;

const USUAL: usize = 100;
const MOST: usize = 500;
/// So many of a kind are read, and so many bytes of it, a few objects a page.
const OBJECTS: usize = 200;
const BYTES: usize = 16 << 20;
const PAGE: usize = 20;
/// One that may not be listed across the cluster is read in so many namespaces.
const PLACES: usize = 6;
/// A line of an answer.
const LINE: usize = 1_200;

const MARKS_HINT: &str =
    "Argo CD's apps read from the marks on their objects: kind marks lists them.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    All,
    Source,
    /// The apps that only marks tell of, which are never `application`'s.
    Marks,
    Of(Role),
}

impl Filter {
    fn of(kind: &str) -> Option<Self> {
        Some(match &*kind.to_lowercase() {
            "all" | "*" => Self::All,
            "source" | "sources" => Self::Source,
            "marks" | "mark" | "marked" => Self::Marks,
            kind => Self::Of(role(kind)?),
        })
    }

    fn shows(self, role: Role) -> bool {
        match self {
            Self::All => true,
            Self::Source => role.is_source(),
            Self::Marks => false,
            Self::Of(it) => it == role,
        }
    }

    /// What it shows, and what says how that is: a Kustomization's source, say.
    fn reads(self, role: Role) -> bool {
        self.shows(role)
            || match self {
                Self::Marks | Self::Of(Role::ApplicationSet) => role == Role::Application,
                Self::Of(Role::Kustomization | Role::HelmRelease) => role.is_source(),
                _ => false,
            }
    }

    fn is_marks_too(self) -> bool {
        matches!(self, Self::All | Self::Marks)
    }

    fn said(self) -> &'static str {
        match self {
            Self::All => "GitOps objects",
            Self::Source => "Flux sources",
            Self::Marks => "apps read from marks",
            Self::Of(Role::Application) => "Applications",
            Self::Of(Role::ApplicationSet) => "ApplicationSets",
            Self::Of(Role::Kustomization) => "Kustomizations",
            Self::Of(_) => "HelmReleases",
        }
    }
}

/// What was read of the Applications: which marked app has none here rests on it.
#[derive(Default)]
enum Listed {
    /// It isn't known which there are, and why.
    #[default]
    Unsaid,
    Cut(String),
    All(Vec<Key>),
    In(BTreeSet<String>, Vec<Key>),
    Refused,
}

impl Listed {
    fn marks(&self, discovery: &Discovery, apps: &Apps) -> Marks {
        let ids = |keys: &'_ [Key]| -> Vec<(Option<String>, String)> {
            keys.iter().map(|it| (it.namespace.clone(), it.name.clone())).collect()
        };
        let owned = match self {
            Self::All(keys) | Self::In(_, keys) => ids(keys),
            _ => Vec::new(),
        };
        let ids =
            owned.iter().map(|(namespace, name)| Id { namespace: namespace.as_deref(), name });
        let ids: Vec<_> = ids.collect();
        let read = match self {
            Self::Unsaid | Self::Cut(_) => Applications::Unlisted,
            Self::All(_) => Applications::All(&ids),
            Self::In(names, _) => Applications::In(names, &ids),
            Self::Refused => Applications::Refused,
        };
        Marks::of(Some(discovery), read, apps)
    }
}

/// What was asked, but for the kind.
struct Wanted {
    most: usize,
    only_problems: bool,
    /// Apps that are well, too.
    every: bool,
}

impl Agents {
    pub(crate) fn gitops(&self, call: &Call) -> Result<String, ToolError> {
        const KINDS: &str = "“kind” is application, applicationset, kustomization, helmrelease, \
                             source, marks or all.";
        let place = self.place(call)?;
        let filter = Filter::of(text(call, "kind").unwrap_or("all"));
        let filter = filter.ok_or_else(|| ToolError::arguments(KINDS))?;
        let every = match text(call, "state").map(str::to_lowercase).as_deref() {
            None | Some("problems") => false,
            Some("all") => true,
            Some(other) => {
                let why = format!("“state” is problems or all, not “{other}”.");
                return Err(ToolError::arguments(why));
            }
        };
        let most = number(call, "limit", USUAL, (1, MOST));
        let wanted = Wanted { most, only_problems: call.flag("failing_only"), every };
        if call.flag("checkout") {
            return Err(ToolError::refused(
                "checkout: true answers for the calling pane's checkout, and it isn't bound to a \
                 context (bind it in the Kubernetes rail). Without checkout, k8s_gitops reads a \
                 context's objects.",
            ));
        }

        let discovery = self.discovery(call, &place)?;
        let context = &place.context.name;
        let mut lines = vec![place.header(None)];
        let is_served = is_any_served(&discovery);
        if !is_served && !filter.is_marks_too() {
            lines.push(unserved(&discovery, context));
            if matches!(filter, Filter::Of(role) if role.tool() == Tool::ArgoCd) {
                lines.push(MARKS_HINT.into());
            }
            return Ok(finished(&lines.join("\n")));
        }

        let (mut objects, mut notes, mut listed) = (Vec::new(), Vec::new(), Listed::Unsaid);
        for (role, kind) in served(&discovery).filter(|it| filter.reads(it.0)) {
            let read = place.kind_of(call, role, &kind.kind)?;
            objects.extend(read.objects);
            notes.extend(read.notes);
            if role == Role::Application {
                listed = read.listed;
            }
        }
        let mut hint = None;
        let before = lines.len();
        if filter.is_marks_too() {
            let is_only = filter == Filter::Marks;
            let marks = place.marked(call, &discovery, &listed, is_only, &wanted)?;
            lines.extend(marks.lines);
            hint = marks.hint;
        }
        let has_marks = lines.len() > before;
        if !is_served {
            lines.extend(no_flux(&discovery, context));
            return Ok(finished(&lines.join("\n")));
        }
        if filter == Filter::Marks {
            if !matches!(listed, Listed::Unsaid | Listed::Cut(_)) {
                lines.append(&mut notes);
            }
            return Ok(finished(&lines.join("\n")));
        }

        let judged = judged(&objects, place.now(), &[]);
        let section = Section::of(&Of {
            objects: &judged,
            lists: &[],
            refused: &HashSet::new(),
            apps: &Apps::default(),
            marks: &Marks::Nothing,
            scope: &place.scope,
            now: place.now(),
        });
        let mut rows = section.rows;
        rows.retain(|row| {
            row.of.object().is_some_and(|it| filter.shows(it.role))
                && (!wanted.only_problems || row.state.is_problem())
        });
        if !rows.is_empty() || !has_marks {
            lines.push(counts(&rows, filter, &wanted, &place.scope));
        }
        let by_key: HashMap<&Key, &Object> = objects.iter().map(|it| (&it.key, it)).collect();
        let shown = rows.iter().take(most);
        lines.extend(shown.filter_map(|row| Some(line(row, by_key.get(row.of.object()?)?))));
        if rows.len() > most {
            let more = rows.len() - most;
            lines.push(format!(
                "… {more} more not listed: narrow it with kind, failing_only or a namespace, or \
                 raise limit."
            ));
        }
        lines.append(&mut notes);
        let is_argos = matches!(filter, Filter::Of(role) if role.tool() == Tool::ArgoCd);
        if is_argos && matches!(listed.marks(&discovery, &Apps::default()), Marks::All(_)) {
            hint = Some(MARKS_HINT.into());
        }
        lines.extend(hint);
        Ok(finished(&lines.join("\n")))
    }
}

fn argo() -> Kind {
    Kind::new("argoproj.io", "v1alpha1", "applications", true)
}

/// Whether nobody could say if Flux is there.
fn is_flux_unknown(discovery: &Discovery) -> bool {
    let roles = [Role::Kustomization, Role::HelmRelease, Role::GitRepository];
    let kinds = roles.map(|it| Kind::new(it.group(), "v1", it.resource(), true));
    kinds.iter().any(|it| matches!(discovery.stands(it), Stands::Unknown))
}

fn unserved(discovery: &Discovery, context: &str) -> String {
    let is_argo_unknown = matches!(discovery.stands(&argo()), Stands::Unknown);
    match (is_argo_unknown, is_flux_unknown(discovery)) {
        (true, true) => format!(
            "Couldn't tell whether {context} serves Argo CD or Flux: argoproj.io and Flux's \
             groups didn't answer discovery."
        ),
        (true, false) => format!(
            "{context} serves no Flux kind, and whether it serves Argo CD's Applications can't be \
             told: argoproj.io didn't answer discovery."
        ),
        (false, true) => format!(
            "{context} serves no Argo CD Application, and whether it serves Flux can't be told: \
             Flux's groups didn't answer discovery."
        ),
        (false, false) => {
            format!("{context} serves neither Argo CD's Applications nor any Flux kind.")
        }
    }
}

fn no_flux(discovery: &Discovery, context: &str) -> Option<String> {
    let is_there = served(discovery).any(|it| it.0.tool() == Tool::Flux);
    (!is_there).then(|| match is_flux_unknown(discovery) {
        true => format!(
            "Whether {context} serves Flux can't be told: Flux's groups didn't answer discovery."
        ),
        false => format!("{context} serves no Flux kind."),
    })
}

/// `2 Failed, 1 Blocked, 6 Ready`.
pub(super) fn by_state(states: &[State]) -> String {
    let each = State::ALL.iter().filter_map(|state| {
        let count = states.iter().filter(|it| *it == state).count();
        (count > 0).then(|| format!("{count} {state}"))
    });
    each.collect::<Vec<_>>().join(", ")
}

/// `in any namespace`, `in or deploying into namespace shop`.
pub(super) fn within(scope: &Scope) -> String {
    match scope.is_all() {
        true => "in any namespace".into(),
        false => format!("in or deploying into {scope}"),
    }
}

fn counts(rows: &[Row], filter: Filter, wanted: &Wanted, scope: &Scope) -> String {
    let (what, place) = (filter.said(), within(scope));
    let failing = if wanted.only_problems { " failing" } else { "" };
    if rows.is_empty() {
        return format!("No{failing} {what} {place}.");
    }
    let states: Vec<_> = rows.iter().map(|it| it.state).collect();
    format!("{}{failing} {what} {place}, problems first: {}.", rows.len(), by_state(&states))
}

/// `Kustomization flux-system/acme-cron  Failed  c03f9aa failed; applied a77b0d1  source
/// acme/fleet ./apps/cron @main  into shop  why: BuildFailed: …`.
fn line(row: &Row, object: &Object) -> String {
    let mut state = row.word.clone();
    if !row.tags.is_empty() {
        state = format!("{state} ({})", row.tags.join(", "));
    }
    let mut parts = vec![object.key.to_string(), state, revision(object, row)];
    if !row.source.is_empty() {
        parts.push(format!("source {}", row.source));
    }
    if let Some(server) = object.elsewhere() {
        parts.push(format!("into another cluster, {server}"));
    } else if !row.into.is_empty() {
        parts.push(format!("into {}", row.into.trim_start_matches("→ ")));
    }
    parts.extend(object.managed.as_ref().map(|it| format!("manages {}", it.count)));
    if row.state != State::Ready && !row.why.is_empty() {
        parts.push(format!("why: {}", row.why));
    }
    let error = object.last_error.as_deref().filter(|it| !it.is_empty() && !row.why.contains(it));
    parts.extend(error.map(|it| format!("last error: {it}")));
    joined(&parts)
}

/// Two spaces apart, on one line.
pub(super) fn joined(parts: &[String]) -> String {
    let parts = parts.iter().filter(|it| !it.is_empty());
    let parts = parts.map(|it| it.split_whitespace().collect::<Vec<_>>().join(" "));
    short(&parts.collect::<Vec<_>>().join("  "), LINE)
}

/// What Flux tried in vain beside what is there, else what a list shows.
fn revision(object: &Object, row: &Row) -> String {
    let revisions = &object.revisions;
    let applied = revisions.applied.iter().find(|it| !it.is_empty());
    let is_fluxes = matches!(object.key.role, Role::Kustomization | Role::HelmRelease);
    let is_in_vain = matches!(row.state, State::Failed | State::Stuck);
    let tried = revisions.attempted.as_ref().filter(|it| !it.is_empty() && Some(*it) != applied);
    let Some(tried) = tried.filter(|_| is_fluxes && is_in_vain) else {
        return row.revision.clone();
    };
    let shown = overterm_kube_gitops::revision::shown;
    let kept = match object.key.role {
        Role::HelmRelease => revisions.release.as_ref().and_then(|it| it.chart_version.clone()),
        _ => applied.map(|it| shown(it)),
    };
    let tried = shown(tried);
    match kept {
        Some(kept) => format!("{tried} failed; applied {kept}"),
        None => format!("{tried} failed; nothing applied"),
    }
}

/// What was read of one kind.
#[derive(Default)]
struct OfKind {
    objects: Vec<Object>,
    /// What was cut or refused.
    notes: Vec<String>,
    listed: Listed,
}

/// What is still to be read of a kind.
struct Left {
    objects: usize,
    bytes: usize,
}

fn bound() -> String {
    format!("an agent's bound ({OBJECTS} objects or {} MB a kind)", BYTES >> 20)
}

impl Place {
    /// All there are, else those where they may be read.
    fn kind_of(&self, call: &Call, role: Role, kind: &Kind) -> Result<OfKind, ToolError> {
        let title = format!("{}s", role.kind()).replace("Repositorys", "Repositories");
        let keys = |objects: &[Object]| objects.iter().map(|it| it.key.clone()).collect();
        let mut left = Left { objects: OBJECTS, bytes: BYTES };
        let narrow = "the rest not read — narrow it with a namespace or kind.";
        match self.pages(call, kind, None, &mut left) {
            Ok((objects, true)) => {
                let listed = Listed::All(keys(&objects));
                return Ok(OfKind { objects, listed, notes: Vec::new() });
            }
            Ok((objects, false)) => {
                let notes = vec![format!("{title}: read to {}; {narrow}", bound())];
                let listed = Listed::Cut(format!("were cut at {}", bound()));
                return Ok(OfKind { objects, listed, notes });
            }
            Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
            Err(why) if why.is_forbidden() => {}
            Err(why) => {
                let why = format!("couldn't be read — {why}");
                let notes = vec![format!("{title}: {why}")];
                return Ok(OfKind { notes, listed: Listed::Cut(why), ..OfKind::default() });
            }
        }

        let home = if role.tool() == Tool::ArgoCd { ARGO_CD } else { FLUX };
        let mut places: Vec<&str> = self.scope.names().collect();
        if !places.contains(&home) {
            // One that every place is read for but its own says nothing of most of them.
            places.truncate(PLACES - 1);
            places.push(home);
        }
        places.truncate(PLACES);
        let (mut objects, mut notes) = (Vec::new(), Vec::new());
        let (mut read, mut whole, mut refused) = (Vec::new(), BTreeSet::new(), Vec::new());
        let mut failed = None;
        for place in places {
            match self.pages(call, kind, Some(place), &mut left) {
                Ok((of, is_whole)) => {
                    objects.extend(of);
                    read.push(place);
                    if is_whole {
                        whole.insert(place.to_owned());
                    } else {
                        notes.push(format!("{title} in {place}: read to {}; {narrow}", bound()));
                    }
                }
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) if why.is_forbidden() || why.is_missing() => refused.push(place),
                Err(why) => {
                    let why = why.to_string();
                    notes.push(format!("{title} in {place}: couldn't be read — {why}"));
                    failed.get_or_insert(why);
                }
            }
        }
        let places = if read.is_empty() { "none".into() } else { read.join(", ") };
        let mut said = format!("{title}: forbidden across the cluster; read in {places}");
        if !refused.is_empty() {
            said = format!("{said}; refused in {}", refused.join(", "));
        }
        notes.insert(0, said + ".");
        let listed = match (read.is_empty(), whole.is_empty(), failed) {
            (true, _, Some(why)) => Listed::Cut(format!(
                "are refused across the cluster and couldn't be read where they may be — {why}"
            )),
            (true, _, None) => Listed::Refused,
            (_, true, _) => Listed::Cut(format!(
                "are refused across the cluster and were cut at {} where they were read \
                 ({places})",
                bound()
            )),
            _ => Listed::In(whole, keys(&objects)),
        };
        Ok(OfKind { objects, notes, listed })
    }

    /// What there is room for, and whether that is all.
    fn pages(
        &self,
        call: &Call,
        kind: &Kind,
        namespace: Option<&str>,
        left: &mut Left,
    ) -> Read<(Vec<Object>, bool)> {
        let (mut objects, mut next) = (Vec::new(), None::<String>);
        loop {
            if left.objects == 0 || left.bytes == 0 {
                return Ok((objects, false));
            }
            let from = next.map(|it| format!("&continue={}", escaped(&it))).unwrap_or_default();
            let most = PAGE.min(left.objects);
            let path = format!("{}?limit={most}{from}", kind.path(namespace));
            let answer = self.get(call, Ask { path, accept: overterm_kube_detail::JSON })?;
            let page = Page::read(&answer, kind, self.now());
            let page = page.map_err(|it| Failed::Said(it.to_string()))?;
            left.objects = left.objects.saturating_sub(page.objects.len());
            left.bytes = left.bytes.saturating_sub(answer.len());
            objects.extend(page.objects);
            next = page.next.filter(|it| !it.is_empty());
            if next.is_none() {
                return Ok((objects, true));
            }
        }
    }
}
