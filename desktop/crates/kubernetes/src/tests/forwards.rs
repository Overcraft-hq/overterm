//! Port forwards from the key to the list, with a made-up `kubectl`.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::TestAppContext;
use overterm_kube::forward::{Target, To};
use overterm_kube_fake::Reply;
use overterm_platform::kept;
use overterm_window::{Shade, WordIs};
use serde_json::json;

use super::changing::allows;
use super::*;
use crate::forwards::{Goes, State, Wanted};
use crate::page::Shows;

const CART: &str = "/api/v1/namespaces/shop/pods/cart-7f9";
const TILL: &str = "/api/v1/namespaces/payments/pods/till-0";

#[derive(Clone)]
pub struct Made {
    context: String,
    pub line: Line,
    pid: u32,
    runs: Arc<AtomicBool>,
}

impl Made {
    pub fn new(context: &str, line: &Line, pid: u32) -> Self {
        let runs = Arc::new(AtomicBool::new(true));
        Self { context: context.to_owned(), line: line.clone(), pid, runs }
    }

    pub fn is_running(&self) -> bool {
        self.runs.load(Ordering::SeqCst)
    }

    pub fn ends(&self) {
        self.runs.store(false, Ordering::SeqCst);
    }
}

/// As the core's own, it ends when it is let go of.
pub struct Held(pub Made);

impl Drop for Held {
    fn drop(&mut self) {
        self.close();
    }
}

impl Forwards for Held {
    fn is_running(&self) -> bool {
        self.0.runs.load(Ordering::SeqCst)
    }

    fn pid(&self) -> u32 {
        self.0.pid
    }

    fn said(&self) -> String {
        "error: lost connection to pod".into()
    }

    fn close(&self) {
        self.0.runs.store(false, Ordering::SeqCst);
    }
}

pub fn serves(fake: &Fake) {
    allows(fake, true);
    for (path, name) in [(CART, "cart-7f9"), (TILL, "till-0")] {
        let ports = json!([
            {"name": "http", "containerPort": 8080}, {"name": "admin", "containerPort": 9090},
        ]);
        let pod = json!({
            "apiVersion": "v1", "kind": "Pod",
            "metadata": {"name": name, "uid": "u-1"},
            "spec": {"containers": [{"name": "web", "ports": ports}]},
            "status": {"phase": "Running"},
        });
        fake.says(path, Some(Reply::json(200, pod.to_string())));
    }
}

impl Stage {
    fn on_one(context: &str, options: Options, cx: &mut TestAppContext) -> Self {
        Self::on_one_of(&platform(), context, options, cx)
    }

    fn on_one_of(
        platform: &Platform,
        context: &str,
        options: Options,
        cx: &mut TestAppContext,
    ) -> Self {
        let mut stage = Self::of(platform, None, options, cx);
        serves(&stage.fake);
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        let (name, first) =
            (context.to_owned(), ["till-0", "cart-7f9"][usize::from(context == "fake-dev")]);
        stage.update(|it, _, cx| it.pick_context(&name, cx));
        stage.until("its pods", |it| it.names().first().is_some_and(|it| it == first));
        stage.keys("down");
        stage
    }

    pub fn states(&mut self) -> Vec<State> {
        let all =
            |it: &Clusters, _: &App| it.forwards().iter().map(|it| it.state.clone()).collect();
        self.clusters.read_with(&self.cx, all)
    }

    pub fn made(&self) -> Vec<Made> {
        self.doors.lock().unwrap().forwards.clone()
    }

    pub fn goes(&mut self, many: usize) -> Made {
        self.until("it listens", |it| {
            it.made().len() == many && matches!(it.states().last(), Some(State::Goes(_)))
        });
        self.made().pop().unwrap()
    }

    /// The card's field, once it is there.
    fn card(&mut self) -> String {
        self.until("the card is there", |it| it.field().is_some());
        self.field().unwrap()
    }

    fn field(&mut self) -> Option<String> {
        self.update(|it, _, cx| match &it.over {
            Some(Over::Forward { field, .. }) => Some(field.read(cx).text().to_owned()),
            _ => None,
        })
    }

    fn passes_by(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            self.cx.run_until_parked();
        }
    }

    fn card_why(&mut self) -> Option<String> {
        self.update(|it, _, _| match &it.over {
            Some(Over::Forward { why, .. }) => why.clone(),
            _ => None,
        })
    }
}

#[gpui::test]
fn a_port_is_chosen_and_forwarded(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("f");
    assert!(stage.card().ends_with(":8080"));
    stage.keys("down");
    let second = stage.card();
    assert!(second.ends_with(":9090"));
    stage.keys("up up");
    assert_eq!(stage.card(), second, "it goes round");
    stage.keys("enter");
    let made = stage.goes(1);
    assert_eq!(made.context, "fake-dev");
    assert_eq!(
        (&*made.line.namespace, &*made.line.to.pod, made.line.to.port),
        ("shop", "cart-7f9", 9090)
    );
    assert_eq!(second, format!("{}:9090", made.line.local));
    assert!(stage.question_of().is_none() && stage.host.typed.borrow().is_empty());
    let said = format!("127.0.0.1:{} → pod/cart-7f9:9090", made.line.local);
    assert!(stage.says().starts_with(&said), "{}", stage.says());
    // The object's own is opened by its key.
    stage.types("o");
    let url = format!("http://127.0.0.1:{}", made.line.local);
    assert!(matches!(&stage.host.typed.borrow()[..], [Typed::Address(it)] if *it == url));
    // Nothing but the review was sent.
    let sent = stage.fake.requests();
    assert!(sent.iter().all(|it| it.method == "GET" || it.path.ends_with("accessreviews")));
}

#[gpui::test]
fn what_cant_be_the_near_end_says_why(cx: &mut TestAppContext) {
    let theirs = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = theirs.local_addr().unwrap().port();
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("f");
    stage.card();
    for (typed, says) in [
        ("x".to_owned(), "1 to 65535"),
        ("80:8080".to_owned(), "under 1024"),
        (format!("{port}:8080"), "Something on this computer"),
    ] {
        stage.types(&typed);
        assert_eq!(stage.card_why(), None);
        stage.keys("enter");
        stage.until("it says why", |it| it.card_why().is_some());
        assert!(stage.card_why().unwrap().contains(says), "{typed}");
        stage.update(|it, _, cx| {
            let Some(Over::Forward { field, .. }) = &it.over else { panic!("it is closed") };
            field.clone().update(cx, |it, cx| it.select_all(cx));
        });
    }
    assert!(stage.states().is_empty());
}

#[gpui::test]
fn the_quick_one_is_opened_once_it_listens(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    let made = stage.goes(1);
    assert_eq!(made.line.to.port, 8080);
    assert!((30_000..40_000).contains(&made.line.local));
    stage.until("it is opened", |it| it.host.typed.borrow().len() == 1);
}

#[gpui::test]
fn production_is_asked_about_once_a_target(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-prod", options(), cx);
    stage.types("F");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert!(asks.is_grave && asks.title == "Forward a port of production?");
    assert_eq!(asks.scope.unwrap(), "PRODUCTION · fake-prod · namespace payments");
    stage.keys("escape");
    assert_eq!(stage.says(), "Nothing was forwarded.");
    assert!(stage.states().is_empty());
    stage.types("F");
    stage.until("it asks again", |it| it.question_of().is_some());
    stage.keys("enter");
    stage.goes(1);
    stage.types("F");
    stage.goes(2);
    assert!(stage.question_of().is_none());
}

#[gpui::test]
fn one_that_ends_is_started_again_and_given_up(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    let first = stage.goes(1);
    let port = first.line.local;
    stage.doors.lock().unwrap().no_forward =
        Some(Failed { why: "unable to listen".into(), is_for_good: false });
    first.ends();
    // Between the tries lie two minutes.
    stage.until("it is given up", |it| {
        it.passes_by(1);
        it.states()[0].is_stopped()
    });
    let State::Stopped(why) = stage.states().remove(0) else { unreachable!() };
    assert_eq!(why, "unable to listen — given up after 8 tries");
    // A person may ask again, for the same port.
    stage.doors.lock().unwrap().no_forward = None;
    stage.types("9");
    stage.keys("down");
    stage.types("r");
    let second = stage.goes(2);
    assert_eq!(second.line.local, port);
    // What fails for good isn't tried twice.
    let failed = Failed { why: "nobody is signed in".into(), is_for_good: true };
    stage.doors.lock().unwrap().no_forward = Some(failed);
    second.ends();
    stage.until("it stopped", |it| it.states()[0].is_stopped());
    assert_eq!(stage.states()[0], State::Stopped("nobody is signed in".into()));
}

#[gpui::test]
fn nothing_is_read_while_no_page_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    let made = stage.goes(1);
    let looks = stage.asked(CART);
    stage.until("its pod is looked at", |it| it.asked(CART) > looks);
    stage.toggle();
    stage.passes_by(1);
    let looks = stage.asked(CART);
    stage.passes_by(20);
    assert!(made.is_running());
    made.ends();
    // A look that was on its way as the page went is still answered.
    stage.until("it waits", |it| matches!(it.states()[..], [State::Waits(_)]));
    stage.passes_by(20);
    assert_eq!(stage.asked(CART), looks);
    assert!(matches!(stage.states()[..], [State::Waits(_)]));
    stage.toggle();
    stage.goes(2);
}

#[gpui::test]
fn one_whose_pod_is_gone_stops(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    stage.goes(1);
    stage.fake.says(CART, None);
    stage.until("it stopped", |it| it.states()[0].is_stopped());
    assert_eq!(stage.states()[0], State::Stopped("pod/cart-7f9 is gone".into()));
}

#[gpui::test]
fn the_section_lists_and_stops_them(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("9");
    assert!(stage.update(|it, _, _| it.shows == Shows::Forwards));
    stage.update(|it, _, cx| it.show_kind("pods", cx));
    stage.until("its pods", |it| !it.names().is_empty());
    stage.keys("down");
    for many in [1, 2] {
        stage.types("F");
        stage.goes(many);
    }
    stage.types("9");
    stage.keys("home enter");
    let urls = || {
        let of = |it: &Typed| match it {
            Typed::Address(it) => it.clone(),
            it => panic!("{it:?}"),
        };
        stage.host.typed.borrow().iter().map(of).collect::<Vec<_>>()
    };
    let all = urls();
    assert_eq!(all.last(), all.first(), "the first of the list");
    stage.types("k");
    let copied = |stage: &mut Stage| {
        let window = stage.window;
        window.read_with(&stage.cx, |it, cx| it.copied(cx)).unwrap().unwrap()
    };
    let port = stage.made()[0].line.local;
    assert_eq!(
        copied(&mut stage),
        format!("kubectl --context fake-dev port-forward -n shop pod/cart-7f9 {port}:8080")
    );
    stage.press("Copy 1");
    assert_eq!(copied(&mut stage), format!("http://127.0.0.1:{port}"));
    stage.press("Stop 1");
    assert_eq!(stage.states().len(), 1);
    assert!(!stage.made()[0].is_running() && stage.made()[1].is_running());
    // By its process, as Activity frees a port.
    let pid = stage.made()[1].pid;
    let stops = |it: &mut Clusters, cx: &mut Context<Clusters>| {
        (it.stop_forward_of(1, cx), it.stop_forward_of(pid, cx))
    };
    assert_eq!(stage.clusters.update(&mut stage.cx, stops), (false, true));
    assert!(stage.states().is_empty());
}

#[gpui::test]
fn it_never_goes_where_its_name_leads_now(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    stage.goes(1);
    let moved = CONFIG.replace("shop.acme.example", "other.acme.example");
    let of = |it: &Clusters, _: &App| it.platform().folders().path(Folder::Home).to_owned();
    let home = stage.clusters.read_with(&stage.cx, of);
    std::fs::write(home.join(".kube/config"), moved).unwrap();
    stage.until("it stopped", |it| it.states()[0].is_stopped());
    assert!(stage.states()[0].said().contains("fake-dev is another cluster"));
    let again = |it: &mut Clusters, cx: &mut Context<Clusters>| it.start_forward_again(1, cx);
    stage.clusters.update(&mut stage.cx, again);
    assert!(stage.states()[0].is_stopped());
    let off = Options { is_on: false, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(off, cx));
    assert!(stage.states().is_empty());
}

#[gpui::test]
fn who_may_not_is_told_so(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    allows(&stage.fake, false);
    stage.types("f");
    stage.until("it is looked at", |it| it.update(|it, _, _| it.changing.is_none()));
    let why = "you may not create pods/portforward in shop: ask acme";
    assert!(stage.says().ends_with(why), "{}", stage.says());
    // It changes no object: a read-only context has it.
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    let of = Options { contexts: [("fake-dev".to_owned(), read_only)].into(), ..options() };
    let mut stage = Stage::on_one("fake-dev", of, cx);
    stage.types("F");
    stage.goes(1);
}

#[gpui::test]
fn one_that_is_productions_by_now_is_asked_about_again(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    let failed = Failed { why: "nobody is signed in".into(), is_for_good: true };
    let made = stage.goes(1);
    stage.doors.lock().unwrap().no_forward = Some(failed);
    made.ends();
    stage.until("it stopped", |it| it.states()[0].is_stopped());
    stage.doors.lock().unwrap().no_forward = None;
    let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
    let marked = Options { contexts: [("fake-dev".to_owned(), production)].into(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(marked, cx));
    stage.until("it is marked", |it| {
        it.clusters
            .read_with(&it.cx, |it, _| it.forwards()[0].context.as_ref().unwrap().is_production())
    });
    stage.types("9");
    stage.types("r");
    stage.until("it asks", |it| it.question_of().is_some());
    assert!(stage.states()[0].is_stopped());
    stage.keys("enter");
    stage.goes(2);
}

// After a restart.

fn file(platform: &Platform) -> PathBuf {
    platform.folders().path(Folder::Support).join("Kubernetes/forwards.json")
}

fn written(platform: &Platform) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(file(platform)).unwrap()).unwrap()
}

/// One was forwarded in `context`, and the app has ended since.
fn left(platform: &Platform, context: &str, cx: &mut TestAppContext) -> u16 {
    let mut stage = Stage::on_one_of(platform, context, options(), cx);
    stage.types("F");
    if context == "fake-prod" {
        stage.until("it asks", |it| it.question_of().is_some());
        stage.keys("enter");
    }
    let made = stage.goes(1);
    stage.until("it is kept", |_| file(platform).exists());
    stage.clusters.update(&mut stage.cx, |it, _| it.stop_forwards());
    stage.cx.run_until_parked();
    assert!(!made.is_running());
    made.line.local
}

/// The next one, with its list of them on screen and the first selected.
fn next(platform: &Platform, options: Options, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::of(platform, None, options, cx);
    serves(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.types("9");
    stage.keys("down");
    stage
}

#[gpui::test]
fn after_a_restart_they_are_listed_and_not_started(cx: &mut TestAppContext) {
    let platform = platform();
    let port = left(&platform, "fake-dev", cx);
    let mut stage = next(&platform, options(), cx);
    assert_eq!(stage.states(), [State::Kept]);
    stage.passes_by(20);
    assert_eq!(stage.states(), [State::Kept]);
    assert_eq!((stage.asked(CART), stage.made().len()), (0, 0));
    assert!(!stage.all_asked().iter().any(|it| it.contains("accessreviews")));
    // As a new one, but for the ports.
    stage.types("r");
    let made = stage.goes(1);
    assert_eq!(
        (made.context.as_str(), made.line.local, made.line.to.port),
        ("fake-dev", port, 8080)
    );
    let sent = stage.fake.requests();
    assert_eq!(sent.iter().filter(|it| it.path.ends_with("accessreviews")).count(), 1);
}

#[gpui::test]
fn who_may_no_more_after_a_restart_is_told_so(cx: &mut TestAppContext) {
    let platform = platform();
    left(&platform, "fake-dev", cx);
    let mut stage = next(&platform, options(), cx);
    allows(&stage.fake, false);
    stage.types("r");
    stage.until("it stopped", |it| matches!(it.states()[..], [State::Stopped(_)]));
    assert!(stage.states()[0].said().contains("you may not create pods/portforward"));
    assert!(stage.made().is_empty());
}

#[gpui::test]
fn a_yes_from_before_a_restart_doesnt_count(cx: &mut TestAppContext) {
    let platform = platform();
    left(&platform, "fake-prod", cx);
    let mut stage = next(&platform, options(), cx);
    stage.types("r");
    stage.until("it asks", |it| it.question_of().is_some());
    assert!(stage.question_of().unwrap().is_grave);
    stage.keys("escape");
    assert_eq!(stage.states(), [State::Kept]);
    assert!(stage.made().is_empty());
    stage.types("r");
    stage.until("it asks again", |it| it.question_of().is_some());
    stage.keys("enter");
    stage.goes(1);
}

#[gpui::test]
fn a_port_that_somebody_took_meanwhile_is_theirs(cx: &mut TestAppContext) {
    let platform = platform();
    let port = left(&platform, "fake-dev", cx);
    let mut stage = next(&platform, options(), cx);
    let theirs = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    stage.types("r");
    stage.until("it is looked at", |it| it.update(|it, _, _| it.changing.is_none()));
    assert!(stage.says().contains(&format!("listens on {port} already")), "{}", stage.says());
    assert_eq!(stage.states(), [State::Kept]);
    drop(theirs);
    stage.types("r");
    assert_eq!(stage.goes(1).line.local, port);
}

#[gpui::test]
fn after_a_restart_none_goes_where_its_name_leads_now(cx: &mut TestAppContext) {
    let platform = platform();
    left(&platform, "fake-dev", cx);
    let config = platform.folders().path(Folder::Home).join(".kube/config");
    let gone = CONFIG.replace("name: fake-dev, context", "name: fake-new, context");
    for (now, says) in [
        (CONFIG.replace("shop.acme.example", "other.acme.example"), "fake-dev is another cluster"),
        (CONFIG.replace("nobody", "somebody"), "fake-dev is another cluster or user"),
        (gone, "fake-dev is no longer in the kubeconfig"),
    ] {
        std::fs::write(&config, now).unwrap();
        let mut stage = next(&platform, options(), cx);
        assert!(stage.states()[0].said().contains(says), "{}", stage.states()[0].said());
        stage.types("r");
        stage.passes_by(2);
        assert!(stage.states()[0].is_stopped() && stage.made().is_empty());
        assert!(stage.says().contains(says), "{}", stage.says());
        assert!(stage.cx.debug_bounds("Start Again 1").is_none());
    }
    // It is where it was again: a file may have been away for a while.
    std::fs::write(&config, CONFIG).unwrap();
    assert_eq!(next(&platform, options(), cx).states(), [State::Kept]);
}

#[gpui::test]
fn what_is_kept_has_no_address_and_no_credential(cx: &mut TestAppContext) {
    let platform = platform();
    let config = platform.folders().path(Folder::Home).join(".kube/config");
    let with = CONFIG.replace("https://shop", "https://jane:hunter2@shop");
    std::fs::write(config, with).unwrap();
    let port = left(&platform, "fake-dev", cx);
    let text = std::fs::read_to_string(file(&platform)).unwrap();
    for secret in ["hunter2", "jane", "ghp_fake", "acme.example", "nobody", "://"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let mut kept = written(&platform);
    let way = kept["forwards"][0].as_object_mut().unwrap().remove("way").unwrap();
    assert_eq!(way.as_str().unwrap().len(), 64);
    // The rest is as the shipped app has it.
    assert_eq!(
        kept,
        json!({"version": 1, "forwards": [{
            "context": "fake-dev", "namespace": "shop", "remotePort": 8080, "localPort": port,
            "target": {"kind": "pod", "name": "cart-7f9"}, "https": false,
        }]})
    );
}

#[gpui::test]
fn one_that_was_removed_isnt_there_again(cx: &mut TestAppContext) {
    let platform = platform();
    left(&platform, "fake-dev", cx);
    let mut stage = next(&platform, options(), cx);
    stage.keys("backspace");
    assert!(stage.states().is_empty());
    stage.until("it is written", |_| written(&platform)["forwards"] == json!([]));
    drop(stage);
    assert!(next(&platform, options(), cx).states().is_empty());
}

#[gpui::test]
fn a_file_that_cant_be_read_is_said_and_laid_aside(cx: &mut TestAppContext) {
    let spec = |name: &str, port: u32| {
        json!({"version": 1, "forwards": [{
            "context": "fake-dev", "namespace": "shop", "remotePort": 80, "localPort": port,
            "target": {"kind": "pod", "name": name},
        }]})
    };
    for text in [
        "{\"version\": 1, \"forw".to_owned(),
        json!({"version": 9, "forwards": []}).to_string(),
        spec("../secrets/x", 8080).to_string(),
        spec("cart", 0).to_string(),
        spec("cart", 70_000).to_string(),
    ] {
        let platform = platform();
        kept::write(&file(&platform), text.as_bytes()).unwrap();
        let mut stage = Stage::on_one_of(&platform, "fake-dev", options(), cx);
        assert!(stage.states().is_empty());
        let said = |stage: &Stage| {
            let of = |it: &Clusters, _: &App| it.unkept_forwards().map(ToOwned::to_owned);
            stage.clusters.read_with(&stage.cx, of)
        };
        assert!(said(&stage).unwrap().contains("couldn't be read"), "{text}");
        assert_eq!(std::fs::read_to_string(file(&platform)).unwrap(), text, "left alone");
        stage.types("F");
        stage.goes(1);
        stage.until("a new one is written", |_| kept::is_any_aside(&file(&platform)));
        assert_eq!(said(&stage), None);
    }
}

#[gpui::test]
fn one_of_the_shipped_app_doesnt_say_where_it_led(cx: &mut TestAppContext) {
    let platform = platform();
    let spec = json!({
        "id": "0E1B7F6C-0000-4000-8000-000000000001", "context": "fake-dev", "namespace": "shop",
        "target": {"kind": "svc", "name": "web"}, "remotePort": 443, "localPort": 8443,
        "address": "127.0.0.1", "https": true, "forDatabase": false,
    });
    let all = json!({"version": 1, "forwards": [spec]});
    kept::write(&file(&platform), all.to_string().as_bytes()).unwrap();
    let mut stage = next(&platform, options(), cx);
    let said = stage.states()[0].said();
    assert!(said.contains("nobody kept which cluster fake-dev was"), "{said}");
    stage.types("r");
    stage.passes_by(2);
    assert!(stage.made().is_empty());
    // Another one is kept beside it, as it was.
    stage.update(|it, _, cx| it.show_kind("pods", cx));
    stage.until("its pods", |it| !it.names().is_empty());
    stage.keys("down");
    stage.types("F");
    stage.goes(1);
    stage.until("both", |_| written(&platform)["forwards"].as_array().unwrap().len() == 2);
    assert_eq!(written(&platform)["forwards"][0], spec);
}

#[gpui::test]
fn turned_off_and_on_they_are_as_after_a_restart(cx: &mut TestAppContext) {
    let platform = platform();
    let mut stage = Stage::on_one_of(&platform, "fake-dev", options(), cx);
    stage.types("F");
    stage.goes(1);
    stage.until("it is kept", |_| file(&platform).exists());
    let off = Options { is_on: false, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(off, cx));
    assert!(stage.states().is_empty());
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options(), cx));
    stage.until("it is listed", |it| it.states() == [State::Kept]);
}

/// Another port of it, or another one here, in its place in the list.
#[gpui::test]
fn one_of_the_list_is_edited(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.types("F");
    let first = stage.goes(1);
    let id = stage.clusters.read_with(&stage.cx, |it, _| it.forwards()[0].id);
    // It is of its own context, wherever the page is.
    stage.update(|it, _, cx| it.pick_context("fake-prod", cx));
    stage.types("9");
    stage.press(format!("forward {id}").leak());
    stage.types("e");
    assert_eq!(stage.card(), format!("{}:8080", first.line.local));
    stage.keys("down");
    let second = stage.card();
    assert!(second.ends_with(":9090"));
    assert!(first.is_running(), "nothing is done before it is said");
    stage.keys("enter");
    let made = stage.goes(2);
    assert_eq!((&*made.context, made.line.to.port), ("fake-dev", 9090));
    assert_eq!(second, format!("{}:9090", made.line.local));
    assert!(!first.is_running());
    assert_eq!(stage.states().len(), 1);
    // The same near end is its own.
    stage.types("e");
    let card = stage.card();
    stage.types(&card.replace(":9090", ":8080"));
    stage.keys("enter");
    let third = stage.goes(3);
    assert_eq!((third.line.local, third.line.to.port), (made.line.local, 8080));
}

#[gpui::test]
fn a_port_of_a_pod_is_pressed(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    stage.keys("enter");
    stage.update(|it, _, cx| it.show_tab(overterm_kube_detail::tab::Tab::Overview, cx));
    stage.until("its ports", |it| it.cx.debug_bounds("forward port 9090").is_some());
    stage.update(|it, _, cx| {
        // The part is below the window.
        it.opened_detail().unwrap().scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(-500.0)));
        cx.notify();
    });
    stage.press("forward port 9090");
    assert!(stage.card().ends_with(":9090"));
    stage.keys("enter");
    assert_eq!(stage.goes(1).line.to.port, 9090);
}

/// Where the page isn't: the bar of the terminal that it was begun from, and the list of
/// everything.
#[gpui::test]
fn a_forward_is_said_where_it_was_begun(cx: &mut TestAppContext) {
    let mut stage = Stage::on_one("fake-dev", options(), cx);
    let rows = |it: &mut Stage| {
        let page = it.page();
        let read = it.cx.update(|_, cx| crate::forwards_said::rows(&page, cx));
        read.into_iter().map(|it| (it.title.to_string(), it)).collect::<Vec<_>>()
    };
    assert!(rows(&mut stage).is_empty());
    let window = stage.window;
    let of = |it: &Workspace, _: &App| it.front_terminal().map(|it| it.entity_id());
    let terminal = window.read_with(&stage.cx, of).unwrap();
    stage.types("F");
    let made = stage.goes(1);
    let (local, said) = (made.line.local, format!("127.0.0.1:{}", made.line.local));
    if let Some(terminal) = terminal {
        let words = |it: &Stage| it.clusters.read_with(&it.cx, |it, _| it.forward_words(terminal));
        let word = words(&stage).remove(0);
        assert_eq!(word.word, format!(":{local} → pod/cart-7f9"));
        assert_eq!(word.is, WordIs::Pill(Shade::Good));
        let id = |it: &Clusters, _: &App| it.forward_of_word(terminal, &word);
        assert!(stage.clusters.read_with(&stage.cx, id).is_some());
    }
    let all = rows(&mut stage);
    assert_eq!(all[0].0, format!("{said} → pod/cart-7f9:8080"));
    assert_eq!(all[1].0, format!("Stop Forward {said} → pod/cart-7f9:8080"));
    let opened = stage.host.typed.borrow().len();
    stage.cx.update(|window, cx| all[0].1.run(window, cx));
    stage.until("it is opened", |it| it.host.typed.borrow().len() > opened);
    stage.cx.update(|window, cx| all[1].1.run(window, cx));
    stage.until("it is over", |it| it.states().is_empty());
    assert!(!made.is_running());
}

/// What a checkout needs is started together, each worktree's beside the other's.
#[gpui::test]
fn a_checkouts_forwards_are_a_set(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    serves(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    assert!(stage.cx.debug_bounds("keep forwards").is_none());
    stage.keys("down");
    stage.types("F");
    let made = stage.goes(1);
    stage.toggle();
    stage.until("it can be kept", |it| it.cx.debug_bounds("keep forwards").is_some());
    stage.press("keep forwards");
    // What is typed for its name is no key of the panel.
    stage.press("rename forwards");
    stage.keys("a escape");
    stage.press("rename forwards");
    stage.types(" cart, all of it ");
    stage.keys("enter");
    assert!(stage.cx.debug_bounds("rename forwards").is_some());
    stage.press("stop forwards");
    assert!(!made.is_running() && stage.states().is_empty());

    // Another program has its port by now.
    let port = made.line.local;
    let theirs = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    stage.press("start forwards");
    let second = stage.goes(2);
    assert_ne!(second.line.local, port);
    assert_eq!((&*second.line.to.pod, second.line.to.port), ("cart-7f9", 8080));
    let of = checkout.top.to_string_lossy().into_owned();
    let notes = |it: &Stage| {
        let of = |it: &Clusters, _: &App| it.forward_set(&of, "fake-dev").notes.to_vec();
        it.clusters.read_with(&it.cx, of)
    };
    let note = format!("pod/cart-7f9:8080 is on {}, not {port}: Something", second.line.local);
    assert!(notes(&stage)[0].starts_with(&note), "{:?}", notes(&stage));
    drop(theirs);

    // The next run knows it and starts nothing.
    let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
    let file = platform.folders().path(Folder::Support).join("Kubernetes/forward-sets.json");
    stage.until("it is kept", |_| file.exists());
    let sets = crate::remembered::forward_sets(&platform).unwrap();
    assert_eq!((sets[&of].entries.len(), &*sets[&of].name), (1, "cart, all of it"));
    assert_eq!(sets[&of].entries[0].goes.local, port, "the port it is meant to have");
    let kept = crate::remembered::forwards(&platform).unwrap();
    assert_eq!(kept[0].checkout(), Some(&*of));
    stage.press("forget forwards");
    assert!(!second.is_running() && stage.states().is_empty());
    stage.until("the set is gone", |_| {
        crate::remembered::forward_sets(&platform).unwrap().is_empty()
    });
}

/// What runs of a set is offered to the API client, or, by a database's port, to the Databases
/// page. Nothing is written here, and no password goes along.
#[gpui::test]
fn what_runs_of_a_set_can_be_made_into(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    serves(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.keys("down");
    stage.types("F");
    let web = stage.goes(1).line.local;
    stage.toggle();
    stage.until("it can be kept", |it| it.cx.debug_bounds("keep forwards").is_some());
    assert!(stage.cx.debug_bounds("variable of").is_none(), "of a set alone");
    stage.press("keep forwards");
    stage.press("variable of");
    let last = |it: &Stage| it.host.typed.borrow().last().cloned().unwrap();
    let Typed::Variable { checkout: of, name, value } = last(&stage) else { panic!("variable") };
    assert_eq!((of, &*name), (checkout.top.clone(), "cart7f9Url"));
    assert_eq!(value, format!("http://127.0.0.1:{web}"));
    stage.press("forget forwards");

    let goes = Goes {
        target: Target { to: To::Pod, namespace: "shop".into(), name: "cart-7f9".into() },
        remote: 5432,
        local: overterm_kube::forward::free_port(None, &Default::default()).unwrap(),
        is_https: false,
    };
    stage.clusters.update(&mut stage.cx, |it, cx| {
        let context = it.contexts.get("fake-dev").unwrap().clone();
        it.start_forward(Wanted { context, goes }, cx);
    });
    let local = stage.goes(2).line.local;
    stage.until("it can be kept", |it| it.cx.debug_bounds("keep forwards").is_some());
    stage.press("keep forwards");
    assert!(stage.cx.debug_bounds("variable of").is_none());
    stage.press("connects by");
    let Typed::Database(found) = last(&stage) else { panic!("the form") };
    let it = &found.connection;
    assert_eq!((it.kind.raw(), &*it.host, it.port), ("postgres", "127.0.0.1", Some(local.into())));
    assert_eq!((&*it.name, found.password), ("cart-7f9 · fake-dev", None));
    assert!(it.origin.is_some(), "saved, it is started again");
    assert_eq!(stage.asked("/secrets"), 0);

    // The page it leads to is off.
    stage.clusters.update(&mut stage.cx, |it, cx| {
        it.set(Options { has_databases: false, ..options() }, cx);
    });
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("connects by").is_none());
}

/// A set says why one of it isn't there, and starts the others.
#[gpui::test]
fn what_a_set_cant_start_is_noted(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    serves(&stage.fake);
    let of = checkout.top.to_string_lossy().into_owned();
    let entry = |context: &str, pod: &str, namespace: &str, way: Option<&str>| {
        let mut entry = json!({ "context": context, "namespace": namespace, "remotePort": 8080,
            "localPort": 28413, "target": { "kind": "pod", "name": pod }, "forDatabase": true });
        entry["way"] = json!(way);
        entry
    };
    let entries = [
        entry("fake-dev", "cart-7f9", "shop", None),
        entry("fake-prod", "till-0", "payments", None),
        entry("fake-dev", "desk-2b1", "shop", Some("another")),
        entry("nobody", "desk-2b1", "shop", None),
    ];
    let set = json!({ "checkout": of, "name": "fleet", "entries": entries });
    let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
    let folder = platform.folders().make(Folder::Support).unwrap().join("Kubernetes");
    let text = json!({ "version": 1, "sets": [set] }).to_string();
    kept::write(&folder.join("forward-sets.json"), text.as_bytes()).unwrap();
    let read = crate::remembered::forward_sets(&platform);
    assert_eq!(read.as_ref().unwrap()[&of].entries[0].others["forDatabase"], true);
    stage.clusters.update(&mut stage.cx, |it, _| it.forward_sets_come_back(read));
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("it can be started", |it| it.cx.debug_bounds("start forwards").is_some());
    stage.press("start forwards");
    stage.goes(1);
    let notes = stage.clusters.read_with(&stage.cx, |it, _| {
        it.forward_set(&of, "fake-dev")
            .notes
            .iter()
            .map(|it| it[..34].to_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(notes[0].starts_with("pod/till-0:8080: fake-prod is prod"), "{notes:?}");
    assert!(notes[1].starts_with("pod/desk-2b1:8080: fake-dev is ano"), "{notes:?}");
    assert!(notes[2].starts_with("pod/desk-2b1:8080: nobody is no lo"), "{notes:?}");
}
