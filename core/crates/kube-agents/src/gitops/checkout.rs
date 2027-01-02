//! What deploys the checkout that the asking agent works in, on the context that the person
//! bound it to, and whether what is checked out has got there.
//!
//! On what is marked as production only those are asked for that the bound workloads' own
//! marks name: to look through the whole cluster is the person's to press for.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::JSON;
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::Marks;
use overterm_kube_gitops::binding::{Binding, KINDS};
use overterm_kube_gitops::checkout::Asked;
use overterm_kube_gitops::checkout::bound::{self, Seen};
use overterm_kube_gitops::checkout::deploys::{
    Across, Answered, Goes, Line, Read as Of, deploys, wanted,
};
use overterm_kube_gitops::detail::manages;
use overterm_kube_gitops::object::{Key, Object, Role};
use overterm_kube_gitops::reach::{Question, Stands, answer};
use overterm_kube_gitops::summary::{is_any_served, served};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::list::List;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;

use super::{Filter, Listed, Wanted, joined, unserved};
use crate::place::{Place, text};
use crate::reads::Failed;
use crate::text::finished;
use crate::{Agents, Worktree};

/// So many of those that the marks name are asked for.
const OWNERS: usize = 8;
/// So many are held against the checkout: each is some runs of git.
const REACHES: usize = 10;

const UNBOUND: &str = "checkout: true answers for the calling pane's checkout, and it isn't \
                       bound to a context (bind it in the Kubernetes panel of the sidebar). \
                       Without checkout, k8s_gitops reads a context's objects.";

impl Agents {
    pub(super) fn deploys_checkout(
        &self,
        call: &Call,
        filter: Filter,
        limits: &Wanted,
    ) -> Result<String, ToolError> {
        let clusters = self.clusters(call)?;
        let binding = clusters.binding.clone();
        let binding = binding.ok_or_else(|| ToolError::refused(UNBOUND))?;
        if let Some(named) = text(call, "context").filter(|it| *it != binding.context) {
            return Err(ToolError::refused(format!(
                "checkout: true answers only on the checkout's own context, {} — not “{named}”. \
                 Without checkout, k8s_gitops reads {named}'s objects.",
                binding.context
            )));
        }
        let place = self.place(call)?;
        let place = Place { scope: Scope::of([&binding.namespace]), ..place };
        let tree = self.host.worktree(&binding.checkout);
        let tree = tree.ok_or_else(|| ToolError::refused("The checkout couldn't be read."))?;
        let discovery = self.discovery(call, &place)?;
        place.deploys(call, &discovery, &binding, &tree, filter, limits)
    }
}

impl Place {
    fn deploys(
        &self,
        call: &Call,
        discovery: &Discovery,
        binding: &Binding,
        tree: &Worktree,
        filter: Filter,
        limits: &Wanted,
    ) -> Result<String, ToolError> {
        let mut notes: Vec<_> = tree.unlisted.iter().cloned().collect();
        let bound = self.bound(call, binding, &mut notes)?;
        let is_asked = !self.context.is_as_production();
        let (mut objects, mut listed) = (Vec::new(), Listed::Unsaid);
        for (role, kind) in served(discovery).filter(|_| is_asked) {
            let read = self.kind_of(call, role, &kind.kind)?;
            objects.extend(read.objects);
            notes.extend(read.notes);
            if role == Role::Application {
                listed = read.listed;
            }
        }
        // As the panel has it: where none of them is here, the marks say who deploys.
        let has_applications = served(discovery).any(|it| it.0 == Role::Application)
            && !matches!(listed.marks(discovery, &Apps::default()), Marks::All(_));
        let mut apps = Apps::default();
        let mut unread = Vec::new();
        if is_asked && !has_applications && filter.is_marks_too() {
            // An app may be in other namespaces too, and is as well as all of it is.
            let all = Place { scope: Scope::all(), ..self.clone() };
            let found = all.look_for_marks(call, discovery)?;
            unread = found.reading.unread();
            notes.extend(found.notes);
            apps = found.apps;
        }
        let owners = self.owners(call, discovery, &bound, has_applications)?;
        let across = Across { objects: &objects, apps: &apps, unread: &unread, is_reading: false };
        let mut made = deploys(&Of {
            checkout: &tree.checkout,
            manifests: &tree.manifests,
            context: &self.context.name,
            namespace: &binding.namespace,
            bound: &bound,
            owners: &owners,
            has_applications,
            across: is_asked.then_some(across),
            now: self.now(),
        });

        let name = binding.checkout.rsplit(['/', '\\']).next().unwrap_or_default();
        let mut lines = vec![
            self.header(None),
            format!("What deploys this checkout ({name}), bound to {binding}:"),
        ];
        if !is_any_served(discovery) {
            notes.insert(0, unserved(discovery, &self.context.name));
        }
        if !is_asked {
            notes.push(format!(
                "{} is production, or may be: only what the bound workloads' own marks name was \
                 asked for. Find What Deploys This in the Kubernetes panel looks through the \
                 whole cluster.",
                self.context.name
            ));
        }
        made.lines.retain(|line| {
            let is_shown = match &line.goes {
                Some(Goes::Object(key)) => filter.shows(key.role),
                Some(Goes::App(_)) => filter.is_marks_too(),
                None => filter == Filter::All,
            };
            is_shown && (!limits.only_problems || line.state.is_some_and(|it| it.is_problem()))
        });
        if made.lines.is_empty() {
            let failing = if limits.only_problems { " failing" } else { "" };
            let what = match bound.is_empty() {
                true => format!("No workload in {} is bound.", binding.namespace),
                false => format!("Nothing{failing} was found that deploys this checkout."),
            };
            lines.push(what);
        }
        let mut reaches = 0;
        for line in made.lines.iter().take(limits.most) {
            lines.push(said(line));
            let of = line.reach.as_ref().zip(tree.stands.as_ref());
            if let Some((question, stands)) = of.filter(|_| reaches < REACHES) {
                reaches += 1;
                lines.extend(reached(question, stands, tree));
            }
        }
        if made.lines.len() > limits.most {
            lines.push(format!("… {} more not listed.", made.lines.len() - limits.most));
        }
        lines.extend(made.notes);
        lines.append(&mut notes);
        Ok(finished(&lines.join("\n")))
    }

    /// The bound workloads with the marks of who deploys them.
    fn bound(
        &self,
        call: &Call,
        binding: &Binding,
        notes: &mut Vec<String>,
    ) -> Result<Vec<Seen>, ToolError> {
        let client = self.client();
        let selectors = Selectors { label: binding.selector.clone(), field: None };
        let mut all = Vec::new();
        for (kind, _) in KINDS {
            // Every node has some of a DaemonSet's: one is looked for where it is named.
            if kind.name() == "DaemonSet" && !binding.names(&kind) {
                continue;
            }
            let plural = kind.name().to_lowercase() + "s";
            let list = Kind::new("apps", "v1", &plural, true);
            let list = List::within(list, self.scope.clone(), Limits::default());
            let follow = Follow::new(list, 0).of(&selectors).keeping(bound::keep);
            let follow = self.listed(call, &client, follow)?;
            let Some(rows) = follow.list().rows() else {
                let why = follow.list().refused().next().map(|it| it.1.message.clone());
                let why = why.or_else(|| follow.stopped().map(|it| it.message.clone()));
                let why = why.map(|it| format!(": {it}")).unwrap_or_default();
                notes.push(format!("{plural} in {} weren't read{why}", binding.namespace));
                continue;
            };
            let its = rows.iter().filter(|it| binding.has(&kind, it.id().name));
            all.extend(its.filter_map(|it| Seen::of_row(&kind, it.row(), rows.columns())));
        }
        Ok(all)
    }

    /// Those that the marks name, one GET each.
    fn owners(
        &self,
        call: &Call,
        discovery: &Discovery,
        bound: &[Seen],
        has_applications: bool,
    ) -> Result<Vec<Answered>, ToolError> {
        let ask = |key: Key| {
            let nothing =
                |asked| Answered { key: key.clone(), asked, object: None, manages: Vec::new() };
            let served = served(discovery).find(|it| it.0 == key.role).map(|it| &it.1.kind);
            let Some(kind) = served else { return Ok(nothing(Asked::NotThere)) };
            let path = kind.path(key.namespace.as_deref()) + "/" + &escaped(&key.name);
            let answer = match self.get(call, Ask { path, accept: JSON }) {
                Ok(answer) => answer,
                Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                Err(why) if why.is_missing() => return Ok(nothing(Asked::NotThere)),
                Err(_) => return Ok(nothing(Asked::Unread)),
            };
            let Ok(Some(object)) = Object::read(&answer, self.now()) else {
                return Ok(nothing(Asked::Unread));
            };
            let keys = bound.iter().map(|it| it.member.key.clone());
            let its = keys.filter(|it| manages(&answer, it).unwrap_or(false)).collect();
            Ok(Answered { manages: its, object: Some(object), ..nothing(Asked::There) })
        };
        wanted(bound, has_applications).into_iter().take(OWNERS).map(ask).collect()
    }
}

/// `Application argocd/shop  Drift  why…  (tracks it by its mark)`.
fn said(line: &Line) -> String {
    let mut parts = vec![line.name.clone(), line.word.clone()];
    parts.extend(line.more.iter().cloned());
    parts.push(format!("matched: {}", line.whys));
    joined(&parts)
}

/// Whether what is checked out has got there, as the checkout's git says it.
fn reached(question: &Question, stands: &Stands, tree: &Worktree) -> Vec<String> {
    let answer = answer(&question.asks, stands, &tree.checkout.root, &*tree.git);
    let fetched = if answer.is_of_last_fetch { "; as of the last fetch" } else { "" };
    let first = format!("{} ({}{fetched})", answer.manifests, question.source());
    let changed = answer.changed.as_ref().map(ToString::to_string);
    let rest = question.attempted(stands).into_iter().chain(answer.fetched);
    let rest = rest.chain(answer.since).chain(changed).chain(answer.besides);
    std::iter::once(first).chain(rest).map(|it| format!("  {it}")).collect()
}
