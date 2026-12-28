//! A cluster and its lists, over ways that lead to a made-up server.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::task::SpawnExt;
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::acme;
use overterm_kube_fake::lists::{Streams, refusal};
use overterm_kube_prometheus::reads::{Shown, What, When};
use overterm_kube_prometheus::span::Range;
use overterm_kube_prometheus::turns::Asker;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::Occasion;

use super::*;
use crate::Stand;
use crate::ways::tests::{World, until};

/// Where `overterm-net` can connect to a unix socket.
#[cfg(unix)]
mod real;

const PODS: &str = "/api/v1/pods";
const DEFINITIONS: &str = "/apis/apiextensions.k8s.io/v1/customresourcedefinitions";

/// A server with some pods, and a client of it that knows what is served.
fn acme_world() -> (World, Client) {
    let world = World::new();
    world.fake.says("/version", None);
    world.fake.serves(acme());
    // Refused to these, it would be known for the pods as well.
    world.fake.list(DEFINITIONS, |definitions| definitions.streams = Streams::Serves);
    world.fake.list(PODS, |pods| {
        pods.put("shop", "cart", "Running");
        pods.put("shop", "desk", "Pending");
        pods.put("payments", "till", "Running");
    });
    let (client, runs) = Client::new(&world.ways, world.context("shop"), For::Page, || {});
    world.pool.spawn(runs).unwrap();
    until("it knows what is served", || has_read(&client));
    (world, client)
}

fn has_read(client: &Client) -> bool {
    client.cluster().with(|cluster, _| cluster.discovery().is_some())
}

/// Pods followed in `scope`, and how often it was told of news.
fn follow(world: &World, client: &Client, scope: Scope) -> (Kept<Follow>, Arc<AtomicUsize>) {
    let told = Arc::<AtomicUsize>::default();
    let tells = told.clone();
    let list = List::new(Kind::new("", "v1", "pods", true), scope);
    let (kept, runs) = client.follow(Follow::new(list, seed()), move || {
        tells.fetch_add(1, Ordering::SeqCst);
    });
    world.pool.spawn(runs).unwrap();
    (kept, told)
}

/// `namespace/name status` of each row.
fn rows(kept: &Kept<Follow>) -> Vec<String> {
    kept.with(|follow, _| {
        let list = follow.list();
        let status = list.columns().find("Status").unwrap_or(1);
        let rows = list.rows().into_iter().flat_map(|rows| rows.iter());
        rows.map(|row| format!("{} {}", row.id(), row.row().cell(status).text)).collect()
    })
}

fn truth(world: &World) -> Vec<String> {
    let mut truth = Vec::new();
    world.fake.list(PODS, |pods| truth = pods.truth(&[]));
    truth
}

fn asked(world: &World, what: &str) -> usize {
    world.fake.asked().iter().filter(|asked| asked.contains(what)).count()
}

#[test]
fn a_list_is_kept_as_the_server_has_it() {
    for streams in [Streams::Refuses, Streams::Serves] {
        let (world, client) = acme_world();
        world.fake.list(PODS, |pods| pods.streams = streams);
        let (kept, told) = follow(&world, &client, Scope::all());
        until("the list is there", || rows(&kept) == truth(&world));
        assert_eq!(rows(&kept).len(), 3);
        until("it is watched", || asked(&world, "pods?watch=1") >= 1);
        for change in 0..20 {
            world.fake.list(PODS, |pods| {
                pods.put("shop", &format!("new-{}", change % 7), &format!("Pending-{change}"));
                pods.delete("payments", "till");
            });
        }
        until("the changes are there", || rows(&kept) == truth(&world));
        assert!(told.load(Ordering::SeqCst) >= 2);
        // Cut off, and it finds what it missed.
        world.fake.cuts();
        world.fake.list(PODS, |pods| pods.delete("shop", "cart"));
        until("it asks again", || {
            world.hands.go_to_the_next();
            rows(&kept) == truth(&world)
        });
        // A watch that comes to its end is asked for again, and the list isn't.
        until("both are watched", || {
            world.hands.go_to_the_next();
            world.fake.watches() == 2
        });
        let (lists, watches) = (asked(&world, "pods?limit="), asked(&world, "pods?watch=1"));
        world.fake.ends();
        until("another is asked for", || {
            world.hands.go_to_the_next();
            asked(&world, "pods?watch=1") > watches
        });
        world.fake.list(PODS, |pods| pods.put("shop", "last", "Running"));
        until("it goes on", || rows(&kept) == truth(&world));
        assert_eq!(asked(&world, "pods?limit="), lists);
        let methods: Vec<_> = world.fake.requests().into_iter().map(|it| it.method).collect();
        assert!(methods.iter().all(|method| method == "GET"));
        // Nobody holds it any more, and nothing is left open.
        drop(kept);
        until("its watch is closed", || asked(&world, "watch=1") > 0 && world.fake.watches() <= 1);
    }
}

#[test]
fn whoever_reads_the_news_isnt_told_of_it_again() {
    let (world, client) = acme_world();
    let told = Arc::<AtomicUsize>::default();
    let reads = Arc::<OnceLock<Kept<Follow>>>::default();
    let (tells, read) = (told.clone(), reads.clone());
    let list = List::new(Kind::new("", "v1", "pods", true), Scope::of(["shop"]));
    let (kept, runs) = client.follow(Follow::new(list, seed()), move || {
        tells.fetch_add(1, Ordering::SeqCst);
        read.get().unwrap().with(|follow, _| follow.news());
    });
    let Ok(()) = reads.set(kept) else { panic!() };
    world.pool.spawn(runs).unwrap();
    until("it is watched", || world.fake.watches() == 2 && rows(reads.get().unwrap()).len() == 2);
    std::thread::sleep(Duration::from_millis(100));
    let times = told.load(Ordering::SeqCst);
    assert!((1..20).contains(&times), "told {times} times of a few things");
}

#[test]
fn nothing_is_asked_while_nobody_looks() {
    let (world, client) = acme_world();
    let (kept, _) = follow(&world, &client, Scope::all());
    until("it is watched", || world.fake.watches() == 2);
    kept.with(|follow, now| follow.look(false, now));
    client.cluster().with(|cluster, now| cluster.look(false, now));
    until("both watches are closed", || world.fake.watches() == 0);
    let before = world.fake.asked().len();
    for _ in 0..10 {
        world.hands.go(60);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(world.fake.asked().len(), before);
    world.fake.list(PODS, |pods| pods.delete("shop", "cart"));
    kept.with(|follow, now| follow.look(true, now));
    until("it goes on", || rows(&kept) == truth(&world));
}

#[test]
fn a_watch_that_goes_on_past_its_end_is_given_up() {
    let (world, client) = acme_world();
    let (kept, _) = follow(&world, &client, Scope::all());
    until("it is watched", || world.fake.watches() == 2 && rows(&kept).len() == 3);
    let watched = || asked(&world, "pods?watch=1");
    let before = watched();
    // The server was asked for ten minutes at the most, and never came back.
    world.hands.go(600 + 31);
    until("another is asked for", || {
        world.hands.go_to_the_next();
        watched() > before
    });
    until("the old one is closed", || world.fake.watches() == 2);
    world.fake.list(PODS, |pods| pods.delete("shop", "cart"));
    until("it goes on", || rows(&kept) == truth(&world));
}

#[test]
fn a_kind_that_is_gone_makes_it_read_again_what_is_served() {
    let (world, client) = acme_world();
    let walks = || world.fake.asked().iter().filter(|asked| *asked == "GET /version").count();
    let before = walks();
    world.fake.says(PODS, Some(Reply::json(404, refusal(404, "NotFound"))));
    let (kept, _) = follow(&world, &client, Scope::all());
    until("the list stops", || kept.with(|follow, _| follow.stopped().is_some()));
    until("what is served is read again", || {
        world.hands.go_to_the_next();
        walks() > before
    });
    // Once, for one list that is gone.
    let after = walks();
    for _ in 0..10 {
        world.hands.go_to_the_next();
        kept.with(|_, _| ());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(walks(), after);
}

#[test]
fn a_server_that_refuses_to_stream_is_asked_once() {
    let (world, client) = acme_world();
    let streamed = || {
        let asked = world.fake.asked();
        let is_one = |path: &&String| path.contains("pods?") && path.contains("sendInitialEvents");
        asked.iter().filter(is_one).count()
    };
    let (first, _) = follow(&world, &client, Scope::all());
    until("the first is there", || rows(&first) == truth(&world));
    assert_eq!(streamed(), 1);
    let (second, _) = follow(&world, &client, Scope::of(["shop"]));
    until("the second is there", || rows(&second).len() == 2);
    assert_eq!(streamed(), 1, "the second knows it from the first");
}

#[test]
fn an_expired_sign_in_stops_all_until_a_person_says_so() {
    let (world, client) = acme_world();
    let (kept, _) = follow(&world, &client, Scope::all());
    until("it is watched", || world.fake.watches() == 2);
    let said = "getting credentials: exec: executable aws failed with exit code 255";
    world.fake.says("/api", Some(Reply::words(500, said)));
    world.fake.cuts();
    let stopped = || kept.with(|follow, _| follow.stopped().map(|status| status.message.clone()));
    until("it stops", || {
        world.hands.go_to_the_next();
        stopped().is_some()
    });
    let why = stopped().unwrap();
    assert!(why.contains("credentials"), "{why}");
    let before = world.fake.asked().len();
    for _ in 0..20 {
        world.hands.go(100);
        kept.with(|follow, _| follow.retry(Occasion::Front));
        std::thread::sleep(Duration::from_millis(1));
    }
    // One may have been on its way when the first heard why.
    assert!(world.fake.asked().len() <= before + 1, "nobody runs the program again");
    world.fake.says("/api", None);
    world.ways.retry(Some("shop"), Occasion::Press);
    kept.with(|follow, _| follow.retry(Occasion::Press));
    until("it goes on", || stopped().is_none() && world.fake.watches() >= 1);
    assert_eq!(world.ways.stand("shop"), Stand::Open);
}

#[test]
fn an_answer_with_more_than_there_can_be_isnt_asked_for_again() {
    let (world, client) = acme_world();
    let ask = |path: &str| Ask { path: path.into(), accept: "application/json" };
    let long = vec![b' '; (64 << 20) + 1];
    world.fake.says("/long", Some(Reply::json(200, long)));
    let answer = futures::executor::block_on(client.get(ask("/long")));
    let Err(why) = answer else { panic!() };
    assert_eq!(why, Unanswered::TooLong { most: 64 << 20 });
    assert_eq!(why.said("shop"), "The answer is longer than 64 MB, so it isn't read.");
    assert!(matches!(why.heard("x"), Heard::TooLong("x")));
    let answer = futures::executor::block_on(client.get(ask("/version"))).unwrap();
    assert_eq!(answer.code, 200);
}

#[test]
fn a_page_may_look_at_both_at_once() {
    let (world, client) = acme_world();
    let (kept, _) = follow(&world, &client, Scope::all());
    until("it is there, looked at both ways round", || {
        for _ in 0..100 {
            client.cluster().with(|_, _| {
                std::thread::yield_now();
                kept.with(|_, _| ());
            });
        }
        world.fake.list(PODS, |pods| pods.put("shop", "cart", "Pending"));
        asked(&world, "pods?watch=1") > 0 && rows(&kept) == truth(&world)
    });
}

#[test]
fn a_client_that_is_gone_asks_nothing_more() {
    let (world, client) = acme_world();
    let (kept, _) = follow(&world, &client, Scope::all());
    until("it is watched", || world.fake.watches() == 2);
    drop(client);
    until("the cluster's own watch is closed", || world.fake.watches() == 1);
    // The list goes on without it.
    world.fake.list(PODS, |pods| pods.delete("shop", "cart"));
    until("it is kept", || rows(&kept) == truth(&world));
    drop(kept);
    until("nothing is open", || world.fake.watches() == 0);
}

#[test]
fn a_prometheus_is_read_only_while_somebody_looks() {
    let (world, client) = acme_world();
    let service = Service::new("monitoring", "prometheus", "9090").unwrap();
    let paths = service.paths();
    let one = r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#;
    world.fake.says("/api/v1/namespaces/monitoring", Some(Reply::json(200, one)));
    let (reads, runs) = client.prometheus(service, || {});
    world.pool.spawn(runs).unwrap();
    let asked = || asked(&world, "/services/");
    for _ in 0..20 {
        world.hands.go(60);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(asked(), 0);
    let shown = Shown { what: What::Cluster, when: When::Last(Range::Hour) };
    reads.with(|reads, now| reads.show(1, Asker::Page, vec![shown], now));
    until("it is asked what it holds", || asked() >= 1);
    until("it is read", || reads.with(|reads, _| reads.profile().is_some()));
    reads.with(|reads, now| reads.show(1, Asker::Page, Vec::new(), now));
    let its = world.fake.asked().into_iter().filter(|path| path.contains("/services/"));
    for path in its {
        let path = path.strip_prefix("GET ").unwrap().split_once('?').unwrap().0.to_owned();
        assert!(paths.contains(&path), "{path}");
    }
    let mut opened = world.opened();
    opened.sort();
    assert_eq!(opened, ["shop", "shop monitoring/prometheus:9090"], "each its own way");
}

#[test]
fn its_usage_is_read_only_while_somebody_looks() {
    use overterm_kube_metrics::asked::{Measured, Shown};
    use overterm_kube_metrics::polls::Sample;
    let (world, client) = acme_world();
    let metrics = r#"{"kind":"PodMetricsList","apiVersion":"metrics.k8s.io/v1beta1","metadata":{},"items":[{"metadata":{"name":"cart","namespace":"shop"},"timestamp":"2026-01-01T00:00:00Z","window":"15s","containers":[{"name":"app","usage":{"cpu":"250m","memory":"64Mi"}}]}]}"#;
    world.fake.says("/apis/metrics.k8s.io/v1beta1", Some(Reply::json(200, metrics)));
    let (polls, runs) = client.metrics(|| {});
    world.pool.spawn(runs).unwrap();
    for _ in 0..20 {
        world.hands.go(60);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(asked(&world, "metrics.k8s.io/v1beta1/"), 0);
    let shown = Shown::Pods { namespaces: ["shop".into()].into(), labels: None };
    polls.with(|polls, now| {
        polls.measure(Measured::Yes, now);
        polls.show(1, vec![shown.clone()], now);
    });
    until("the pods are read", || {
        polls.read(|polls| {
            matches!(&polls.readings(&shown)[0].sample, Some(Sample::Pods(pods)) if pods.len() == 1)
        })
    });
    polls.with(|polls, now| polls.show(1, Vec::new(), now));
    let so_far = asked(&world, "metrics.k8s.io/v1beta1/");
    for _ in 0..20 {
        world.hands.go(60);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(asked(&world, "metrics.k8s.io/v1beta1/"), so_far);
}

#[test]
fn an_answer_longer_than_it_is_worth_is_given_up() {
    let (world, client) = acme_world();
    let long = format!(r#"{{"kind":"PodList","items":["{}"]}}"#, "a".repeat(4_000));
    world.fake.says("/api/v1/namespaces/shop/pods", Some(Reply::json(200, long)));
    let ask = || {
        let path = "/api/v1/namespaces/shop/pods?limit=250".to_owned();
        Ask { path, accept: "application/json" }
    };
    let short = futures::executor::block_on(client.get_at_most(1_000, ask()));
    assert!(short.is_err());
    let whole = futures::executor::block_on(client.get_at_most(8_000, ask()));
    assert_eq!(whole.unwrap().code, 200);
}

/// A pod as its server has it, in a version of its own.
fn cart(version: u32, phase: &str) -> String {
    format!(
        r#"{{"kind":"Pod","apiVersion":"v1","metadata":{{"name":"cart","namespace":"shop","uid":"1","resourceVersion":"{version}"}},"spec":{{"containers":[{{"name":"app","image":"cart:1"}}]}},"status":{{"phase":"{phase}"}}}}"#
    )
}

#[test]
fn one_object_is_asked_for_while_somebody_looks() {
    const CART: &str = "/api/v1/namespaces/shop/pods/cart";
    let (world, client) = acme_world();
    world.fake.says(CART, Some(Reply::json(200, cart(7, "Pending"))));
    let changed = format!(r#"{{"type":"MODIFIED","object":{}}}"#, cart(8, "Running")) + "\n";
    let watch = "/api/v1/namespaces/shop/pods?watch=1";
    world.fake.says(watch, Some(Reply::json(200, changed)));
    let place = Place::new(Kind::pods(), "Pod", Some("shop"), "cart");
    let (kept, runs) = client.detail(Detail::new(place, None, 20), || {});
    world.pool.spawn(runs).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asked(&world, "pods"), 0, "nobody looks");
    kept.with(|it, _| it.look(Tab::Yaml, true));
    let phase =
        || kept.read(|it| Some(it.object()?.json()["status"]["phase"].as_str()?.to_owned()));
    until("what is told of it is there", || phase().as_deref() == Some("Running"));
    let asks = world.fake.asked();
    let watched = asks.iter().find(|it| it.contains(watch)).unwrap();
    assert!(watched.contains("fieldSelector=metadata.name%3Dcart"), "{watched}");
    assert!(watched.contains("resourceVersion=7"), "{watched}");
    assert_eq!(asked(&world, "/events"), 0);
    // Put away, and nothing is asked however long it is.
    kept.with(|it, _| it.look(Tab::Yaml, false));
    until("nothing is open", || world.fake.watches() <= 1);
    std::thread::sleep(Duration::from_millis(50));
    let before = asked(&world, "/pods");
    for _ in 0..5 {
        world.hands.go_to_the_next();
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asked(&world, "/pods"), before);
}

#[test]
fn a_secret_is_never_asked_for() {
    let (world, client) = acme_world();
    let place = Place::new(Kind::new("", "v1", "secrets", true), "Secret", Some("shop"), "db");
    let (kept, runs) = client.detail(Detail::new(place, None, 20), || {});
    world.pool.spawn(runs).unwrap();
    for tab in [Tab::Overview, Tab::Yaml, Tab::History, Tab::Events] {
        kept.with(|it, _| it.look(tab, true));
    }
    until("its events are asked for", || asked(&world, "/events") > 0);
    assert_eq!(asked(&world, "/secrets"), 0);
}
