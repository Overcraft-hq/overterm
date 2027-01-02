//! What another program is to do in a terminal: looked at before the question, and again
//! after the yes.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::Duration;

use overterm_kube_detail::helm::rendered::{Inputs, chart_of};
use overterm_kube_detail::helm::{self, Record, Storage};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::detail::{Deployed, Detail};
use overterm_kube_gitops::object::{self as gitops, Key, Role};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Served, Version};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use serde_json::Value;

use super::Ways;
use crate::Context;
use crate::change::{May, READ_ONLY, said, spoken};
use crate::tab::chart::{self, Chart, Print, Rendered, Renders};
use crate::tab::{
    AUTO_SYNCED, Agreed, Command, Found, NO_PATH, OfRelease, Running, Runs, Tool, is_release,
    no_release,
};

/// The longest of one object, or of a list of names.
const LONGEST: usize = 8 << 20;
/// What Argo CD keeps its settings in: it runs where that is.
const SETTINGS: &str = "argocd-cm";
/// Where it is when nothing says so.
const USUAL: &str = "argocd";
/// So many kinds of a release's objects are reviewed, one after another.
const KINDS: usize = 8;
/// For a chart to be rendered.
const RENDERS: Duration = Duration::from_secs(60);
const MOVED: &str = "changed since it was asked about";

impl Ways {
    /// Everything before the question: whether it may be done, by the settings and by the
    /// cluster, whether its program is there, and what it is done to now. Or why nobody is to
    /// be asked. `served`: all that the cluster serves. `besides`: the kinds of a release's
    /// objects, as a manifest that was read already has them.
    pub fn asks_to_run(
        &self,
        context: &Context,
        runs: Runs,
        served: &[Served],
        besides: Vec<Place>,
    ) -> impl Future<Output = Result<Running, String>> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        let kinds = served.iter().map(|it| &it.kind).filter(|it| Role::of_kind(it).is_some());
        let kinds: Vec<Kind> = kinds.cloned().collect();
        let upgrades = match &runs {
            Runs::Upgrade(it) => Some(it.places(served)),
            _ => None,
        };
        let since = self.lock().rules.since(&context.name);
        async move {
            ways.may_run(&context, since, &runs)?;
            let program = ways.program(runs.tool()).await?;
            let found = ways.found(&context, &runs, &kinds).await?;
            let its = match &runs {
                Runs::Release(_, OfRelease::Uninstall) => "delete",
                _ => "patch",
            };
            let (besides, left) = match upgrades {
                Some(known) => known,
                None => (besides.into_iter().take(KINDS).map(|it| (its, it)).collect(), None),
            };
            let accesses = runs.accesses(&found, &besides);
            let mut note = None;
            let reviews = ways.reviews_of(&context, &accesses).await;
            for ((access, of), may) in accesses.iter().zip(reviews) {
                match may {
                    May::No(why) => return Err(access.refused(of, why.as_deref())),
                    may => note = note.or(may.note(access)),
                }
            }
            let command = runs.command(&context.name, program);
            let notes = left.into_iter().chain(note).collect();
            Ok(Running { context, since, runs, kinds, found, command, notes })
        }
    }

    /// The line to type, once the person agreed and what they were asked about is still so.
    pub fn runs(
        &self,
        agreed: Agreed,
    ) -> impl Future<Output = Result<Command, String>> + Send + 'static {
        let (ways, it) = (self.clone(), agreed.to());
        async move {
            ways.may_run(&it.context, it.since, &it.runs)?;
            let program = ways.program(it.runs.tool()).await?;
            let found = ways.found(&it.context, &it.runs, &it.kinds).await?;
            if found != it.found || it.runs.command(&it.context.name, program) != it.command {
                let object = it.runs.spoken();
                return Err(format!("{object} {MOVED}: nothing was run — look again."));
            }
            ways.may_run(&it.context, it.since, &it.runs)?;
            Ok(it.command)
        }
    }

    /// The entries of an Application's history that it can go back to, the newest first: all
    /// but the one that is there now.
    pub fn entries(
        &self,
        context: &Context,
        place: &Place,
    ) -> impl Future<Output = Result<Vec<Deployed>, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let since = self.lock().rules.since(&context.name);
        async move {
            ways.still(&context, since)?;
            let app = ways.application(&context, &place).await?;
            if app.syncs_itself() {
                return Err(AUTO_SYNCED.into());
            }
            match app.entries() {
                entries if entries.is_empty() => {
                    let object = spoken(&place);
                    Err(format!("{object} has no earlier entry in its history to roll back to."))
                }
                entries => Ok(entries),
            }
        }
    }

    fn may_run(&self, context: &Context, since: Option<u64>, runs: &Runs) -> Result<(), String> {
        if !context.is_writable() {
            return Err(READ_ONLY.into());
        }
        if let Some(why) = runs.refused() {
            return Err(why);
        }
        self.still(context, since)
    }

    /// What the checkout's chart would change of the release that it installs: rendered here,
    /// with the release's own values, by a `helm` that reaches no cluster. Its newest record
    /// is read for it, **so it is only for somebody who asked**; nothing is changed by it.
    pub fn renders(
        &self,
        context: &Context,
        chart: Chart,
        served: &[Served],
    ) -> impl Future<Output = Result<Rendered, String>> + Send + 'static {
        let (ways, context, served) = (self.clone(), context.clone(), served.to_vec());
        async move {
            if !is_release(&chart.release) {
                return Err(no_release(&chart.release));
            }
            let path = chart.path().ok_or(NO_PATH)?.to_owned();
            let (namespace, release) = (&chart.namespace, &chart.release);
            let mut found = Vec::new();
            for storage in [Storage::Secrets, Storage::ConfigMaps] {
                if found.is_empty() {
                    found = ways.records_of(&context, storage, namespace, release).await?;
                }
            }
            let Some(record) = found.into_iter().next() else {
                let object = chart.spoken();
                return Err(format!(
                    "No {object} in the cluster: install it first (helm install, in a tab)."
                ));
            };
            let object = format!("revision {} of {}", record.revision, chart.spoken());
            let version = ways.get(&context, For::Asked, version()).await.ok();
            let version = version.and_then(|it| Version::read(&it.body).ok()).map(|it| it.full);
            let words = chart.words(&path, version.as_deref(), &served);
            let answer = ways.body(&context, record.ask(), &object).await?;
            let opens = ways.0.opens.clone();
            let renders = move || {
                let inputs = Inputs::read(&answer, record.storage)
                    .map_err(|why| format!("{object}: {why}"))?;
                drop(answer);
                let print = Print::of(&chart.folder).ok_or(chart::UNREAD)?;
                let (input, within, most) = (inputs.values(), RENDERS, LONGEST);
                let rendered = opens.renders(Renders { words, input, within, most });
                let rendered = rendered.map_err(|why| inputs.hides(&why))?;
                let differs = inputs.against(&String::from_utf8_lossy(&rendered));
                let about = std::fs::read_to_string(chart.folder.join("Chart.yaml"));
                // It is of one state of the folder, which an upgrade is checked by.
                if Print::of(&chart.folder) != Some(print) {
                    return Err(chart::MOVED.to_owned());
                }
                let called = chart_of(&about.unwrap_or_default()).to_string();
                Ok(Rendered { chart, called, record, print, differs })
            };
            aside(renders).await.unwrap_or_else(|| Err("The chart couldn't be rendered.".into()))
        }
    }

    /// Looked for each time: it may have been installed since. On a thread of its own, for it
    /// looks at files.
    async fn program(&self, tool: Tool) -> Result<String, String> {
        let opens = self.0.opens.clone();
        aside(move || opens.finds(tool)).await.flatten().ok_or_else(|| tool.is_missing())
    }

    async fn found(&self, context: &Context, runs: &Runs, kinds: &[Kind]) -> Result<Found, String> {
        match runs {
            Runs::Sync(place) | Runs::RollBack(place, _) => {
                let app = self.application(context, place).await?;
                let object = spoken(place);
                if app.is_at_work() {
                    return Err(format!(
                        "An operation is running on {object}: argocd refuses another until it is \
                         over, or terminated."
                    ));
                }
                let entry = match runs {
                    Runs::RollBack(_, entry) => {
                        if app.syncs_itself() {
                            return Err(AUTO_SYNCED.into());
                        }
                        let found = app.entries().into_iter().find(|it| it.id == Some(*entry));
                        let gone = || format!("{object} has no entry {entry} to go back to.");
                        Some(found.ok_or_else(gone)?.revisions)
                    }
                    _ => None,
                };
                let home = self.home(context, runs.namespace()).await;
                Ok(Found::Application { uid: app.uid, spec: app.spec, home, entry })
            }
            Runs::WithSource(place) => self.with_sources(context, place, kinds).await,
            Runs::Release(record, what) => {
                let history = self.revisions(context, record).await?;
                let object = runs.spoken();
                let Some(newest) = history.first() else {
                    return Err(format!("{object} isn't there any more: nothing was run."));
                };
                if let OfRelease::RollBack(to) = what {
                    if newest.0 == *to {
                        return Err(format!("{object} is at revision {to} now."));
                    }
                    if !history.iter().any(|it| it.0 == *to) {
                        return Err(format!("Revision {to} of {object} isn't kept any more."));
                    }
                }
                Ok(Found::Release(history))
            }
            Runs::Upgrade(it) => {
                let history = self.revisions(context, &it.record).await?;
                let object = runs.spoken();
                let Some((newest, name, _)) = history.first() else {
                    return Err(format!("{object} isn't there any more: nothing was run."));
                };
                if (*newest, name) != (it.record.revision, &it.record.object) {
                    return Err(format!(
                        "The release changed since its diff (revision {newest} now): nothing was \
                         run — diff again."
                    ));
                }
                let folder = it.chart.folder.clone();
                match aside(move || Print::of(&folder)).await.flatten() {
                    Some(print) if print == it.print => Ok(Found::Chart(history, print)),
                    _ => Err(chart::MOVED.into()),
                }
            }
        }
    }

    async fn body(&self, context: &Context, ask: Ask, object: &str) -> Result<Vec<u8>, String> {
        let answer = self.get_at_most(LONGEST, context, For::Asked, ask).await;
        let answer =
            answer.map_err(|why| format!("Couldn't read {object}: {}", why.said(&context.name)))?;
        match answer.code {
            200..300 => Ok(answer.body),
            404 => Err(format!("{object} isn't there any more: nothing was run.")),
            code => {
                let retry = answer.retry_after.as_deref();
                let status = Status::of_answer(code, retry, &answer.body);
                Err(format!("Couldn't read {object}: {}.", said(&status)))
            }
        }
    }

    async fn whole_of(&self, context: &Context, place: &Place) -> Result<Whole, String> {
        let name = spoken(place);
        let ask = Ask { path: place.path(), accept: "application/json" };
        let body = self.body(context, ask, &name).await?;
        Whole::read(&body, place).ok_or_else(|| format!("{name} can't be read: nothing was run."))
    }

    async fn application(&self, context: &Context, place: &Place) -> Result<Whole, String> {
        let app = self.whole_of(context, place).await?;
        if app.object.application().is_none() {
            return Err(format!("{} is no Application.", spoken(place)));
        }
        Ok(app)
    }

    /// Where Argo CD runs that has the Application: in its own namespace, if Argo CD is there;
    /// else where its settings are. Only their name is asked for.
    async fn home(&self, context: &Context, namespace: &str) -> String {
        let ask = Ask {
            path: format!("/api/v1/configmaps?fieldSelector=metadata.name%3D{SETTINGS}&limit=50"),
            accept: helm::METADATA,
        };
        let list = self.body(context, ask, SETTINGS).await.ok();
        let list: Option<Value> = list.and_then(|it| serde_json::from_slice(&it).ok());
        let items = list.as_ref().and_then(|it| it["items"].as_array());
        let found: BTreeSet<&str> = items
            .into_iter()
            .flatten()
            .map(|it| &it["metadata"])
            .filter(|it| it["name"] == SETTINGS)
            .filter_map(|it| it["namespace"].as_str())
            .collect();
        let home = match &found {
            all if all.contains(namespace) => namespace,
            all if all.contains(USUAL) => USUAL,
            all => all.first().copied().unwrap_or(USUAL),
        };
        home.to_owned()
    }

    /// What `flux` fetches first: the source a Kustomization names; a release's chart, and
    /// where that is from.
    async fn with_sources(
        &self,
        context: &Context,
        place: &Place,
        kinds: &[Kind],
    ) -> Result<Found, String> {
        let (it, name) = (self.whole_of(context, place).await?, spoken(place));
        let none = || format!("{name} names no source flux can fetch: nothing was run.");
        let flux = it.object.flux().ok_or_else(none)?;
        if flux.suspended.is_some() {
            return Err(format!(
                "{name} is suspended: Flux reconciles nothing until it is resumed."
            ));
        }
        let at = |key: &Key| {
            let kind = kinds.iter().find(|it| Role::of_kind(it) == Some(key.role));
            let kind =
                kind.ok_or_else(|| format!("{} serves no {}.", context.name, key.role.kind()))?;
            let namespace = key.namespace.as_deref();
            Ok::<_, String>(Place::new(kind.clone(), key.role.kind(), namespace, &key.name))
        };
        let keys = match (it.object.key.role, &flux.chart, &flux.source) {
            (Role::Kustomization, _, Some(source)) => vec![source.clone()],
            (Role::HelmRelease, Some(chart), _) if chart.role == Role::HelmChart => {
                let of = self.whole_of(context, &at(chart)?).await?;
                let source = of.object.flux().and_then(|it| it.source.clone());
                [chart.clone()].into_iter().chain(source).collect()
            }
            (Role::HelmRelease, Some(chart), _) => vec![chart.clone()],
            (Role::HelmRelease, None, Some(source)) => {
                let name = format!("{}-{}", place.namespace.as_deref().unwrap_or(""), place.name);
                vec![Key::new(Role::HelmChart, source.namespace.as_deref(), &name), source.clone()]
            }
            _ => return Err(none()),
        };
        let sources = keys.iter().map(at).collect::<Result<_, _>>()?;
        Ok(Found::Flux { uid: it.uid, generation: it.object.generation, sources })
    }

    /// By the labels of its records: nothing that is in one is asked for.
    async fn revisions(
        &self,
        context: &Context,
        record: &Record,
    ) -> Result<Vec<crate::tab::Revision>, String> {
        let Record { storage, namespace, release, .. } = record;
        let all = self.records_of(context, *storage, namespace, release).await?;
        Ok(all.into_iter().map(|it| (it.revision, it.object, it.status)).collect())
    }

    /// The newest first.
    async fn records_of(
        &self,
        context: &Context,
        storage: Storage,
        namespace: &str,
        release: &str,
    ) -> Result<Vec<Record>, String> {
        let name = format!("Helm release {namespace}/{release}");
        let body = self.body(context, storage.ask_of(namespace, release), &name).await?;
        let (records, next) = helm::records(&body, storage)
            .ok_or_else(|| format!("{name}'s records can't be read: nothing was run."))?;
        if next.is_some() {
            return Err(format!("{name} has more revisions than are read: nothing was run."));
        }
        let is_its = |it: &Record| it.release == release && it.namespace == namespace;
        let mut all: Vec<_> = records.into_iter().filter(is_its).collect();
        all.sort_by(|a, b| (b.revision, &b.object).cmp(&(a.revision, &a.object)));
        Ok(all)
    }
}

/// On a thread of its own: it reads files, or waits for a program. None where there is none.
async fn aside<T: Send + 'static>(does: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (says, said) = futures::channel::oneshot::channel();
    let thread = std::thread::Builder::new().name("overterm-kube".into());
    thread.spawn(move || drop(says.send(does()))).ok()?;
    said.await.ok()
}

fn version() -> Ask {
    Ask { path: "/version".into(), accept: "application/json" }
}

/// An object of theirs, whole.
struct Whole {
    uid: String,
    /// A number for all that its spec says: it may have a credential in it.
    spec: u64,
    object: gitops::Object,
    detail: Detail,
}

impl Whole {
    fn read(body: &[u8], place: &Place) -> Option<Self> {
        let object = gitops::Object::read(body, 0).ok()??;
        let is_its = Role::of_kind(&place.kind) == Some(object.key.role)
            && object.key.name == place.name
            && object.key.namespace == place.namespace
            && !object.is_deleting;
        let whole: Value = serde_json::from_slice(body).ok().filter(|_| is_its)?;
        let mut hasher = DefaultHasher::new();
        whole["spec"].to_string().hash(&mut hasher);
        Some(Self {
            uid: object.uid.clone().filter(|it| !it.is_empty())?,
            spec: hasher.finish(),
            detail: Detail::read(body).ok()?,
            object,
        })
    }

    fn syncs_itself(&self) -> bool {
        self.object.application().and_then(|it| it.auto_sync).is_some_and(|it| it.is_on)
    }

    fn is_at_work(&self) -> bool {
        let operation = self.object.application().and_then(|it| it.operation.as_ref());
        operation.is_some_and(|it| matches!(&*it.phase, "Running" | "Terminating"))
    }

    fn entries(&self) -> Vec<Deployed> {
        self.detail.history.iter().skip(1).filter(|it| it.id.is_some()).cloned().collect()
    }
}

#[cfg(all(test, unix))]
mod tests;
