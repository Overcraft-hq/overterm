//! The sidebar's panel of a checkout: what it deploys, as a person bound it to a context and
//! a namespace, how that is, and what deploys it.
//!
//! - **It reads only while it is the panel on screen.** A panel that goes lets go of every
//!   list it followed and of the rows. What was read of the whole cluster stays a few minutes,
//!   as the page's GitOps section does.
//! - **On a context marked as production nothing is listed across the cluster** until the
//!   person presses for it: of what a mark names, each object is asked for by itself. Where
//!   the marks can't be read, that holds too.
//! - **It changes nothing in a cluster**: what does is asked for on the page
//!   ([`sends`]). And the binding is Overterm's: never a file in the
//!   repository.

mod form;
mod forwards;
mod reach;
pub mod reading;
mod rows;
mod runs;
mod sends;
mod view;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyView, App, AppContext as _, Context as Cx, Entity, FocusHandle, KeyDownEvent, ScrollHandle,
    Subscription, Task, WeakEntity, Window,
};
use overterm_git::review::Source;
use overterm_kube::{Client, Context, Kept, seed};
use overterm_kube_detail::JSON;
use overterm_kube_detail::object::Link;
use overterm_kube_gitops::beside::Marks;
use overterm_kube_gitops::binding::{Binding, KINDS};
use overterm_kube_gitops::checkout::bound::{self, Seen};
use overterm_kube_gitops::checkout::deploys::{Across, Answered, Deploys, Read, deploys, wanted};
use overterm_kube_gitops::checkout::{Asked, deploys as lines};
use overterm_kube_gitops::detail::manages;
use overterm_kube_gitops::health::Kind;
use overterm_kube_gitops::object::{Key, Object, Role};
use overterm_kube_gitops::summary::served;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::{Kind as Listed, escaped};
use overterm_kube_rows::list::List;
use overterm_kube_rows::overview::Part;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::Occasion;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::clusters::{Clusters, wall};
use crate::gitops::{self, GitOps};
use crate::going::{Going, To};
use crate::page::Page;
use crate::panel::{KUBERNETES, Kubernetes};

use self::form::Form;
use self::reach::{Reaches, Reviews};
pub use self::reading::{Place, ask, top_of};
use self::rows::Lines;

pub static KUBERNETES_RAIL: About = About {
    id: "kubernetes-panel",
    // The page is "Kubernetes" in the menus.
    name: "Kubernetes Panel",
    icon: Icon::KUBERNETES,
    key: None,
    stands: Stands::Beside,
    commands: &[],
};

/// What comes at once is drawn at once.
const APART: Duration = Duration::from_millis(250);
/// So many objects are asked for one by one, and how long each may be.
const ASKED: usize = 8;
const LONGEST: usize = 4 << 20;
/// How often those are asked for again, for nobody follows them.
const AGAIN: Duration = Duration::from_secs(60);

/// The panel as a window has it.
pub struct KubernetesRail(pub(crate) Entity<Rail>);

impl KubernetesRail {
    /// `page`: the window's, where what is pressed opens.
    pub fn new(page: &Kubernetes, processes: &Processes, cx: &mut Cx<Workspace>) -> Self {
        let (workspace, page, processes) = (cx.weak_entity(), page.0.clone(), processes.clone());
        Self(cx.new(|cx| Rail::new(page, processes, workspace, cx)))
    }
}

impl Panel for KubernetesRail {
    fn about(&self) -> &'static About {
        &KUBERNETES_RAIL
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}

impl KubernetesRail {
    /// Who shows a review of a checkout: the review page.
    pub fn on_review(
        &self,
        opens: impl Fn(PathBuf, Source, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.reviews = Some(Rc::new(opens)));
    }
}

/// Whose checkout it is.
enum Here {
    /// It isn't known yet.
    Unread,
    NoTab,
    /// The tab in front is in no repository.
    Nowhere,
    Is(Arc<Place>),
}

struct Followed {
    of: Kind,
    follow: Kept<Follow>,
    _runs: Task<()>,
}

/// What is bound, while it is looked at.
struct Looks {
    binding: Binding,
    context: Context,
    generation: u64,
    client: Rc<Client>,
    _runs: Task<()>,
    workloads: Vec<Followed>,
    pods: Option<Followed>,
    warnings: Option<Followed>,
    discovery: Option<Discovery>,
    problem: Option<Status>,
    /// What was read of the whole cluster, once it may be.
    gitops: Option<(Entity<GitOps>, Subscription)>,
    /// Somebody pressed for that where it isn't done by itself.
    is_pressed: bool,
    owners: Vec<Answered>,
    asking: Option<(Vec<Key>, Task<()>)>,
}

pub struct Rail {
    pub clusters: Entity<Clusters>,
    page: Entity<Page>,
    workspace: WeakEntity<Workspace>,
    processes: Processes,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    is_shown: bool,
    folder: Option<PathBuf>,
    here: Here,
    placing: Option<Task<()>>,
    looks: Option<Looks>,
    pub lines: Lines,
    pub deploys: Deploys,
    pub reaches: Reaches,
    reviews: Option<Reviews>,
    /// Why what was pressed isn't done.
    says: Option<String>,
    pub form: Option<Form>,
    renames: Option<forwards::Renames>,
    /// The line that the keyboard stands on.
    keyed: Option<view::Name>,
    /// Another of these since a making began makes that worth nothing.
    round: u64,
    making: Option<Task<()>>,
    is_new: bool,
    ages: Option<Task<()>>,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
    _hears: [Subscription; 2],
}

impl Rail {
    pub fn new(
        page: Entity<Page>,
        processes: Processes,
        workspace: WeakEntity<Workspace>,
        cx: &mut Cx<Self>,
    ) -> Self {
        let (tells, mut told) = mpsc::unbounded::<()>();
        let _told = cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.heard(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(APART).await;
            }
        });
        let clusters = page.read(cx).clusters.clone();
        let own = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.clusters.update(cx, |it, cx| it.show(own, false, cx));
        })
        .detach();
        let _hears = [
            cx.observe(&clusters, |this, _, cx| this.sync(cx)),
            // What it points at is said while nothing is bound.
            cx.observe(&page, |this, _, cx| {
                if this.is_shown && this.looks.is_none() {
                    cx.notify();
                }
            }),
        ];
        Self {
            clusters,
            page,
            workspace,
            processes,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            is_shown: false,
            folder: None,
            here: Here::Unread,
            placing: None,
            looks: None,
            lines: Lines::default(),
            deploys: Deploys::default(),
            reaches: Reaches::default(),
            reviews: None,
            says: None,
            form: None,
            renames: None,
            keyed: None,
            round: 0,
            making: None,
            is_new: false,
            ages: None,
            tells,
            _told,
            _hears,
        }
    }

    fn apply(&mut self, theme: &ChromeTheme, cx: &mut Cx<Self>) {
        self.theme = *theme;
        self.color_form(cx);
        cx.notify();
    }

    // Whose it is.

    fn set_shown(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        let own = cx.entity_id();
        self.clusters.update(cx, |it, cx| it.show(own, is_shown, cx));
        if is_shown {
            self.place(cx);
            self.sync(cx);
            self.ages = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(AGAIN).await;
                    let again = this.update(cx, |this, cx| {
                        this.ask_again(cx);
                        this.look_again(cx);
                        // A warning is of the last hour only.
                        this.heard(cx);
                    });
                    if again.is_err() {
                        return;
                    }
                }
            }));
            return;
        }
        (self.placing, self.ages, self.making) = (None, None, None);
        self.rest(cx);
    }

    /// Nobody looks: nothing is followed, and no row is kept.
    fn rest(&mut self, cx: &mut Cx<Self>) {
        self.round += 1;
        (self.lines, self.deploys) = Default::default();
        self.reaches.rest();
        let Some(looks) = &mut self.looks else { return };
        (looks.workloads, looks.pods, looks.asking) = (Vec::new(), None, None);
        looks.warnings = None;
        looks.owners.clear();
        looks.client.cluster().with(|it, now| it.look(false, now));
        if let Some((gitops, _)) = &looks.gitops {
            gitops.update(cx, |it, cx| it.look(false, cx));
        }
    }

    fn look_at(&mut self, front: &Front, cx: &mut Cx<Self>) {
        if self.folder == front.directory {
            return;
        }
        self.folder = front.directory.clone();
        if self.is_shown {
            self.place(cx);
        }
    }

    /// Reads the checkout of the tab in front.
    fn place(&mut self, cx: &mut Cx<Self>) {
        let is_on = self.clusters.read(cx).options().is_on;
        let Some(folder) = self.folder.clone().filter(|_| is_on) else {
            (self.placing, self.here) = (None, Here::NoTab);
            return self.sync(cx);
        };
        if matches!(self.here, Here::NoTab) {
            self.here = Here::Unread;
        }
        let platform = self.clusters.read(cx).platform().clone();
        let processes = self.processes.clone();
        let (of, theirs) = (folder, platform.clone());
        let top = cx.background_executor().spawn(async move { top_of(&of, &theirs) });
        self.placing = Some(cx.spawn(async move |this, cx| {
            let top = top.await;
            let is_same = this.update(cx, |this, cx| this.found(top.as_deref(), cx));
            let Some(top) = top.filter(|_| is_same.is_ok()) else { return };
            let read = cx
                .background_executor()
                .spawn(async move { Place::read(&top, &platform, &processes) });
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.here = Here::Is(Arc::new(read));
                this.sync(cx);
                this.make(cx);
            });
        }));
    }

    /// Of another checkout nothing of this one is shown while that is read.
    fn found(&mut self, top: Option<&std::path::Path>, cx: &mut Cx<Self>) {
        let has = match &self.here {
            Here::Is(place) => Some(&*place.checkout.root),
            _ => None,
        };
        if top.is_some() && has == top {
            return;
        }
        self.here = if top.is_some() { Here::Unread } else { Here::Nowhere };
        self.reaches = Reaches::default();
        (self.form, self.keyed, self.renames) = (None, None, None);
        self.sync(cx);
    }

    fn checkout(&self) -> Option<&Arc<Place>> {
        match &self.here {
            Here::Is(place) => Some(place),
            _ => None,
        }
    }

    /// As if the tab in front were in it.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub fn stands_in(&mut self, place: Place, theme: &ChromeTheme, cx: &mut Cx<Self>) {
        self.set_shown(true, cx);
        self.here = Here::Is(Arc::new(place));
        Self::apply(self, theme, cx);
        self.sync(cx);
    }

    #[cfg(test)]
    pub fn has_read(&self) -> bool {
        self.checkout().is_some()
    }

    fn binding(&self, cx: &App) -> Option<Binding> {
        self.clusters.read(cx).bindings.of(&self.checkout()?.name).cloned()
    }

    // What is bound.

    /// Goes by the checkout, its binding, the contexts and the settings as they are now.
    fn sync(&mut self, cx: &mut Cx<Self>) {
        if !self.is_shown {
            return;
        }
        cx.notify();
        // It was off, and the checkout wasn't looked for.
        if matches!(self.here, Here::NoTab)
            && self.folder.is_some()
            && self.clusters.read(cx).options().is_on
        {
            return self.place(cx);
        }
        let binding = self.binding(cx);
        let clusters = self.clusters.read(cx);
        let can = clusters.ways().is_some();
        let context = binding.as_ref().filter(|_| can);
        let context = context.and_then(|it| clusters.contexts.get(&it.context)).cloned();
        let Some((binding, context)) = binding.zip(context) else {
            if self.looks.take().is_some() {
                self.empty();
            }
            return;
        };
        let generation = clusters.generation;
        let is_same = |it: &Looks| {
            it.generation == generation && it.binding == binding && it.context.is_same_way(&context)
        };
        match self.looks.as_mut().filter(|it| is_same(it)) {
            Some(looks) => looks.context = context,
            None => self.look(binding, context, cx),
        }
        self.follow(cx);
        self.heard(cx);
    }

    fn empty(&mut self) {
        self.round += 1;
        (self.lines, self.deploys, self.making) = Default::default();
    }

    fn look(&mut self, binding: Binding, context: Context, cx: &mut Cx<Self>) {
        let tell = self.tell();
        let clusters = self.clusters.read(cx);
        let Some(ways) = clusters.ways() else { return };
        let (client, runs) = Client::new(ways, &context, For::Asked, tell);
        let generation = clusters.generation;
        self.empty();
        self.looks = Some(Looks {
            binding,
            context,
            generation,
            client: Rc::new(client),
            _runs: cx.background_executor().spawn(runs),
            workloads: Vec::new(),
            pods: None,
            warnings: None,
            discovery: None,
            problem: None,
            gitops: None,
            is_pressed: false,
            owners: Vec::new(),
            asking: None,
        });
    }

    fn tell(&self) -> impl Fn() + Send + Sync + 'static {
        let tells = self.tells.clone();
        move || drop(tells.unbounded_send(()))
    }

    /// The bound workloads and their pods, in their one namespace.
    fn follow(&mut self, cx: &mut Cx<Self>) {
        let tells = Arc::new(self.tell());
        let Some(looks) = self.looks.as_mut().filter(|it| it.workloads.is_empty()) else { return };
        looks.client.cluster().with(|it, now| it.look(true, now));
        let (binding, client) = (&looks.binding, &looks.client);
        let selectors = Selectors { label: binding.selector.clone(), field: None };
        let follow = |of: Kind, kind: Listed, keeps: bool| {
            let scope = Scope::of([&binding.namespace]);
            let list = List::within(kind, scope, Limits::default());
            let follow = Follow::new(list, seed()).of(&selectors);
            let follow = if keeps { follow.keeping(bound::keep) } else { follow };
            let tell = tells.clone();
            let (follow, runs) = client.follow(follow, move || tell());
            follow.with(|it, now| it.look(true, now));
            Followed { of, follow, _runs: cx.background_executor().spawn(runs) }
        };
        // Every node has some of a DaemonSet's: one is looked for where it is named.
        let kinds = KINDS.iter().map(|it| &it.0);
        let kinds = kinds.filter(|it| **it != Kind::DaemonSet || binding.names(it));
        let workloads = kinds.map(|it| {
            let plural = it.name().to_lowercase() + "s";
            follow(it.clone(), Listed::new("apps", "v1", &plural, true), true)
        });
        let workloads = workloads.collect();
        let pods = follow(Kind::of("", "Pod"), Listed::pods(), false);
        // Of the whole namespace: what goes wrong beside it may be why.
        let list = List::within(
            Listed::new("", "v1", "events", true),
            Scope::of([&binding.namespace]),
            Limits::default(),
        );
        let warns = Follow::new(list, seed()).of(&Part::Warnings.selectors());
        let tell = tells.clone();
        let (warns, runs) = client.follow(warns, move || tell());
        warns.with(|it, now| it.look(true, now));
        let runs = cx.background_executor().spawn(runs);
        let warns = Followed { of: Kind::of("", "Event"), follow: warns, _runs: runs };
        (looks.workloads, looks.pods) = (workloads, Some(pods));
        looks.warnings = Some(warns);
    }

    /// Something came.
    fn heard(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = self.looks.as_mut().filter(|_| self.is_shown) else { return };
        looks.client.cluster().read(|cluster| {
            if cluster.news() {
                looks.problem = cluster.problem().cloned();
                looks.discovery = cluster.discovery().cloned();
            }
        });
        let mut lines = Lines::default();
        for list in &looks.workloads {
            list.follow.read(|it| lines.workloads(&list.of, it, &looks.binding));
        }
        if let Some(pods) = &looks.pods {
            pods.follow.read(|it| lines.pods(it, &looks.binding));
        }
        if let Some(warnings) = &looks.warnings {
            warnings.follow.read(|it| lines.warnings(it, wall()));
        }
        self.lines = lines;
        self.ask_what_runs(cx);
        self.look_across(cx);
        self.ask(cx);
        self.make(cx);
        cx.notify();
    }

    // What deploys it.

    /// Whether the whole cluster is looked at: not by itself on what is marked as production.
    fn may_look_across(looks: &Looks) -> bool {
        looks.is_pressed || !looks.context.is_as_production()
    }

    fn look_across(&mut self, cx: &mut Cx<Self>) {
        let (window, focus, theme) = (self.workspace.clone(), self.focus.clone(), self.theme);
        let Some(looks) = &mut self.looks else { return };
        if !Self::may_look_across(looks) {
            looks.gitops = None;
            return;
        }
        let Some(discovery) = &looks.discovery else { return };
        let (gitops, _) = looks.gitops.get_or_insert_with(|| {
            let place = gitops::Place {
                page: None,
                window,
                focus,
                client: looks.client.clone(),
                context: looks.context.name.clone(),
                agents_place: looks.context.name.clone(),
                may: looks.context.settings.accessible_namespaces.clone(),
                scope: Scope::all(),
            };
            let made = cx.new(|cx| GitOps::new(place, theme, cx));
            let hears = cx.observe(&made, |this, _, cx| this.make(cx));
            (made, hears)
        });
        gitops.update(cx, |it, cx| {
            it.look(true, cx);
            it.discovered(discovery, cx);
        });
    }

    /// The person wants it looked at.
    pub(crate) fn find(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &mut self.looks else { return };
        looks.is_pressed = true;
        self.heard(cx);
    }

    fn seen(looks: &Looks) -> Vec<Seen> {
        let of = |list: &Followed| list.follow.read(|it| rows::seen(&list.of, it, &looks.binding));
        looks.workloads.iter().flat_map(of).collect()
    }

    /// Whether an Application here says what Argo CD deploys, by what is known.
    fn has_applications(looks: &Looks, cx: &App) -> bool {
        let Some(discovery) = &looks.discovery else { return false };
        let marks = looks.gitops.as_ref().map(|it| &it.0.read(cx).made.marks);
        served(discovery).any(|it| it.0 == Role::Application)
            && !matches!(marks, Some(Some(Marks::All(_))))
    }

    /// Asks for those that the marks name, one by one.
    fn ask(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let Some(discovery) = &looks.discovery else { return };
        let seen = Self::seen(looks);
        let mut keys = wanted(&seen, Self::has_applications(looks, cx));
        keys.truncate(ASKED);
        let is_asked = looks.asking.as_ref().is_some_and(|it| it.0 == keys);
        let is_known = keys.iter().all(|key| looks.owners.iter().any(|it| it.key == *key));
        if keys.is_empty() || is_asked || is_known {
            return;
        }
        let members: Vec<_> = seen.iter().map(|it| it.member.key.clone()).collect();
        let client = looks.client.clone();
        let asks = keys.iter().map(|key| {
            let served = served(discovery).find(|it| it.0 == key.role).map(|it| it.1.kind.clone());
            let (key, members) = (key.clone(), members.clone());
            let asked = served.map(|kind| {
                let path = kind.path(key.namespace.as_deref()) + "/" + &escaped(&key.name);
                client.get_at_most(LONGEST, Ask { path, accept: JSON })
            });
            async move {
                let nothing =
                    |asked| Answered { key: key.clone(), asked, object: None, manages: Vec::new() };
                let Some(asked) = asked else { return nothing(Asked::NotThere) };
                let answer = match asked.await {
                    Ok(answer) if answer.code == 200 => answer.body,
                    Ok(answer) if answer.code == 404 => return nothing(Asked::NotThere),
                    _ => return nothing(Asked::Unread),
                };
                let Ok(Some(object)) = Object::read(&answer, wall()) else {
                    return nothing(Asked::Unread);
                };
                let its = members.into_iter().filter(|it| manages(&answer, it).unwrap_or(false));
                Answered { manages: its.collect(), object: Some(object), ..nothing(Asked::There) }
            }
        });
        let all = futures::future::join_all(asks.collect::<Vec<_>>());
        let all = cx.background_executor().spawn(all);
        let task = cx.spawn(async move |this, cx| {
            let answers = all.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(looks) = &mut this.looks {
                    looks.owners = answers;
                }
                this.make(cx);
            });
        });
        if let Some(looks) = &mut self.looks {
            looks.asking = Some((keys, task));
        }
    }

    /// What was asked for is of a minute ago.
    fn ask_again(&mut self, cx: &mut Cx<Self>) {
        if let Some(looks) = &mut self.looks {
            // They stay until others are there.
            looks.asking = None;
            let before = std::mem::take(&mut looks.owners);
            self.ask(cx);
            if let Some(looks) = &mut self.looks {
                looks.owners = before;
            }
        }
        cx.notify();
    }

    fn make(&mut self, cx: &mut Cx<Self>) {
        self.is_new = true;
        self.make_on(cx);
    }

    /// One at a time, off the main thread: a cluster may have a thousand Applications.
    fn make_on(&mut self, cx: &mut Cx<Self>) {
        if !self.is_shown || !self.is_new || self.making.is_some() {
            return;
        }
        let Some((looks, place)) = self.looks.as_ref().zip(self.checkout().cloned()) else {
            return;
        };
        if looks.discovery.is_none() {
            return;
        }
        let bound = Self::seen(looks);
        let owners = looks.owners.clone();
        let has_applications = Self::has_applications(looks, cx);
        let (context, namespace) = (looks.context.name.clone(), looks.binding.namespace.clone());
        let across = looks.gitops.as_ref().and_then(|it| {
            let it = it.0.read(cx);
            let objects = it.objects()?;
            let made = &it.made;
            let is_reading = made.is_reading || made.marks.is_none();
            Some((objects, made.held.apps.clone(), made.unread.clone(), is_reading))
        });
        self.is_new = false;
        let round = self.round;
        let made = cx.background_executor().spawn(async move {
            let across = across.map(|(objects, apps, unread, is_reading)| {
                let objects: Vec<Object> = objects.read(|it| it.iter().cloned().collect());
                (objects, apps, unread, is_reading)
            });
            let across = across.as_ref().map(|(objects, apps, unread, is_reading)| Across {
                objects,
                apps,
                unread,
                is_reading: *is_reading,
            });
            deploys(&Read {
                checkout: &place.checkout,
                manifests: &place.manifests,
                context: &context,
                namespace: &namespace,
                bound: &bound,
                owners: &owners,
                has_applications,
                across,
                now: wall(),
            })
        });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                if this.round == round {
                    this.deploys = made;
                    this.reach(cx);
                    this.ask_what_runs(cx);
                    cx.notify();
                }
                this.make_on(cx);
            });
        }));
    }

    /// Whether something of the whole cluster is still to come.
    fn is_looking(&self, cx: &App) -> bool {
        let Some(looks) = &self.looks else { return false };
        let is_going_on = |it: &GitOps| it.made.is_reading || it.made.marks.is_none();
        match &looks.gitops {
            Some((gitops, _)) => is_going_on(gitops.read(cx)),
            None => looks.discovery.is_none() && looks.problem.is_none(),
        }
    }

    // What a person does.

    /// Everything anew: the checkout's files too.
    fn try_again(&mut self, cx: &mut Cx<Self>) {
        self.reaches = Reaches::default();
        self.place(cx);
        let Some(looks) = &mut self.looks else { return };
        let name = looks.context.name.clone();
        looks.client.cluster().with(|it, now| it.retry(Occasion::Press, now));
        for list in looks.workloads.iter().chain(&looks.pods).chain(&looks.warnings) {
            list.follow.with(|it, _| it.retry(Occasion::Press));
        }
        if let Some((gitops, _)) = &looks.gitops {
            gitops.update(cx, |it, cx| it.try_again(cx));
        }
        self.clusters.update(cx, |it, _| it.retry(&name, Occasion::Press));
        self.ask_again(cx);
    }

    /// Opens it on the page.
    fn open(&mut self, to: Option<To>, window: &mut Window, cx: &mut Cx<Self>) {
        let going = self.looks.as_ref().zip(to).map(|(looks, to)| Going {
            context: looks.binding.context.clone(),
            namespace: looks.binding.namespace.clone(),
            to,
        });
        let (workspace, page) = (self.workspace.clone(), self.page.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.show_page(KUBERNETES.id, window, cx));
            if let Some(going) = going {
                page.update(cx, |it, cx| it.go_to(going, cx));
            }
        });
    }

    /// Where a line leads to.
    fn leads_to(&self, name: &view::Name) -> Option<To> {
        match name {
            view::Name::Object(kind, name) => {
                let namespace = Some(&*self.looks.as_ref()?.binding.namespace);
                let (list, version) = match kind.as_str() {
                    "Pod" => ("pods", "v1"),
                    "StatefulSet" => ("statefulsets.apps", "apps/v1"),
                    "DaemonSet" => ("daemonsets.apps", "apps/v1"),
                    _ => ("deployments.apps", "apps/v1"),
                };
                Some(To::Object(list, Link::new(version, kind, namespace, name)))
            }
            view::Name::Warning(_) => Some(To::Overview),
            view::Name::Deploys(name) => {
                let line = self.deploys.lines.iter().find(|it: &&lines::Line| it.name == *name)?;
                line.goes.clone().map(To::Deploys)
            }
        }
    }

    /// The same place, where an agent is asked why it isn't well. A warning is about what
    /// may be gone, and leads to none.
    fn asks_of(&self, name: &view::Name) -> Option<To> {
        match self.leads_to(name)? {
            To::Object(kind, link) => Some(To::Why(kind, link)),
            To::Deploys(goes) => Some(To::WhyDeploys(goes, Vec::new())),
            _ => None,
        }
    }

    fn unbind(&mut self, cx: &mut Cx<Self>) {
        let Some(name) = self.checkout().map(|it| it.name.clone()) else { return };
        self.clusters.update(cx, |it, cx| it.unbind(&name, cx));
        self.sync(cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        let keystroke = &event.keystroke;
        let is_typing = self.form.is_some() || self.renames.is_some();
        if is_typing || keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "up" | "down" => {
                let names = self.names();
                let at = names.iter().position(|it| Some(it) == self.keyed.as_ref());
                let is_down = keystroke.key == "down";
                let last = names.len().saturating_sub(1);
                let to = match (at, is_down) {
                    (Some(at), true) => (at + 1).min(last),
                    (Some(at), false) => at.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => last,
                };
                self.keyed = names.get(to).cloned();
            }
            "enter" => {
                let Some(to) = self.keyed.as_ref().and_then(|it| self.leads_to(it)) else { return };
                self.open(Some(to), window, cx);
            }
            "a" => {
                let Some(name) = self.keyed.clone().filter(|it| self.asks_of(it).is_some()) else {
                    return;
                };
                self.ask_agent(&name, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}
