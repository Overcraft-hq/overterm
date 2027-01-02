//! The tools against a made-up cluster.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

use futures::FutureExt as _;
use futures::executor::ThreadPool;
use futures::task::SpawnExt as _;
use overterm_bridge::Trial;
use overterm_kube::settings::{Class, ContextSettings};
use overterm_kube::{Clock, Context, Kubeconfigs, Limits, Only, Opens, Way};
use overterm_kube_fake::api::{Api, Group, Resource, acme, resource, version};
use overterm_kube_fake::{Fake, Reply};
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::problem::Problem;
use overterm_kube_rows::wire::Now;
use overterm_net::{Address, Net};
use overterm_platform::process::Cancel;
use overterm_platform::{App, Folder, Platform};
use serde_json::json;

use super::*;

mod facts;
mod metrics;
mod objects;
mod rows;
mod why;

/// 2026-09-21T14:13:20Z, and it stays that. Only waits are real ones.
const NOW: i64 = 1_790_000_000_000;

struct Still(Instant);

impl Clock for Still {
    fn now(&self) -> Now {
        Now { since: self.0.elapsed(), clock: NOW }
    }

    fn sleep_until(&self, _: Duration) -> BoxFuture<'static, ()> {
        futures::future::pending().boxed()
    }
}

/// All contexts lead to the one server.
struct Opener(SocketAddr);

struct Open(SocketAddr);

impl Opens for Opener {
    fn open(&self, _: &Context, _: Option<&Service>, _: &Cancel) -> Result<Box<dyn Way>, Problem> {
        Ok(Box::new(Open(self.0)))
    }

    fn open_only(&self, _: &Context, _: &Only, _: &Cancel) -> Result<Box<dyn Way>, Problem> {
        panic!("a way that changes something, for an agent")
    }
}

impl Way for Open {
    fn address(&self) -> Address {
        Address::Tcp { host: self.0.ip().to_string(), port: self.0.port() }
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

    fn close(&self) {}
}

const ALL: &str = "contexts:
- {name: dev, context: {cluster: acme, user: nobody, namespace: shop}}
- {name: prod, context: {cluster: acme, user: nobody}}
- {name: kind-local, context: {cluster: acme, user: nobody}}
current-context: prod
users:
- {name: nobody, user: {token: ghp_fake}}
";

/// The app, as a test wants it.
#[derive(Clone, Default)]
struct Given {
    text: Option<&'static str>,
    selected: Option<&'static str>,
    scopes: Vec<(&'static str, Scope)>,
    binding: Option<Binding>,
    worktree: Option<fn(&str) -> Worktree>,
    /// What the person marked couldn't be read.
    is_unread: bool,
    settings: BTreeMap<String, ContextSettings>,
}

struct Made {
    given: Given,
    contexts: Contexts,
    ways: Ways,
}

impl Host for Made {
    fn clusters(&self, pane: &str) -> BoxFuture<'static, Result<Clusters, String>> {
        assert_eq!(pane, "trial");
        let own = |it: &&'static str| (*it).to_owned();
        let clusters = Clusters {
            contexts: self.contexts.clone(),
            problems: Vec::new(),
            ways: self.ways.clone(),
            selected: self.given.selected.as_ref().map(own),
            scopes: self.given.scopes.iter().map(|it| (own(&it.0), it.1.clone())).collect(),
            binding: self.given.binding.clone(),
        };
        futures::future::ready(Ok(clusters)).boxed()
    }

    fn worktree(&self, top: &str) -> Option<Worktree> {
        Some(self.given.worktree?(top))
    }

    fn marks_are_read(&self) -> bool {
        !self.given.is_unread
    }
}

struct World {
    fake: Fake,
    trial: Trial,
    /// The ways are kept by it.
    _pool: ThreadPool,
}

fn net() -> Net {
    static NET: LazyLock<Net> = LazyLock::new(|| Net::new().unwrap());
    NET.clone()
}

/// A small cluster's kinds.
fn api() -> Api {
    let mut api = acme();
    let whole =
        |plural, name, short| Resource { namespaced: false, ..resource(plural, name, short) };
    api.group("").versions[0].resources.extend([
        resource("secrets", "Secret", &[]),
        resource("configmaps", "ConfigMap", &["cm"]),
        resource("services", "Service", &["svc"]),
        whole("namespaces", "Namespace", &["ns"]),
    ]);
    api.group("apps").versions[0].resources.push(resource("replicasets", "ReplicaSet", &["rs"]));
    let batch = version("v1", vec![resource("jobs", "Job", &[])]);
    api.groups.push(Group { name: "batch", versions: vec![batch] });
    api
}

impl World {
    fn new() -> Self {
        Self::with(Given { selected: Some("dev"), ..Given::default() })
    }

    fn with(mut given: Given) -> Self {
        let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
        given.settings.entry("prod".into()).or_insert(production);
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let file = platform.folders().make(Folder::Home).unwrap().join("contexts");
        std::fs::write(&file, given.text.unwrap_or(ALL)).unwrap();
        let environment = platform.environment().with("KUBECONFIG", &file);
        let mut files = Kubeconfigs::of(&platform, &environment, &[]);
        let contexts = files.read(&given.settings, SystemTime::now()).contexts;

        let fake = Fake::start();
        fake.serves(api());
        fake.says("/version", Some(Reply::json(200, "{}")));
        let limits = Limits { most: 2, idle: Duration::from_secs(600) };
        let clock = Arc::new(Still(Instant::now()));
        let ways = Ways::new(net(), clock, Opener(fake.address()), limits, || {});
        ways.tell(&contexts);
        let pool = ThreadPool::builder().pool_size(2).create().unwrap();
        pool.spawn(ways.keep()).unwrap();
        let agents = Agents::new(Arc::new(Made { given, contexts, ways }));
        let nobody = |_: &_| panic!("nobody is asked: nothing is changed");
        let trial = Trial::new(vec![agents.feature(|| true)], nobody).unwrap();
        Self { fake, trial, _pool: pool }
    }

    fn says(&self, path: &str, answer: Value) {
        self.fake.says(path, Some(Reply::json(200, answer.to_string())));
    }

    fn refuses(&self, path: &str, code: u16, message: &str) {
        let answer = json!({"kind": "Status", "code": code, "message": message,
            "reason": if code == 403 { "Forbidden" } else { "NotFound" }});
        self.fake.says(path, Some(Reply::json(code, answer.to_string())));
    }

    fn call(&self, tool: &str, arguments: Value) -> String {
        self.trial.call(tool, arguments).unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    fn fails(&self, tool: &str, arguments: Value) -> String {
        self.trial.call(tool, arguments).expect_err(tool)
    }

    /// What was asked, but for what the server serves and that it is there.
    fn asked(&self) -> Vec<String> {
        let paths = self.fake.requests();
        assert!(paths.iter().all(|it| it.method == "GET"), "{:?}", self.fake.asked());
        let is_own = |it: &String| {
            let ends = ["/api", "/apis", "/version", "/api/v1", "/openapi/v3"];
            let path = it.split('?').next().unwrap_or("");
            !ends.contains(&path) && !(path.starts_with("/apis/") && path.split('/').count() <= 4)
        };
        paths.into_iter().map(|it| it.path).filter(is_own).collect()
    }
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// What is said otherwise than in Swift, where an agent may do more.
const OTHERS: [&str; 2] = ["k8s_contexts", "k8s_helm"];

/// Swift's names, words and arguments.
#[test]
fn the_tools_are_the_ones_that_swift_has() {
    let world = World::new();
    drop(world);
    struct Nobody;
    impl Host for Nobody {
        fn clusters(&self, _: &str) -> BoxFuture<'static, Result<Clusters, String>> {
            unreachable!()
        }

        fn marks_are_read(&self) -> bool {
            true
        }
    }
    let feature = Agents::new(Arc::new(Nobody)).feature(|| true);
    let swift = overterm_answers::load("bridge", "tools");
    for tool in feature.tools() {
        let own = tool.described();
        let theirs = swift.cases().iter().find(|case| case.answer["name"] == own["name"]);
        let theirs = &theirs.unwrap_or_else(|| panic!("no {}", own["name"])).answer;
        let is_other = OTHERS.iter().any(|it| own["name"] == *it);
        assert_eq!(*theirs != own, is_other, "{}", own["name"]);
    }
    assert_eq!(feature.tools().len(), ANSWERS.len());
}

/// The way to a change begins with a question to the person, and nothing here asks one.
#[test]
fn no_tool_knows_how_something_is_changed() {
    let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut looked = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            if path.is_dir() {
                folders.extend((name != "tests").then_some(path));
                continue;
            }
            if name == "tests.rs" || path.extension().is_none_or(|it| it != "rs") {
                continue;
            }
            looked += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for word in ["ways.asks(", ".change(", "Confirmed", "Changing", "kube::change", "Only"]
            {
                assert!(!text.contains(word), "{word} in {}", path.display());
            }
        }
    }
    assert!(looked > 10, "{looked} files");
    let feature = Agents::new(Arc::new(made())).feature(|| true);
    for tool in feature.tools() {
        let said = tool.described();
        assert_eq!(said["annotations"]["readOnlyHint"], true, "{}", said["name"]);
    }
}

/// Any context may be production then.
#[test]
fn there_are_no_tools_while_the_marks_are_not_read() {
    let given = Given { selected: Some("dev"), is_unread: true, ..Given::default() };
    let world = World::with(given);
    for (tool, _) in ANSWERS {
        let why = world.fails(tool, json!({"kind": "pods", "name": "web"}));
        assert!(why.contains("kubernetes.contexts"), "{tool}: {why}");
    }
    assert_eq!(world.fake.asked(), [""; 0]);
}

#[test]
fn off_is_said() {
    let host = Made { given: Given::default(), ..made() };
    let trial = Trial::new(vec![Agents::new(Arc::new(host)).feature(|| false)], |_| panic!());
    let why = trial.unwrap().call("k8s_contexts", json!({})).unwrap_err();
    assert!(why.contains("Settings ▸ Kubernetes"), "{why}");
}

fn made() -> Made {
    let ways = Ways::new(
        net(),
        Arc::new(Still(Instant::now())),
        Opener(([127, 0, 0, 1], 9).into()),
        Limits { most: 1, idle: Duration::from_secs(1) },
        || {},
    );
    Made { given: Given::default(), contexts: Contexts::default(), ways }
}

#[test]
fn contexts_say_what_they_are_and_nothing_of_where() {
    let said = World::new().call("k8s_contexts", json!({}));
    let lines = lines(&said);
    assert!(lines[0].contains("(* the one the tools use unless told another)"), "{said}");
    assert_eq!(lines[1], "* dev — remote, writable for Overterm (not for agents); namespace shop");
    assert!(lines[2].starts_with("  prod — PRODUCTION, "), "{said}");
    assert!(lines[2].ends_with("; namespace default; kubectl's current context"), "{said}");
    assert!(lines[3].starts_with("  kind-local — local, "), "{said}");
    for hidden in ["ghp_fake", "nobody", "acme", "127.0.0.1"] {
        assert!(!said.contains(hidden), "{said}");
    }
}

/// Somebody's production is often enough what `kubectl` was used with last.
#[test]
fn kubectls_own_context_is_never_taken() {
    let world = World::with(Given::default());
    let why = world.fails("k8s_get", json!({"kind": "pods"}));
    assert_eq!(why, "Name a “context”: dev, prod, kind-local.");
    let said = world.call("k8s_contexts", json!({}));
    assert!(said.contains("None is selected on the Kubernetes page"), "{said}");
    assert_eq!(world.fake.asked(), [""; 0]);
}

fn binding(context: &str, namespace: &str) -> Binding {
    let (context, namespace) = (context.into(), namespace.into());
    Binding { checkout: "/work/shop".into(), context, namespace, ..Binding::default() }
}

#[test]
fn a_checkouts_binding_comes_before_what_is_selected() {
    let binding = binding("kind-local", "web");
    let world =
        World::with(Given { selected: Some("prod"), binding: Some(binding), ..Given::default() });
    world.says("/api/v1/namespaces/web/pods", rows::table(&["Name"], &[]));
    let said = world.call("k8s_get", json!({"kind": "pods"}));
    assert_eq!(said, "Context kind-local, namespace web.\nNo pods.");
}

#[test]
fn a_context_that_is_not_there_is_said_with_those_that_are() {
    let world = World::new();
    let why = world.fails("k8s_get", json!({"kind": "pods", "context": "nope"}));
    assert_eq!(why, "No context “nope” in the kubeconfig. It has: dev, prod, kind-local.");
    for (namespace, says) in [("a/b", "isn't a namespace's name"), ("a,../b", "isn't a list of")] {
        let why = world.fails("k8s_get", json!({"kind": "pods", "namespace": namespace}));
        assert!(why.contains(says), "{why}");
    }
    let why = world.fails("k8s_get", json!({"kind": "wat"}));
    assert_eq!(why, "dev serves no kind “wat”.");
}

#[test]
fn production_is_said_first() {
    let world = World::new();
    world.says("/api/v1/namespaces/default/pods", rows::table(&["Name"], &[]));
    let said = world.call("k8s_get", json!({"kind": "pods", "context": "prod"}));
    let first = "PRODUCTION context prod (read only: change nothing there), namespace default.";
    assert_eq!(lines(&said)[0], first);
}
