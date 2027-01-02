//! A large cluster, and a page that is left open: how long a person waits, and that nothing
//! grows without an end. Run by hand, in release:
//! `cargo test --release -p overterm-kubernetes scale -- --ignored --nocapture`, less than a
//! minute in all. A cluster that changes is watched for five seconds at a time, or for as many
//! as `OVERTERM_SCALE_SECONDS` says.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use overterm_kube_fake::Reply;
use overterm_kube_fake::table::{definitions, table};
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::shown::{ColumnId, Used};
use overterm_kube_rows::view::Sort;
use serde_json::{Value, json};

use super::metrics::{measures, served, stamp};
use super::*;

const CART: &str = "/api/v1/namespaces/shop/pods/cart-7f9";
const PODS_OF_IT: usize = 10_000;
const NODES: usize = 200;
/// How many of them change in a second, and how many batches the server says that in.
const CHANGES: usize = 150;
const BATCHES: usize = 10;
const APPLICATIONS: usize = 600;
const WARNINGS: usize = 8_000;

/// What the process holds, in megabytes: the made-up server's part is in it. On a Mac it is
/// what Activity Monitor calls its memory, without the pages that were given back and that
/// the system hasn't taken yet.
fn holds() -> f64 {
    let own = std::process::id().to_string();
    let said = Command::new("/usr/bin/footprint").args(["-f", "bytes", "-p", &own]).output();
    let said = said.map(|it| String::from_utf8_lossy(&it.stdout).into_owned()).unwrap_or_default();
    let mut words = said.split_whitespace().skip_while(|it| *it != "Footprint:").skip(1);
    if let Some(bytes) = words.next().and_then(|it| it.parse::<f64>().ok()) {
        return bytes / 1_048_576.0;
    }
    let said = Command::new("/bin/ps").args(["-o", "rss=", "-p", &own]).output().unwrap();
    String::from_utf8(said.stdout).unwrap().trim().parse::<f64>().unwrap() / 1_024.0
}

fn large(fake: &Fake) {
    fake.serves(served(true));
    measures(fake);
    fake.list(PODS, |pods| {
        pods.is_whole = true;
        for at in 0..PODS_OF_IT {
            let status = match at % 50 {
                0 => "CrashLoopBackOff",
                1 => "Pending",
                2 => "Succeeded",
                _ => "Running",
            };
            pods.put(&format!("team-{}", at % 40), &format!("cart-{at}-7f9c4d"), status);
        }
    });
    fake.makes("/api/v1/nodes?limit=", |path| {
        let names = (0..NODES).map(|at| format!("node-{at}.shop.acme.example"));
        if path.contains("includeObject") {
            let rows: Vec<_> = names.map(|name| json!([name, "Ready"])).collect();
            return Reply::json(200, versioned(&["Name", "Status"], &rows).to_string());
        }
        let has = json!({ "cpu": "15800m", "memory": "60Gi" });
        let nodes: Vec<_> = names
            .map(|name| {
                json!({ "metadata": { "name": name },
                    "status": { "allocatable": has, "capacity": has } })
            })
            .collect();
        Reply::json(200, json!({ "kind": "NodeList", "items": nodes }).to_string())
    });
    fake.makes("/apis/metrics.k8s.io/v1beta1/nodes", |_| {
        let now = stamp(clusters::wall() / 1_000);
        let node = |at: usize| {
            json!({ "metadata": { "name": format!("node-{at}.shop.acme.example") },
                "timestamp": now, "window": "15s",
                "usage": { "cpu": format!("{}m", 900 + at * 60), "memory": "21Gi" } })
        };
        let nodes: Vec<_> = (0..NODES).map(node).collect();
        Reply::json(200, json!({ "kind": "NodeMetricsList", "items": nodes }).to_string())
    });
    warns(fake);
    objects(fake);
    fake.makes("/apis/apps/v1/deployments?limit=", |path| {
        if !path.contains("includeObject") {
            return listed(500, true, |at| {
                json!({ "metadata": { "name": format!("cart-{at}"),
                    "namespace": format!("team-{}", at % 40), "uid": format!("d{at}") },
                    "spec": { "template": { "spec": { "containers": containers() } } } })
            });
        }
        let cells: Vec<_> = (0..APPLICATIONS)
            .map(|at| json!([format!("cart-{at}"), if at % 20 == 0 { "2/3" } else { "3/3" }]))
            .collect();
        let mut all = versioned(&["Name", "Ready"], &cells);
        for at in 0..APPLICATIONS {
            all["rows"][at]["object"] = json!({ "kind": "PartialObjectMetadata",
                "metadata": { "name": format!("cart-{at}"), "namespace": format!("team-{}", at % 40),
                    "labels": { "app.kubernetes.io/name": format!("cart-{at}"),
                        "app.kubernetes.io/part-of": format!("shop-{}", at % 9) } } });
        }
        Reply::json(200, all.to_string())
    });
}

/// The warnings of a day on which much goes wrong, a page at a time.
fn warns(fake: &Fake) {
    fake.makes("/api/v1/events?", |path| {
        let of = |key: &str| {
            let value = path.split(['?', '&']).find_map(|it| it.strip_prefix(key));
            value.and_then(|it| it.parse::<usize>().ok())
        };
        let (most, from) = (of("limit=").unwrap_or(WARNINGS), of("continue=").unwrap_or(0));
        let to = (from + most).min(WARNINGS);
        let cells: Vec<_> = (from..to)
            .map(|at| {
                let words = format!("Back-off restarting failed container app in pod cart-{at}");
                let object = format!("pod/cart-{at}-7f9c4d");
                json!([format!("{}m", at % 50), "Warning", "BackOff", object, words])
            })
            .collect();
        let names = ["Last Seen", "Type", "Reason", "Object", "Message"];
        let mut all = versioned(&names, &cells);
        for (row, at) in (from..to).enumerate() {
            all["rows"][row]["object"] = json!({ "kind": "PartialObjectMetadata",
                "metadata": { "name": format!("w{at}"), "namespace": format!("team-{}", at % 40) } });
        }
        if to < WARNINGS {
            all["metadata"]["continue"] = json!(to.to_string());
        }
        Reply::json(200, all.to_string())
    });
}

/// Two of them, with as much around what the checks need as there is in earnest.
fn containers() -> Value {
    let env: Vec<_> = (0..30)
        .map(|at| json!({ "name": format!("SETTING_{at}"), "value": "x".repeat(60) }))
        .collect();
    json!([{ "name": "app", "image": "git.acme.example/cart:1.4", "env": env },
        { "name": "proxy", "image": "git.acme.example/proxy", "env": env }])
}

fn listed(count: usize, has_more: bool, of: impl Fn(usize) -> Value) -> Reply {
    let next = if has_more { "more" } else { "" };
    let items: Vec<_> = (0..count).map(of).collect();
    Reply::json(200, json!({ "metadata": { "continue": next }, "items": items }).to_string())
}

/// What the health checks ask for: whole objects, no more than they want of each.
fn objects(fake: &Fake) {
    let meta = |name: &str, at: usize| {
        json!({ "name": format!("{name}-{at}"), "namespace": format!("team-{}", at % 40),
            "uid": format!("{name}{at}"), "labels": { "app": format!("cart-{at}") },
            "annotations": { "acme.example/notes": "y".repeat(2_000) } })
    };
    fake.makes("/api/v1/pods?limit=200", move |_| {
        listed(200, true, |at| {
            let ended = json!({ "reason": "OOMKilled", "finishedAt": stamp(clusters::wall() / 1_000 - 90) });
            json!({ "metadata": meta("cart", at), "spec": { "containers": containers() },
                "status": { "phase": "Running", "containerStatuses": [{ "name": "app",
                    "restartCount": at % 5, "lastState": { "terminated": ended } }] } })
        })
    });
    fake.makes("/api/v1/services?limit=500", move |_| {
        listed(500, false, |at| {
            json!({ "metadata": meta("cart", at),
                "spec": { "selector": { "app": format!("cart-{at}") }, "ports": [{ "port": 80 }] } })
        })
    });
}

fn versioned(names: &[&str], cells: &[Value]) -> Value {
    let mut rows = table(definitions(names), cells);
    rows["metadata"]["resourceVersion"] = json!("1");
    rows
}

impl Stage {
    /// How long until it is so, and the longest that nothing else could be done meanwhile.
    fn timed(&mut self, what: &str, is_so: impl Fn(&mut Self) -> bool) {
        let (start, mut longest) = (Instant::now(), Duration::ZERO);
        let mut last = start;
        loop {
            // What was heard is taken as soon as anybody looks.
            let one = Instant::now();
            let is_there = is_so(self);
            longest = longest.max(one.elapsed());
            if is_there {
                break;
            }
            // The clock of the page goes as fast as the server's, which is a real one.
            std::thread::sleep(Duration::from_millis(2));
            let since = std::mem::replace(&mut last, Instant::now()).elapsed();
            let one = Instant::now();
            self.cx.executor().advance_clock(since);
            self.cx.run_until_parked();
            longest = longest.max(one.elapsed());
            let is_late = start.elapsed() > Duration::from_secs(60);
            assert!(!is_late, "never so: {what}: {:?}", self.fake.asked().iter().rev().take(9));
        }
        let took = start.elapsed();
        println!("{what}: {took:.0?}, the longest turn {longest:.1?}");
    }

    /// One picture more, though nothing is new.
    fn draws(&mut self, what: &str) {
        let start = Instant::now();
        for _ in 0..20 {
            self.update(|_, window, _| window.refresh());
            self.cx.run_until_parked();
        }
        println!("{what}: a picture {:.1?}", start.elapsed() / 20);
    }
}

#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_ten_thousand_pods(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    large(&stage.fake);
    println!("before: {:.0} MB", holds());
    stage.toggle();
    stage.timed("the cluster", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.discovery.is_some()))
    });
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.timed("the list", |it| it.update(|it, _, _| it.view.len()) >= PODS_OF_IT);
    println!("with the list: {:.0} MB", holds());
    stage.draws("the list");
    let status =
        |it: &mut Stage| it.update(|it, _, _| it.row(0, |row, _| row.status().to_string()));
    let first = stage.update(|it, _, _| {
        it.row(0, |row, _| (row.id().namespace.unwrap().to_owned(), row.id().name.to_owned()))
    });
    let (namespace, name) = first.unwrap();
    stage.fake.list(PODS, |it| it.put(&namespace, &name, "Terminating"));
    stage.timed("a pod changes in the list", |it| status(it).as_deref() == Some("Terminating"));
    stage.types("1");
    let failing = |it: &mut Stage| it.glance(|it| it.overview.troubles.len()).unwrap_or_default();
    stage.timed("the Overview", |it| it.glance(|it| it.is_whole) == Some(true));
    println!("with the Overview: {:.0} MB", holds());
    stage.timed("its health", |it| it.glance(|it| it.checked().is_some()) == Some(true));
    let (found, shown) = stage
        .glance(|it| (it.checked().unwrap().findings.len(), it.overview.warnings.len()))
        .unwrap();
    println!("{found} findings, {shown} warnings shown of {WARNINGS}: {:.0} MB", holds());
    assert!(found > 500 && shown > 0);
    stage.draws("the Overview");
    let before = failing(&mut stage);
    stage.fake.list(PODS, |it| it.put("team-3", "cart-3-7f9c4d", "CrashLoopBackOff"));
    stage.timed("a pod fails in the Overview", |it| failing(it) == before + 1);

    // It is left open, and the cluster is busy.
    let mut held = Vec::new();
    for round in 0..12_usize {
        for step in 0..25 {
            stage.fake.list(PODS, |it| {
                for at in 0..40 {
                    let at = (round * 1_000 + step * 40 + at) % PODS_OF_IT;
                    let status = if round % 2 == 0 { "Pending" } else { "Running" };
                    it.put(&format!("team-{}", at % 40), &format!("cart-{at}-7f9c4d"), status);
                }
            });
            if step == 0 {
                stage.update(|it, _, cx| it.try_again(cx));
            }
            stage.cx.executor().advance_clock(Duration::from_secs(1));
            stage.cx.run_until_parked();
        }
        held.push(holds().round());
    }
    println!("the Overview left open, 12,000 changes, read anew 12 times: {held:?} MB");
    stage.types(":pods");
    stage.keys("enter");
    stage.timed("back to the list", |it| it.update(|it, _, _| it.view.len()) >= PODS_OF_IT);
    println!("after it: {:.0} MB", holds());
}

/// What a stretch of time cost the thread that draws. The page's work off it is in this too:
/// a test has one thread for both.
struct Busy {
    share: f64,
    longest: Duration,
    /// The turns that something was done in, and the middle one of them.
    turns: usize,
    middle: Duration,
}

impl Stage {
    /// A stretch of real time, a frame at a time, in which `also` goes on besides.
    fn goes_on(&mut self, what: &str, mut also: impl FnMut(&Self, usize)) -> Busy {
        let seconds = std::env::var("OVERTERM_SCALE_SECONDS").ok().and_then(|it| it.parse().ok());
        let whole = Duration::from_secs(seconds.unwrap_or(5));
        let before = holds();
        let (start, mut last, mut done) = (Instant::now(), Instant::now(), 0);
        let mut turns = Vec::new();
        while start.elapsed() < whole {
            let due = (start.elapsed().as_secs_f64() * BATCHES as f64) as usize;
            while done < due {
                also(self, done);
                done += 1;
            }
            let since = std::mem::replace(&mut last, Instant::now()).elapsed();
            let one = Instant::now();
            self.cx.executor().advance_clock(since);
            self.cx.run_until_parked();
            turns.push(one.elapsed());
            std::thread::sleep(Duration::from_millis(16).saturating_sub(one.elapsed()));
        }
        let all: Duration = turns.iter().sum();
        // Most frames have nothing to do.
        turns.retain(|it| *it > Duration::from_millis(1));
        turns.sort_unstable();
        let busy = Busy {
            share: all.as_secs_f64() / start.elapsed().as_secs_f64() * 100.0,
            longest: turns.last().copied().unwrap_or_default(),
            middle: turns.get(turns.len() / 2).copied().unwrap_or_default(),
            turns: turns.len(),
        };
        println!(
            "{what}: {:.0}% busy, {} turns, the middle one {:.1?}, the longest {:.1?}, {:+.0} MB",
            busy.share,
            busy.turns,
            busy.middle,
            busy.longest,
            holds() - before
        );
        busy
    }
}

/// So many pods more that restarted, all over the list.
fn changes(stage: &Stage, batch: usize) {
    stage.fake.list(PODS, |pods| {
        for one in 0..CHANGES / BATCHES {
            let at = (batch * (CHANGES / BATCHES) + one) * 37 % PODS_OF_IT;
            let status = if batch / 100 % 2 == 0 { "Pending" } else { "Running" };
            pods.put(&format!("team-{}", at % 40), &format!("cart-{at}-7f9c4d"), status);
        }
    });
}

#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_a_list_that_goes_on_changing(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    large(&stage.fake);
    let before = holds();
    stage.toggle();
    stage.timed("the cluster", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.discovery.is_some()))
    });
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.timed("the list", |it| it.update(|it, _, _| it.view.len()) >= PODS_OF_IT);
    println!("with the list: {:+.0} MB", holds() - before);

    let one = Instant::now();
    stage.keys("end");
    println!("to its end: {:.1?}", one.elapsed());
    let mut steps: Vec<_> = (0..60)
        .map(|_| {
            let one = Instant::now();
            stage.keys("pageup");
            one.elapsed()
        })
        .collect();
    steps.sort_unstable();
    println!("a page of it: {:.1?}, one in twenty {:.1?}", steps[30], steps[57]);
    for (name, column) in [("Name", ColumnId::Cell(0)), ("Status", ColumnId::Cell(2))] {
        let one = Instant::now();
        stage.update(|it, _, cx| it.sort_by(Some(Sort { column, descending: true }), cx));
        println!("sorted by {name}: {:.1?}", one.elapsed());
    }
    stage.update(|it, _, cx| it.sort_by(None, cx));

    let nothing = stage.goes_on("nothing changes", |_, _| {});
    let open = stage.goes_on("150 changes a second", changes);
    stage.keys("down enter");
    stage.goes_on("the same with a pod open", changes);
    stage.keys("escape");
    stage.update(|it, _, cx| it.set_filter("cart-3", cx));
    stage.goes_on("the same with a filter", changes);
    stage.update(|it, _, cx| it.set_filter("", cx));
    println!("after it: {:+.0} MB", holds() - before);
    // Far above what it is, so that only what went wrong is told, on any Mac.
    assert!(nothing.share < 10.0 && open.share < 60.0 && open.longest < Duration::from_secs(1));
    assert!(open.turns > 0);
}

#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_a_log_that_goes_on(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    detail::speaks(&stage.fake);
    let said = AtomicU64::new(0);
    stage.fake.says(CART, None);
    stage.fake.says(&format!("{CART}/log"), None);
    stage.fake.makes(CART, move |path| {
        if !path.contains("/log?") {
            let pod = json!({ "kind": "Pod", "apiVersion": "v1",
                "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": "p" },
                "spec": { "containers": [{ "name": "app", "image": "acme/cart:1" }] },
                "status": { "phase": "Running", "containerStatuses": [
                    { "name": "app", "state": { "running": {} } }] } });
            return Reply::json(200, pod.to_string());
        }
        let from = said.fetch_add(4_000, Ordering::Relaxed);
        let line = |at: u64| {
            let time = stamp(clusters::wall() / 1_000 - 3_600 + (at as i64) / 100);
            format!("{time} GET /cart/items/{at} 200 took 12ms, said to a client of the shop\n")
        };
        Reply::json(200, (from..from + 4_000).map(line).collect::<String>())
    });
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.keys("down enter");
    stage.until("its log", |it| it.asked("/log?") > 0);
    let mut held = Vec::new();
    for _ in 0..10 {
        for _ in 0..60 {
            stage.cx.executor().advance_clock(Duration::from_secs(2));
            stage.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(4));
        }
        held.push(holds().round());
    }
    let asked = stage.asked("/log?");
    let kept = stage.update(|it, _, cx| it.log_text(cx)).lines().count();
    println!("a log left open, {} lines, {kept} kept: {held:?} MB", asked * 4_000);
    assert!(kept > 1_000 && kept <= overterm_logs::feed::KEEP);
    stage.draws("the log");
}

/// Ten pods of a Deployment, as many lines of each in a second as a busy server says.
#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_ten_logs_in_one(cx: &mut TestAppContext) {
    const TEN: usize = 10;
    let mut stage = Stage::with(options(), cx);
    detail::speaks(&stage.fake);
    stage.fake.list(PODS, |pods| {
        pods.delete("shop", "cart-7f9");
        for at in 0..TEN {
            pods.put("shop", &format!("cart-{at}"), "Running");
        }
    });
    stage.fake.says(CART, None);
    stage.fake.says(&format!("{CART}/log"), None);
    stage.fake.makes("/api/v1/namespaces/shop/pods/cart-", |path| {
        let name = path.rsplit('/').next().unwrap();
        let pod = json!({ "kind": "Pod", "apiVersion": "v1",
            "metadata": { "name": name, "namespace": "shop", "uid": name },
            "spec": { "containers": [{ "name": "app", "image": "acme/cart:1" }] },
            "status": { "phase": "Running", "containerStatuses": [
                { "name": "app", "state": { "running": {} } }] } });
        Reply::json(200, pod.to_string())
    });
    // Five lines, ten times a second.
    stage.fake.tells("/api/v1/namespaces/shop/pods/cart-", Duration::from_millis(100), |many| {
        let line = |at: usize| {
            let time = stamp(clusters::wall() / 1_000);
            let at = many * 5 + at;
            format!("{time} {{\"level\":\"info\",\"msg\":\"GET /cart/items/{at}\",\"ms\":12}}\n")
        };
        (0..5).map(line).collect::<String>().into_bytes()
    });
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.types(":deploy");
    stage.keys("enter");
    stage.until("the deployments", |it| it.names() == ["cart"]);
    stage.keys("down");
    stage.types("l");
    stage.until("all of them are followed", |it| it.asked("follow=true") >= TEN);
    let open = stage.goes_on("ten logs of 50 lines a second", |_, _| {});
    let kept = stage.update(|it, _, cx| it.log_text(cx)).lines().count();
    println!("{kept} lines kept");
    assert!(kept > 1_000 && open.share < 60.0);
}

const ARGO: &str = "/apis/argoproj.io/v1alpha1/applications";

/// A thousand Applications with as much around what is read as there is in earnest.
fn applications(fake: &Fake) {
    use overterm_kube_fake::api::{Group, resource, version};
    let mut api = served(false);
    let versions = vec![version("v1alpha1", vec![resource("applications", "Application", &[])])];
    api.groups.push(Group { name: "argoproj.io", versions });
    fake.serves(api);
    let of = |at: usize| {
        let resources: Vec<_> = (0..40)
            .map(|it| {
                json!({ "kind": "Deployment", "group": "apps", "version": "v1",
                    "name": format!("cart-{at}-{it}"), "namespace": format!("team-{}", at % 40),
                    "status": "Synced", "health": { "status": "Healthy" } })
            })
            .collect();
        let (sync, health) = match at % 20 {
            0 => ("OutOfSync", "Healthy"),
            1 => ("Synced", "Degraded"),
            _ => ("Synced", "Healthy"),
        };
        json!({ "apiVersion": "argoproj.io/v1alpha1", "kind": "Application",
            "metadata": { "name": format!("cart-{at}"), "namespace": "argocd",
                "uid": format!("a{at}"), "resourceVersion": "3",
                "creationTimestamp": stamp(clusters::wall() / 1_000 - 90_000) },
            "spec": { "source": { "path": format!("apps/cart-{at}"), "targetRevision": "main",
                    "repoURL": format!("https://git.acme.example/shop/fleet-{}.git", at % 12) },
                "destination": { "name": "in-cluster", "namespace": format!("team-{}", at % 40) } },
            "status": { "resources": resources, "sync": { "status": sync,
                    "revision": "5d0c1e2a5d0c1e2a5d0c1e2a5d0c1e2a5d0c1e2a" },
                "health": { "status": health } } })
    };
    let all = (0..1_000).map(|at| (of(at), json!([format!("cart-{at}"), "Synced", "Healthy"])));
    gitops::lists(fake, ARGO, &["Name", "Sync Status", "Health Status"], all.collect());
}

#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_a_thousand_applications(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    applications(&stage.fake);
    println!("before: {:.0} MB", holds());
    stage.toggle();
    stage.timed("the cluster", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.discovery.is_some()))
    });
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.types("g");
    let rows = |it: &mut Stage| it.gitops(|it| it.made.section.rows.len()).unwrap_or_default();
    stage.timed("GitOps", |it| rows(it) == 1_000);
    println!("with GitOps: {:.0} MB", holds());
    stage.draws("GitOps");
    // What is Ready is hidden among so many.
    assert_eq!(stage.lines().len(), 100);
    // A selector for a test isn't in a release build.
    stage.update(|it, _, cx| {
        let gitops = it.gitops().unwrap().clone();
        gitops.update(cx, |it, cx| it.hide_ready(false, cx));
    });
    assert_eq!(stage.lines().len(), 1_000);
    stage.draws("all of them");
    let one = Instant::now();
    stage.types("GG");
    println!("grouped twice: {:.1?}", one.elapsed());
    stage.draws("grouped");
    // It goes up by about an answer's length: `vmmap` has it as `Malloc Large (empty)`, which
    // the system's allocator keeps for a while. With MallocLargeCache=0 it stays as it is.
    let mut held = Vec::new();
    for _ in 0..12 {
        stage.update(|it, _, cx| it.try_again(cx));
        for _ in 0..25 {
            stage.cx.executor().advance_clock(Duration::from_secs(1));
            stage.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(4));
        }
        held.push(holds().round());
    }
    println!("left open, read anew 12 times: {held:?} MB");
}

/// Every pod's usage beside it, and the list sorted by it while it goes on being read.
#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_ten_thousand_pods_and_what_they_use(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    large(&stage.fake);
    let polls = AtomicU64::new(0);
    stage.fake.makes("/apis/metrics.k8s.io/v1beta1/pods", move |_| {
        let (poll, now) = (polls.fetch_add(1, Ordering::Relaxed), stamp(clusters::wall() / 1_000));
        let pod = |at: usize| {
            let uses = |name: &str, more: u64| {
                let cpu = (at as u64 * 7 + poll * 13 + more) % 900;
                json!({ "name": name, "usage": { "cpu": format!("{cpu}m"), "memory": "120Mi" } })
            };
            json!({ "metadata": { "name": format!("cart-{at}-7f9c4d"),
                    "namespace": format!("team-{}", at % 40) },
                "timestamp": now, "window": "15s",
                "containers": [uses("app", 0), uses("proxy", 5)] })
        };
        let pods: Vec<_> = (0..PODS_OF_IT).map(pod).collect();
        Reply::json(200, json!({ "kind": "PodMetricsList", "items": pods }).to_string())
    });
    stage.toggle();
    stage.timed("the cluster", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.discovery.is_some()))
    });
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.timed("the list", |it| it.update(|it, _, _| it.view.len()) >= PODS_OF_IT);
    let uses = |it: &mut Stage| {
        it.update(|it, _, cx| {
            let id = RowId::new(Some("team-7"), "cart-7-7f9c4d");
            it.said_of(id.as_ref(), Used::Cpu, cx).of
        })
    };
    stage.timed("what they use", |it| uses(it).is_some());
    let before = holds();
    let one = Instant::now();
    let column = ColumnId::Used(Used::Cpu);
    stage.update(|it, _, cx| it.sort_by(Some(Sort { column, descending: true }), cx));
    println!("sorted by it: {:.1?}", one.elapsed());
    stage.draws("the list, sorted by it");
    for round in 0..3 {
        let was = uses(&mut stage);
        stage.cx.executor().advance_clock(Duration::from_secs(16));
        stage.timed("another reading, and sorted again", |it| uses(it) != was);
        println!("after {round}: {:+.0} MB", holds() - before);
    }
    let busy = stage.goes_on("150 changes a second, sorted by it", changes);
    assert!(busy.share < 60.0 && busy.longest < Duration::from_secs(1));
}

/// A pod's and a Deployment's Metrics tab, and the pointer over a chart.
#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_the_charts(cx: &mut TestAppContext) {
    for (kind, name, is_prometheus) in
        [("pods", "a pod's", false), ("deploy", "a Deployment's", true)]
    {
        let options = if is_prometheus { metrics::with_prometheus() } else { options() };
        let mut stage = Stage::charted(options, true, cx);
        if kind == "deploy" {
            stage.types(":deploy");
            stage.keys("enter");
            stage.until("the deployments", |it| it.names() == ["cart"]);
        }
        stage.keys("down");
        stage.types("m");
        stage.timed(&format!("{name} charts"), |it| !it.drawn().is_empty());
        stage.passes(120);
        let many = stage.drawn().len();
        stage.draws(&format!("{name} {many} charts"));
        let mut moves: Vec<_> = (0..100)
            .map(|at| {
                // Over all that is on the screen of them.
                let (x, y) = (900. + (at % 50) as f32 * 6., 200. + at as f32 * 5.5);
                let to = gpui::point(gpui::px(x), gpui::px(y));
                let one = Instant::now();
                stage.cx.simulate_mouse_move(to, None, gpui::Modifiers::default());
                stage.cx.run_until_parked();
                one.elapsed()
            })
            .collect();
        moves.retain(|it| *it > Duration::from_micros(50));
        moves.sort_unstable();
        let middle = moves[moves.len() / 2];
        let (many, longest) = (moves.len(), moves[moves.len() - 1]);
        println!("{name}: {many} moves of 100 drew: {middle:.1?}, the longest {longest:.1?}");
        assert!(middle < Duration::from_millis(100));
    }
}

/// The Overview with a quarter of an hour of 200 nodes behind it.
#[gpui::test]
#[ignore = "measures, in release"]
fn scale_of_the_overviews_charts(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    large(&stage.fake);
    stage.toggle();
    stage.until("the cluster", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.discovery.is_some()))
    });
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.types("1");
    stage.timed("the Overview", |it| it.glance(|it| it.is_whole) == Some(true));
    let nodes = "/apis/metrics.k8s.io/v1beta1/nodes";
    let (start, before) = (Instant::now(), stage.asked(nodes));
    for _ in 0..60 {
        stage.cx.executor().advance_clock(Duration::from_secs(16));
        stage.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    let polls = stage.asked(nodes) - before;
    println!("{polls} readings of {NODES} nodes: {:.0?} in all", start.elapsed());
    assert!(polls > 20);
    stage.draws("the Overview with its charts");
}

/// The largest answer that a Prometheus is let give.
#[test]
#[ignore = "measures, in release"]
fn scale_of_an_answer() {
    let mut rows = String::new();
    let mut series = 0;
    while rows.len() < (8 << 20) - 20_000 {
        let values: Vec<_> = (0..240)
            .map(|at| format!("[{},\"{}.25\"]", 1_793_700_000 + at * 60, at % 97))
            .collect();
        rows += if series > 0 { "," } else { "" };
        rows += &format!(
            "{{\"metric\":{{\"pod\":\"cart-{series}\",\"part\":\"cpu\"}},\"values\":[{}]}}",
            values.join(",")
        );
        series += 1;
    }
    let body = format!(
        "{{\"status\":\"success\",\"data\":{{\"resultType\":\"matrix\",\"result\":[{rows}]}}}}"
    );
    let one = Instant::now();
    let answer = overterm_kube_prometheus::answer::Answer::read(200, None, body.as_bytes());
    let took = one.elapsed();
    println!("{} MB, {series} series: {took:.1?}", body.len() >> 20);
    assert_eq!(answer.unwrap().series.len(), series);
}
