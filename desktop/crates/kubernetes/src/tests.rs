//! The page against a made-up server: never a cluster, and no file of the person's.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Task, TestAppContext, VisualTestContext, Window,
    WindowHandle, px, size,
};
use overterm_agents::brief::Brief;
use overterm_kube::forward::{Failed, Forwards, Line};
use overterm_kube::settings::{Class, ContextSettings};
use overterm_kube::within::{Ended, Exec, Hears};
use overterm_kube::{Only, Opens, Way};
use overterm_kube_fake::Fake;
use overterm_kube_fake::api::{Api, Resource, acme, resource};
use overterm_kube_fake::lists::Streams;
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::problem::Problem;
use overterm_kube_rows::scope::Scope;
use overterm_net::Address;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{Folder, Platform};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{
    About, Checkout, ChromeTheme, Front, Host, Item, Panel, Row, Runs, Selected, Takes,
    TellCheckout, Workspace,
};

use crate::catalog::{Catalog, Section};
use crate::detail::metrics::apart::Apart;
use crate::page::{Over, Page};
use crate::panel::{Does, Typed};
use crate::picker::Of;
use crate::rail::Rail;
use crate::{
    Clusters, KUBERNETES, Kubernetes, KubernetesChart, KubernetesRail, KubernetesText, Options,
    clusters,
};

mod access;
mod agents;
mod changes;
mod changing;
mod charting;
mod compare;
mod detail;
mod docs;
mod editing;
mod files;
mod follows;
mod forwards;
mod gitops;
mod glance;
mod helm;
mod leading;
mod lists;
mod manifest;
mod metrics;
mod moved;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod pinned;
mod quick;
mod rail;
mod reach;
mod reaching;
mod resizing;
mod running;
mod runs;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod scale;
mod setting;
mod steering;
mod switcher;
mod template;
mod terminal;
mod typed;
mod used;
mod watches;

/// The small cluster, with what a page wants besides.
pub fn shop() -> Api {
    let mut api = acme();
    let whole =
        |plural, name, short| Resource { namespaced: false, ..resource(plural, name, short) };
    api.group("").versions[0].resources.extend([
        resource("secrets", "Secret", &[]),
        resource("configmaps", "ConfigMap", &["cm"]),
        resource("services", "Service", &["svc"]),
        whole("namespaces", "Namespace", &["ns"]),
    ]);
    api
}

/// What the page makes of that cluster, asked without a server between them.
pub fn discovery() -> Discovery {
    use overterm_kube_rows::cluster::Cluster;
    use overterm_kube_rows::wire::{Heard, Now, Step};
    let (api, mut cluster) = (shop(), Cluster::new(1));
    let now = Now { since: std::time::Duration::ZERO, clock: 0 };
    while cluster.discovery().is_none() {
        let Some(Step::Ask { request, ask, .. }) = cluster.next(now) else {
            panic!("it asks no more");
        };
        let (code, body) = api.answer(&ask.path, ask.accept);
        let body = body.to_string();
        cluster.heard(
            request,
            Heard::Answer { code, retry_after: None, body: body.as_bytes() },
            now,
        );
    }
    cluster.discovery().unwrap().clone()
}

pub fn catalog() -> Catalog {
    Catalog::new(&discovery())
}

const PODS: &str = "/api/v1/pods";
const DEPLOYMENTS: &str = "/apis/apps/v1/deployments";
const NAMESPACES: &str = "/api/v1/namespaces";
const DEFINITIONS: &str = "/apis/apiextensions.k8s.io/v1/customresourcedefinitions";

const CONFIG: &str = "contexts:
- {name: fake-dev, context: {cluster: shop, user: nobody, namespace: shop}}
- {name: fake-prod, context: {cluster: shop, user: nobody, namespace: payments}}
- {name: kind-shop, context: {cluster: shop, user: nobody}}
current-context: fake-dev
clusters:
- {name: shop, cluster: {server: 'https://shop.acme.example'}}
users:
- {name: nobody, user: {token: ghp_fake}}
";

/// A way that leads to the made-up server, and what became of all of them.
#[derive(Default)]
pub struct Doors {
    pub opened: Vec<String>,
    pub closed: usize,
    /// The paths that were asked for by them, as they were begun.
    pub asked: Vec<String>,
    pub fails: Option<Problem>,
    /// Those that let one request through.
    pub only: Vec<String>,
    /// The forwards, and why the next one fails.
    pub forwards: Vec<forwards::Made>,
    pub no_forward: Option<Failed>,
    /// What was run in containers, and what each says.
    pub runs: Vec<(String, Exec)>,
    pub answers: Option<Answers>,
    /// The programs there are besides, as they are called.
    pub tools: Vec<&'static str>,
    /// What a chart renders to, and what each was asked with.
    pub renders: Option<Result<String, String>>,
    pub rendered: Vec<(Vec<String>, Vec<u8>)>,
}

type Answers = Arc<dyn Fn(&Exec) -> (i32, Vec<u8>) + Send + Sync>;

struct Opener(std::net::SocketAddr, Arc<Mutex<Doors>>);
struct Door(std::net::SocketAddr, Arc<Mutex<Doors>>);

impl Opens for Opener {
    fn open(
        &self,
        context: &overterm_kube::Context,
        _: Option<&Service>,
        _: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        let mut doors = self.1.lock().unwrap();
        doors.opened.push(context.name.clone());
        match doors.fails.clone() {
            Some(problem) => Err(problem),
            None => Ok(Box::new(Door(self.0, self.1.clone()))),
        }
    }

    fn open_only(
        &self,
        context: &overterm_kube::Context,
        only: &Only,
        _: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        Ok(self.only(context, only))
    }

    fn forward(
        &self,
        context: &overterm_kube::Context,
        line: &Line,
        _: &Cancel,
    ) -> Result<Box<dyn Forwards>, Failed> {
        let mut doors = self.1.lock().unwrap();
        if let Some(failed) = doors.no_forward.clone() {
            return Err(failed);
        }
        let pid = 700 + doors.forwards.len() as u32;
        let made = forwards::Made::new(&context.name, line, pid);
        doors.forwards.push(made.clone());
        Ok(Box::new(forwards::Held(made)))
    }

    fn finds(&self, tool: overterm_kube::tab::Tool) -> Option<String> {
        let doors = self.1.lock().unwrap();
        doors.tools.contains(&tool.name()).then(|| tool.name().to_owned())
    }

    fn renders(&self, it: overterm_kube::tab::chart::Renders) -> Result<Vec<u8>, String> {
        let mut doors = self.1.lock().unwrap();
        doors.rendered.push((it.words, it.input));
        doors.renders.clone().ok_or("Nobody renders.")?.map(String::into_bytes)
    }

    fn exec(
        &self,
        context: &overterm_kube::Context,
        exec: Exec,
        mut hears: Hears<'static>,
        _: &Cancel,
    ) -> Result<Ended, String> {
        let answers = {
            let mut doors = self.1.lock().unwrap();
            doors.runs.push((context.name.clone(), exec.clone()));
            doors.answers.clone()
        };
        let (code, answer) = answers.ok_or("Nobody answers.")?(&exec);
        hears(&answer);
        Ok(Ended { code, said: String::new() })
    }
}

impl Opener {
    fn only(&self, context: &overterm_kube::Context, only: &Only) -> Box<dyn Way> {
        let said = format!("{} {}", context.name, only.said());
        self.1.lock().unwrap().only.push(said);
        Box::new(Door(self.0, self.1.clone()))
    }
}

impl Way for Door {
    fn address(&self) -> Address {
        Address::Tcp { host: self.0.ip().to_string(), port: self.0.port() }
    }

    fn asks(&self, path: &str) {
        self.1.lock().unwrap().asked.push(path.to_owned());
    }

    fn is_running(&self) -> bool {
        true
    }

    fn printed(&self) -> u64 {
        0
    }

    fn printed_since(&self, _: u64) -> String {
        String::new()
    }

    fn close(&self) {
        self.1.lock().unwrap().closed += 1;
    }
}

/// The page, and what takes a text in the place of the notes.
struct Noted(Kubernetes, Rc<RefCell<Vec<Selected>>>);

impl Panel for Noted {
    fn about(&self) -> &'static About {
        self.0.about()
    }

    fn view(&self) -> AnyView {
        self.0.view()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.set_shown(shown, window, cx);
    }

    fn look_at(&self, front: &Front, window: &mut Window, cx: &mut App) {
        self.0.look_at(front, window, cx);
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.apply(theme, cx);
    }

    fn rows(&self, front: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        self.0.rows(front, cx)
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        self.0.run(command, window, cx);
    }

    fn takes_text(&self, _: &App) -> Option<&'static str> {
        Some("To Note")
    }

    fn take_text(&self, it: Selected, _: &mut Window, _: &mut App) {
        self.1.borrow_mut().push(it);
    }
}

/// What the window asks of the app, with nothing of it but the page.
struct Scripted {
    kept: Rc<RefCell<Vec<Selected>>>,
    clusters: Entity<Clusters>,
    page: RefCell<Option<Entity<Page>>>,
    typed: Rc<RefCell<Vec<Typed>>>,
    told: RefCell<Vec<Brief>>,
    /// The checkout's panel is there as well, with who starts its git.
    beside: Option<Processes>,
    rail: RefCell<Option<Entity<Rail>>>,
    chart: RefCell<Option<Entity<Apart>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn ask_agent(
        &self,
        brief: Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.told.borrow_mut().push(brief);
    }

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
    }

    /// Each folder with a `.git` in it is one.
    fn tell_checkout(&self, folder: PathBuf, tells: TellCheckout, _: &App) -> Task<()> {
        let is_one = folder.join(".git").exists();
        let checkout = || Checkout { top: folder, branch: None, repository: None };
        let _ = tells.unbounded_send(is_one.then(checkout));
        // It is told as long as somebody has this.
        Task::ready(())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let typed = self.typed.clone();
        let types: crate::Types = Rc::new(move |_, line, _, _| {
            typed.borrow_mut().push(line);
        });
        let page = Kubernetes::new(self.clusters.clone(), types, window, cx);
        self.page.replace(Some(page.0.clone()));
        let rail = self.beside.as_ref().map(|it| KubernetesRail::new(&page, it, cx));
        self.rail.replace(rail.as_ref().map(|it| it.0.clone()));
        let rail = rail.map(|it| Rc::new(it) as Rc<dyn Panel>);
        let chart = KubernetesChart::new(&page, cx);
        self.chart.replace(Some(chart.0.clone()));
        let page = Noted(page, self.kept.clone());
        let text = KubernetesText::new(&page.0, window, cx);
        let both = [Rc::new(page) as Rc<dyn Panel>, Rc::new(chart), Rc::new(text)];
        both.into_iter().chain(rail).collect()
    }

    fn perform(&self, _: &ghostty_config::Action, _: &Workspace, _: &mut App) {}
}

pub fn options() -> Options {
    let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
    Options {
        is_on: true,
        kubeconfigs: Vec::new(),
        contexts: [("fake-prod".to_owned(), production)].into(),
        pinned: Vec::new(),
        favourites: Vec::new(),
        kubectl: None,
        helm: None,
        most: 4,
        idle: Duration::from_secs(600),
        streams: 10,
        debug_image: "busybox:1.36".into(),
        follows: 4,
        follows_writes: false,
        notifies: true,
        has_databases: true,
        has_apis: true,
        has_docker: true,
    }
}

/// A platform of its own, with a kubeconfig in the home that only it has.
pub fn platform() -> Platform {
    let platform = Platform::isolated(overterm_platform::App::OVERTERM).unwrap();
    let folder = platform.folders().path(Folder::Home).join(".kube");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("config"), CONFIG).unwrap();
    platform
}

/// A server with some of everything.
pub fn server() -> Fake {
    let fake = Fake::start();
    fake.serves(shop());
    fake.list(DEFINITIONS, |it| it.streams = Streams::Serves);
    fake.list(PODS, |pods| {
        pods.put("shop", "cart-7f9", "Running");
        pods.put("shop", "desk-2b1", "CrashLoopBackOff");
        pods.put("payments", "till-0", "Running");
    });
    fake.list(DEPLOYMENTS, |it| it.put("shop", "cart", "Running"));
    fake.list(NAMESPACES, |it| {
        ["shop", "payments", "tools"].iter().for_each(|name| it.put("", name, "Active"));
    });
    fake
}

pub fn made(fake: &Fake, options: Options, cx: &mut App) -> (Entity<Clusters>, Arc<Mutex<Doors>>) {
    made_in(&platform(), fake, options, cx)
}

fn made_in(
    platform: &Platform,
    fake: &Fake,
    options: Options,
    cx: &mut App,
) -> (Entity<Clusters>, Arc<Mutex<Doors>>) {
    let doors = Arc::<Mutex<Doors>>::default();
    let (address, theirs) = (fake.address(), doors.clone());
    let opener: crate::Opener =
        Arc::new(move |_, _| Box::new(Opener(address, theirs.clone())) as Box<dyn Opens>);
    let clusters = Clusters::opened_by(platform, opener, options, cx);
    (clusters, doors)
}

pub struct Stage {
    pub cx: VisualTestContext,
    pub window: WindowHandle<Workspace>,
    pub fake: Fake,
    pub doors: Arc<Mutex<Doors>>,
    pub clusters: Entity<Clusters>,
    host: Rc<Scripted>,
}

impl Stage {
    pub fn new(cx: &mut TestAppContext) -> Self {
        Self::with(options(), cx)
    }

    /// The page isn't on screen yet.
    pub fn with(options: Options, cx: &mut TestAppContext) -> Self {
        Self::beside(None, options, cx)
    }

    pub fn beside(beside: Option<Processes>, options: Options, cx: &mut TestAppContext) -> Self {
        Self::of(&platform(), beside, options, cx)
    }

    /// The app as it starts with what an earlier one kept there.
    fn of(
        platform: &Platform,
        beside: Option<Processes>,
        options: Options,
        cx: &mut TestAppContext,
    ) -> Self {
        cx.executor().allow_parking();
        let fake = server();
        let (clusters, doors) = cx.update(|cx| made_in(platform, &fake, options, cx));
        let host = Rc::new(Scripted {
            kept: Rc::default(),
            clusters: clusters.clone(),
            page: RefCell::default(),
            typed: Rc::default(),
            told: RefCell::default(),
            beside,
            rail: RefCell::default(),
            chart: RefCell::default(),
        });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&KUBERNETES], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, fake, doors, clusters, host };
        stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        stage.cx.run_until_parked();
        stage
    }

    /// With the pods of its first context there.
    pub fn shown(cx: &mut TestAppContext) -> Self {
        let mut stage = Self::new(cx);
        stage.toggle();
        stage.until("its pods are there", |it| it.names() == ["cart-7f9", "desk-2b1"]);
        stage
    }

    pub fn toggle(&mut self) {
        let window = self.window;
        window
            .update(&mut self.cx, |it, window, cx| it.show_panel("kubernetes", window, cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    pub fn page(&self) -> Entity<Page> {
        self.host.page.borrow().clone().unwrap()
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) -> R,
    ) -> R {
        let page = self.page();
        self.cx.update(|window, cx| page.update(cx, |it, cx| update(it, window, cx)))
    }

    /// The names in the list, from the top.
    pub fn names(&mut self) -> Vec<String> {
        self.update(|it, _, _| {
            (0..it.view.len())
                .filter_map(|at| it.row(at, |row, _| row.id().name.to_owned()))
                .collect()
        })
    }

    /// Waits for what comes by the connections, whose threads are real ones.
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "never so: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The paths the app asked for, in the order it did. Not what the server has heard:
    /// each request goes over a connection of its own, so one that was given up may reach
    /// it long after, and a later one before.
    pub fn all_asked(&self) -> Vec<String> {
        self.doors.lock().unwrap().asked.clone()
    }

    pub fn asked(&self, what: &str) -> usize {
        self.all_asked().iter().filter(|it| it.contains(what)).count()
    }

    pub fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub fn types(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// What the window's sheet was given for an agent.
    pub fn told(&mut self) -> Brief {
        self.until("an agent is to be asked", |it| !it.host.told.borrow().is_empty());
        self.host.told.borrow_mut().pop().unwrap()
    }

    pub fn has_told(&self) -> bool {
        !self.host.told.borrow().is_empty()
    }

    fn says(&mut self) -> String {
        self.update(|it, _, _| it.says.clone().unwrap_or_default())
    }
}

#[gpui::test]
fn nothing_is_read_before_it_is_looked_at(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert!(!stage.clusters.read_with(&stage.cx, |it, _| it.is_read));
    assert!(stage.all_asked().is_empty() && stage.doors.lock().unwrap().opened.is_empty());
    stage.toggle();
    stage.until("its pods are there", |it| it.names().len() == 2);
    // Of what there is to list, the pods and nothing else but the definitions, which say
    // what is served. And never but to read.
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
    let asked = stage.all_asked();
    let lists = asked.iter().filter(|it| it.contains("limit=") || it.contains("watch="));
    let others: Vec<_> = lists
        .filter(|it| !it.contains("/pods") && !it.contains("customresourcedefinitions"))
        .collect();
    assert!(others.is_empty(), "{others:?}");
}

#[gpui::test]
fn off_is_off(cx: &mut TestAppContext) {
    let mut stage = Stage::with(Options { is_on: false, ..options() }, cx);
    stage.toggle();
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert!(!stage.clusters.read_with(&stage.cx, |it, _| it.is_read));
    assert!(stage.all_asked().is_empty());
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options(), cx));
    stage.until("it is on", |it| it.names().len() == 2);
    stage
        .clusters
        .update(&mut stage.cx, |it, cx| it.set(Options { is_on: false, ..options() }, cx));
    stage.until("all is closed", |it| it.fake.watches() == 0);
    assert!(stage.names().is_empty());
}

#[gpui::test]
fn a_page_that_goes_closes_what_it_had_open(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("it is watched", |it| it.fake.watches() == 2);
    stage.toggle();
    stage.until("nothing is open", |it| it.fake.watches() == 0);
    let asked = stage.all_asked().len();
    stage.fake.list(PODS, |pods| pods.put("shop", "new-1", "Running"));
    stage.cx.executor().advance_clock(Duration::from_secs(300));
    stage.cx.run_until_parked();
    assert_eq!(stage.all_asked().len(), asked, "nobody looks");
    assert_eq!(stage.doors.lock().unwrap().closed, 0, "somebody may come back");
    stage.toggle();
    stage.until("it goes on", |it| it.names() == ["cart-7f9", "desk-2b1", "new-1"]);
    assert_eq!(stage.doors.lock().unwrap().opened.len(), 1);
    // The way goes when nobody has used it for as long as the settings say.
    stage.toggle();
    stage.until("nothing is open", |it| it.fake.watches() == 0);
    stage.cx.executor().advance_clock(Duration::from_secs(700));
    stage.until("the way is closed", |it| it.doors.lock().unwrap().closed > 0);
}

#[gpui::test]
fn only_the_kind_that_is_shown_is_followed(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("it is watched", |it| it.fake.watches() == 2);
    stage.types(":");
    stage.types("deploy");
    stage.keys("enter");
    stage.until("another kind", |it| it.names() == ["cart"]);
    // Two open as before, but the pods' gone and the deployments' begun: the
    // server hears of a closed watch when it hears, which on Windows was
    // after this looked, so two were the pods' and the other's then.
    stage.until("it alone is watched", |it| {
        let watched = it.asked("deployments?watch") + it.asked("deployments?allow");
        it.fake.watches() == 2 && (watched > 0 || it.asked("deployments") >= 2)
    });
    let pods = stage.asked("/pods");
    stage.fake.list(PODS, |pods| pods.put("shop", "new-1", "Running"));
    stage.cx.executor().advance_clock(Duration::from_secs(30));
    stage.cx.run_until_parked();
    assert_eq!(stage.asked("/pods"), pods);
    // Its section is open, and what a cluster doesn't have is said.
    assert!(stage.update(|it, _, _| it.open.contains(&Section::Workloads)));
    stage.types(":");
    stage.types("widgets");
    stage.keys("enter");
    assert_eq!(stage.says(), "This cluster has no kind “widgets”.");
    assert_eq!(stage.names(), ["cart"]);
}

#[gpui::test]
fn a_filter_is_held_to_the_rows_and_asks_only_for_labels(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let asked = stage.asked("/pods?limit");
    stage.types("/");
    stage.types("desk");
    assert_eq!(stage.names(), ["desk-2b1"]);
    assert_eq!(stage.asked("/pods?limit"), asked);
    // The first Escape clears it, the second leaves the field.
    stage.keys("escape");
    assert_eq!(stage.names().len(), 2);
    stage.keys("escape");
    stage.types("0");
    stage.until("all namespaces", |it| it.names().len() == 3);
    stage.types("/");
    stage.types("label:app=web");
    stage.until("the server is asked", |it| it.asked("labelSelector=app") > 0);
    let selectors = stage.update(|it, _, _| it.list_as_kubectl());
    assert_eq!(selectors.unwrap(), "kubectl --context fake-dev get po -A -l app=web");
}

#[gpui::test]
fn namespaces_are_picked_and_remembered(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    assert_eq!(stage.asked("/namespaces?"), 0, "nobody has asked for them");
    stage.types("n");
    // In the picker, which learns them a moment after the page has them.
    stage.until("they are listed", |it| {
        it.update(|it, _, _| match &it.over {
            Some(Over::Picker { picker, .. }) => ["payments", "shop", "tools"]
                .iter()
                .all(|name| picker.results().iter().any(|item| item.title == *name)),
            _ => false,
        })
    });
    stage.types("pay");
    // Beside the one that is shown.
    stage.keys("alt-enter");
    stage.until("both are listed", |it| it.names().contains(&"till-0".to_owned()));
    assert_eq!(stage.names().len(), 3);
    stage.keys("enter");
    stage.until("only that one", |it| it.names() == ["till-0"]);
    stage.until("their names are let go", |it| it.fake.watches() == 2);
    assert!(stage.update(|it, _, _| it.over.is_none()));
    // Another context has its own.
    stage.types(":");
    stage.types("ctx kind-shop");
    stage.keys("enter");
    stage.until("another", |it| {
        it.update(|it, _, _| it.looks.as_ref().unwrap().scope == Scope::of(["default"]))
    });
    stage.types("c");
    stage.types("fake-dev");
    stage.keys("enter");
    stage.until("the first again", |it| it.names() == ["till-0"]);
}

#[gpui::test]
fn a_name_is_typed_where_they_may_not_be_listed(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.fake.list(NAMESPACES, |it| it.refuses = vec![None]);
    stage.types("n");
    stage.until("it says so", |it| {
        it.update(|it, _, _| match &it.over {
            Some(Over::Picker { picker, .. }) => {
                picker.of == Of::Namespaces && picker.note.is_some()
            }
            _ => false,
        })
    });
    stage.types("payments");
    stage.keys("enter");
    stage.until("it is taken", |it| it.names() == ["till-0"]);
}

#[gpui::test]
fn what_would_change_something_says_why_it_doesnt(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.keys("down");
    stage.types("D");
    assert!(stage.says().starts_with("Only a node is drained"));
    stage.types("k");
    assert_eq!(stage.says(), "Copied as kubectl.");
    let line = stage.update(|it, _, _| it.as_kubectl()).unwrap();
    assert_eq!(line, "kubectl --context fake-dev -n shop get po cart-7f9 -o yaml");
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn production_is_what_was_marked(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let is_production = |stage: &mut Stage| {
        stage.update(|it, _, _| it.looks.as_ref().unwrap().context.is_production())
    };
    assert!(!is_production(&mut stage));
    stage.update(|it, _, cx| it.pick_context("fake-prod", cx));
    stage.until("its pods", |it| it.names() == ["till-0"]);
    assert!(is_production(&mut stage));
    // The mark is taken away: the cluster is the same, and is asked nothing again.
    let asked = stage.asked("/version");
    let none = Options { contexts: Default::default(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(none, cx));
    stage.until("it is no more", |it| !is_production(it));
    assert_eq!((stage.asked("/version"), stage.names()), (asked, vec!["till-0".to_owned()]));
}

#[gpui::test]
fn a_sign_in_that_is_over_is_offered(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.doors.lock().unwrap().fails = Some(Problem::AwsSignIn { profile: Some("acme".into()) });
    stage.toggle();
    stage.until("it failed", |it| {
        let page = it.page();
        it.cx.update(|_, cx| matches!(page.read(cx).stand(cx), overterm_kube::Stand::Failed(_)))
    });
    let opened = stage.doors.lock().unwrap().opened.len();
    stage.cx.executor().advance_clock(Duration::from_secs(120));
    stage.cx.run_until_parked();
    assert_eq!(stage.doors.lock().unwrap().opened.len(), opened, "it runs no program by itself");
    stage.doors.lock().unwrap().fails = None;
    stage.update(|it, _, cx| it.try_again(cx));
    stage.until("it goes on", |it| it.names().len() == 2);
}

/// Asks for the context whose cluster is at that address, as another page does.
fn seeks(stage: &mut Stage, server: &'static str) {
    let finds: crate::Finds = Box::new(move |all| {
        all.iter().rfind(|it| it.server.as_deref() == Some(server)).map(|it| it.name.clone())
    });
    let missing = "No context is of this cluster.".to_owned();
    let window = stage.window;
    window
        .update(&mut stage.cx, |it, window, cx| {
            crate::show_cluster(it, finds, missing, window, cx);
        })
        .unwrap();
    if !stage.clusters.read_with(&stage.cx, |it, _| it.is_read) {
        assert_eq!(stage.says(), "", "nobody knows yet");
    }
    stage.cx.run_until_parked();
}

#[gpui::test]
fn a_cluster_is_looked_for_once_the_contexts_are_read(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    seeks(&mut stage, "https://shop.acme.example");
    let looks =
        |it: &mut Stage| it.update(|it, _, _| it.looks.as_ref().map(|it| it.context.name.clone()));
    stage.until("it is there", |it| looks(it).is_some());
    assert_eq!(looks(&mut stage).as_deref(), Some("kind-shop"));
    // The page stays, and what it shows, where there is none.
    seeks(&mut stage, "https://other.acme.example");
    assert_eq!(stage.says(), "No context is of this cluster.");
    assert_eq!(looks(&mut stage).as_deref(), Some("kind-shop"));
    // It is gone to once it was added.
    let more = CONFIG.replace("contexts:", "contexts:\n- {name: new, context: {cluster: other}}");
    let more = more.replace(
        "clusters:",
        "clusters:\n- {name: other, cluster: {server: 'https://other.acme.example'}}",
    );
    let home = stage.clusters.read_with(&stage.cx, |it, _| {
        it.platform().folders().path(Folder::Home).join(".kube/config")
    });
    std::fs::write(home, more).unwrap();
    stage.until("it is there", |it| looks(it).as_deref() == Some("new"));
}
