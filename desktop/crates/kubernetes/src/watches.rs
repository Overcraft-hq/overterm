//! What the checkouts with an open tab deploy, watched while nobody looks at a cluster: what
//! begins to fail there marks their tabs. It is the one thing that is read of a cluster with
//! no page or panel on screen, so there is only so much of it.
//!
//! - **Only what a person bound, only while a tab of it is open, and only with
//!   `kubernetes.notifyOnFailure`**: the pods' rows and the Deployments' with their
//!   conditions, in the one namespace, by the binding's labels. No log, no numbers.
//! - **So many as `kubernetes.backgroundWatches` says**, those that were used last. A rollout
//!   that somebody follows takes one of the places.
//! - **The page goes before them**: their way is given up when it needs one, and nobody signs
//!   in for them in a browser.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Context as Cx, Entity, Task, Window};
use overterm_agents::attention::{Mark, Source};
use overterm_kube::{Client, Context, Kept, seed};
use overterm_kube_detail::object::Link;
use overterm_kube_gitops::binding::{Binding, Bindings};
use overterm_kube_gitops::health::Kind as Judged;
use overterm_kube_gitops::watching::{At, News, Trouble, Watched, used_last};
use overterm_kube_rows::ask::Carried;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::slots::For;
use overterm_layout::TabId;
use overterm_platform::real_path;
use overterm_window::Workspace;

use crate::clusters::Clusters;
use crate::going::{Going, To};
use crate::page::Page;
use crate::panel::KUBERNETES;
use crate::remembered;

/// Between two looks at which checkouts have a tab.
const LOOKS: Duration = Duration::from_secs(5);
/// What comes at once is looked at once.
const APART: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Watches {
    of: Vec<Watch>,
    /// How a binding names each checkout, by its top as a window has it.
    names: HashMap<PathBuf, String>,
    /// When a tab of each was looked at last, by the count of the looks.
    used: HashMap<String, u64>,
    looks: u64,
    /// The bindings, before anything else of this was read.
    before: Option<Bindings>,
    /// Of each checkout that would be watched why it isn't; `None`: it is.
    said: BTreeMap<String, Option<String>>,
    going: Option<Task<()>>,
    /// What each tab was marked for, until it is over.
    marked: HashMap<TabId, Marked>,
}

struct Marked {
    top: PathBuf,
    going: Going,
    /// `pod/web-7d9`.
    name: String,
}

struct Watch {
    at: At,
    context: Context,
    generation: u64,
    bound: Vec<Binding>,
    heard: Watched,
    _client: Client,
    pods: Kept<Follow>,
    rollouts: Kept<Follow>,
    _runs: [Task<()>; 4],
}

/// A tab's checkout, by its top.
struct Open {
    top: PathBuf,
    is_front: bool,
}

fn open(cx: &App) -> Vec<Open> {
    let mut all = Vec::<Open>::new();
    for window in overterm_window::windows(cx) {
        // One that is at its own work now is there the next time.
        let Ok(window) = window.read(cx) else { continue };
        let front = window.tabs().selected_id();
        for tab in window.tabs().iter() {
            let Some(checkout) = window.checkout(tab) else { continue };
            let is_front = front == Some(tab.id);
            match all.iter_mut().find(|it| it.top == checkout.top) {
                Some(it) => it.is_front |= is_front,
                None => all.push(Open { top: checkout.top.clone(), is_front }),
            }
        }
    }
    all
}

/// Where what fails is asked about.
fn why(trouble: &Trouble, at: &At) -> Going {
    let (kind, version, list) = match trouble.kind {
        Judged::Deployment => ("Deployment", "apps/v1", "deployments.apps"),
        _ => ("Pod", "v1", "pods"),
    };
    let link = Link::new(version, kind, Some(&at.namespace), &trouble.name);
    let (context, namespace) = (at.context.clone(), at.namespace.clone());
    Going { context, namespace, to: To::Why(list, link) }
}

/// Opens what the tab is marked for on this window's page, and tells an agent of it in the
/// window's sheet.
pub fn ask_why(clusters: &Entity<Clusters>, tab: TabId, window: &mut Window, cx: &mut App) {
    let clusters = clusters.clone();
    window.defer(cx, move |window, cx| {
        let marked = clusters.read(cx).watches.marked.get(&tab);
        let Some(going) = marked.map(|it| it.going.clone()) else { return };
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(KUBERNETES.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<Page>().ok()) {
            page.update(cx, |it, cx| it.go_to(going, cx));
        }
    });
}

/// Marks the tabs of these checkouts, or takes their marks away. Which they are.
fn marks(tops: &[PathBuf], words: Option<&str>, cx: &mut App) -> Vec<(TabId, PathBuf)> {
    let mut all = Vec::new();
    for handle in overterm_window::windows(cx) {
        let _ = handle.update(cx, |window, own, cx| {
            let its = |tab: &&overterm_layout::Tab| {
                window.checkout(tab).is_some_and(|it| tops.contains(&it.top))
            };
            let its: Vec<_> = window.tabs().iter().filter(its).collect();
            let top = |it| window.checkout(it).map(|of| of.top.clone());
            all.extend(its.iter().filter_map(|it| Some((it.id, top(it)?))));
            let panes: Vec<_> = its.iter().map(|it| it.focused).collect();
            for pane in panes {
                match words {
                    Some(words) => {
                        let _ = window.tell(pane, Source::Cluster, Mark::Failed, words, own, cx);
                    }
                    None => window.tell_no_more(pane, Source::Cluster, cx),
                }
            }
        });
    }
    all
}

impl Clusters {
    /// Watches from now on, for as long as the app runs.
    pub fn begin_watching(&mut self, cx: &mut Cx<Self>) {
        self.watches.going = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(next) = this.update(cx, |this, cx| this.looks_around(cx)) else { return };
                next.await;
                cx.background_executor().timer(LOOKS).await;
            }
        }));
    }

    /// Why what `checkout` deploys isn't watched while nobody looks: `Some(None)`, it is;
    /// `None`, nobody would.
    pub fn watches(&self, checkout: &str) -> Option<Option<&str>> {
        self.watches.said.get(checkout).map(Option::as_deref)
    }

    /// What of a cluster the tab is marked for, `pod/web-7d9`.
    pub fn marks_for(&self, tab: TabId) -> Option<&str> {
        self.watches.marked.get(&tab).map(|it| &*it.name)
    }

    fn looks_around(&mut self, cx: &mut Cx<Self>) -> Task<()> {
        let is_on = self.options().is_on && self.options().notifies;
        let open = if is_on { open(cx) } else { Vec::new() };
        if open.is_empty() {
            self.watch(&[], cx);
            return Task::ready(());
        }
        let known = |it: &Open| self.watches.names.contains_key(&it.top);
        let unnamed: Vec<_> =
            open.iter().filter(|it| !known(it)).map(|it| it.top.clone()).collect();
        let is_unread = !self.is_read && self.watches.before.is_none();
        let platform = is_unread.then(|| self.platform().clone());
        let reads = cx.background_executor().spawn(async move {
            let name = |top: PathBuf| {
                let real = real_path(&top).unwrap_or_else(|_| top.clone());
                (top, real.to_string_lossy().into_owned())
            };
            let names: Vec<_> = unnamed.into_iter().map(name).collect();
            // Why it can't be read is said where a checkout is bound.
            (names, platform.map(|it| remembered::bindings(&it).unwrap_or_default()))
        });
        cx.spawn(async move |this, cx| {
            let (names, bindings) = reads.await;
            let look = this.update(cx, |this, cx| {
                this.watches.names.extend(names);
                this.watches.names.retain(|top, _| open.iter().any(|it| it.top == *top));
                this.watches.before = bindings.or(this.watches.before.take());
                let is_bound = open.iter().any(|it| this.binding_of(it).is_some());
                // A page that is on screen has the files read.
                let is_wanted = is_bound && (!this.is_read || !this.is_looked_at());
                is_wanted.then(|| this.look_once(cx)).flatten()
            });
            let Ok(look) = look else { return };
            if let Some(look) = look {
                look.await;
            }
            let _ = this.update(cx, |this, cx| {
                this.watches.before = this.watches.before.take().filter(|_| !this.is_read);
                this.watch(&open, cx);
            });
        })
    }

    fn binding_of(&self, open: &Open) -> Option<&Binding> {
        let before = self.watches.before.as_ref().filter(|_| !self.is_read);
        let all = before.unwrap_or(&self.bindings);
        all.of(self.watches.names.get(&open.top)?)
    }

    /// These are open: what they are bound to is watched, and nothing else.
    fn watch(&mut self, open: &[Open], cx: &mut Cx<Self>) {
        self.watches.looks += 1;
        let looks = self.watches.looks;
        let bound: Vec<_> = open.iter().filter_map(|it| self.binding_of(it).cloned()).collect();
        for it in open.iter().filter(|it| it.is_front) {
            if let Some(name) = self.watches.names.get(&it.top) {
                self.watches.used.insert(name.clone(), looks);
            }
        }
        self.watches.used.retain(|it, _| bound.iter().any(|of| of.checkout == *it));
        let used = |it: &Binding| self.watches.used.get(&it.checkout).copied().unwrap_or_default();
        let most = self.options().follows.saturating_sub(self.follows.len());
        let wanted = used_last(bound.iter().map(|it| (At::of(it), used(it))), most);

        let is_over = |this: &Self, it: &Watch| {
            // Marked otherwise, or another cluster under its name: it is watched anew.
            let context = this.contexts.as_asked(&it.context);
            !wanted.contains(&it.at) || it.generation != this.generation || context.is_none()
        };
        let mut over = Vec::new();
        for it in std::mem::take(&mut self.watches.of) {
            let to = if is_over(self, &it) { &mut over } else { &mut self.watches.of };
            to.push(it);
        }
        for it in over {
            // Nobody would hear that it is over.
            let news = News { ended: it.heard.standing(), ..News::default() };
            self.tells_of(&it.bound, &[], news, cx);
        }
        let mut why = HashMap::new();
        for at in &wanted {
            let its: Vec<_> = bound.iter().filter(|it| At::of(it) == *at).cloned().collect();
            if let Some(it) = self.watches.of.iter_mut().find(|it| it.at == *at) {
                it.bound = its;
                why.insert(at, it.why());
                continue;
            }
            match self.begins(at, its, cx) {
                Ok(it) => {
                    why.insert(at, it.why());
                    self.watches.of.push(it);
                }
                Err(it) => drop(why.insert(at, Some(it))),
            }
        }
        let many = || {
            format!(
                "More bound checkouts have a tab open than kubernetes.backgroundWatches allows \
                 ({}), with the rollouts that are followed. Those you used last are watched.",
                self.options().follows
            )
        };
        let said = bound.iter().map(|it| {
            let why = why.get(&At::of(it)).cloned();
            (it.checkout.clone(), why.unwrap_or_else(|| Some(many())))
        });
        let said: BTreeMap<_, _> = said.collect();
        if said != self.watches.said {
            self.watches.said = said;
            cx.notify();
        }
    }

    fn begins(&self, at: &At, bound: Vec<Binding>, cx: &mut Cx<Self>) -> Result<Watch, String> {
        let Some(ways) = self.ways() else {
            return Err(self.failed.clone().unwrap_or_else(|| "The kubeconfig isn't read.".into()));
        };
        let Some(context) = self.contexts.get(&at.context).cloned() else {
            return Err(format!("Your kubeconfig has no context “{}”.", at.context));
        };
        let (tells, mut told) = mpsc::unbounded::<()>();
        let tell = Arc::new(move || drop(tells.unbounded_send(())));
        let (client, serves) = Client::new(ways, &context, For::Watch, || {});
        // Nobody asks what else the server has.
        client.cluster().with(|it, now| it.look(false, now));
        let selectors = Selectors { label: at.selector.clone(), field: None };
        let follow = |kind: Kind, carried: Carried| {
            let list = List::within(kind, Scope::of([&at.namespace]), Limits::default());
            let follow = Follow::new(list, seed()).of(&selectors).with(carried);
            let tell = tell.clone();
            let (follow, runs) = client.follow(follow, move || tell());
            follow.with(|it, now| it.look(true, now));
            (follow, cx.background_executor().spawn(runs))
        };
        let (pods, first) = follow(Kind::pods(), Carried::Nothing);
        let deployments = Kind::new("apps", "v1", "deployments", true);
        let (rollouts, second) = follow(deployments, Carried::Object);
        let of = at.clone();
        let hears = cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.hears(&of, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(APART).await;
            }
        });
        Ok(Watch {
            at: at.clone(),
            context,
            generation: self.generation,
            bound,
            heard: Watched::default(),
            _runs: [cx.background_executor().spawn(serves), first, second, hears],
            _client: client,
            pods,
            rollouts,
        })
    }

    /// Something came of one of its lists.
    fn hears(&mut self, at: &At, cx: &mut Cx<Self>) {
        let Some(it) = self.watches.of.iter_mut().find(|it| it.at == *at) else { return };
        let heard = &mut it.heard;
        let pods = it.pods.read(|it| it.list().rows().map(|rows| heard.pods(rows)));
        let rollouts = it.rollouts.read(|it| it.list().rows().map(|rows| heard.rollouts(rows)));
        let mut news = News::default();
        for it in [pods, rollouts].into_iter().flatten() {
            news.began.extend(it.began);
            news.ended.extend(it.ended);
        }
        let (bound, standing, why) = (it.bound.clone(), it.heard.standing(), it.why());
        for it in &bound {
            let said = self.watches.said.get_mut(&it.checkout);
            if let Some(said) = said.filter(|it| **it != why) {
                said.clone_from(&why);
                cx.notify();
            }
        }
        self.tells_of(&bound, &standing, news, cx);
    }

    fn tells_of(&self, bound: &[Binding], standing: &[Trouble], news: News, cx: &mut Cx<Self>) {
        for binding in bound {
            let named = self.watches.names.iter().filter(|it| *it.1 == binding.checkout);
            let tops: Vec<_> = named.map(|it| it.0.clone()).collect();
            let is_its = |it: &&Trouble| it.is_of(binding);
            let context = self.contexts.get(&binding.context);
            let context = context.map_or(&*binding.context, Context::title);
            let began = news.began.iter().rfind(is_its).map(|it| {
                let more = news.began.iter().filter(is_its).count() - 1;
                let more = if more > 0 { format!(" (and {more} more)") } else { String::new() };
                let at = At::of(binding);
                let words = overterm_agents::shown::line(&(it.said(context, &at) + &more));
                let what = if it.kind == Judged::Deployment { "deploy" } else { "pod" };
                let name = overterm_agents::shown::line(&format!("{what}/{}", it.name));
                (words, name, why(it, &at))
            });
            let is_over = news.ended.iter().any(|it| it.is_of(binding))
                && !standing.iter().any(|it| it.is_of(binding));
            if began.is_some() || is_over {
                // Not while this is changed: a window's page looks at it.
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let tabs = marks(&tops, began.as_ref().map(|it| &*it.0), cx);
                    let _ = this.update(cx, |this, _| {
                        let marked = &mut this.watches.marked;
                        // Of a tab that is closed too.
                        marked.retain(|_, it| !tops.contains(&it.top));
                        let Some((_, name, going)) = began else { return };
                        marked.extend(tabs.into_iter().map(|(tab, top)| {
                            (tab, Marked { top, going: going.clone(), name: name.clone() })
                        }));
                    });
                });
            }
        }
    }
}

impl Watch {
    /// Why nothing of it would be heard now.
    fn why(&self) -> Option<String> {
        let title = self.context.title();
        let of = |what: &str, follow: &Kept<Follow>| {
            follow.read(|follow| {
                let list = follow.list();
                let refused = list.refused().next().map(|it| &it.1.message);
                let why = refused.or(follow.stopped().map(|it| &it.message));
                let why = why.or(list.busy().map(|it| &it.message));
                match why {
                    Some(why) => Some(format!("{what} of {title} can't be watched: {why}")),
                    None if list.rows().is_none() => Some("The watches begin…".into()),
                    None => None,
                }
            })
        };
        of("The pods", &self.pods).or_else(|| of("The Deployments", &self.rollouts))
    }
}
