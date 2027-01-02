//! How long a list of 10,000 pods with 12 columns takes, and what it weighs, and
//! the same of what a cluster with 1,000 kinds serves:
//! `cargo run --release -p overterm-kube-rows --example measure_rows`
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_kube_rows::filter::Filter;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::ColumnId;
use overterm_kube_rows::table::Reader;
use overterm_kube_rows::view::{Drawn, Sort, View};
use overterm_kube_rows::walk::{Read, Walk};
use overterm_kube_rows::watch::Decoder;
use overterm_kube_rows::wire::{Heard, Now, Step};

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is the system's own; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(held, Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

/// Any moment will do.
const NOW: i64 = 1_793_700_000_000;
const PODS: usize = 10_000;
const COLUMNS: &str = r#"[{"name":"Name","type":"string","format":"name","priority":0},{"name":"Ready","type":"string","priority":0},{"name":"Status","type":"string","priority":0},{"name":"Restarts","type":"string","priority":0},{"name":"Age","type":"string","priority":0},{"name":"IP","type":"string","priority":1},{"name":"Node","type":"string","priority":1},{"name":"Nominated Node","type":"string","priority":1},{"name":"Readiness Gates","type":"string","priority":1},{"name":"QoS","type":"string","priority":1},{"name":"Priority","type":"integer","priority":1},{"name":"Images","type":"string","priority":1}]"#;

fn cells(pod: usize, status: &str) -> String {
    format!(
        r#"["{}-{:08x}-{:05x}","1/1","{status}",{},"{}d","10.{}.{}.{}","worker-{}","<none>","<none>","Burstable",0,"registry.example/shop/{}:1.{}"]"#,
        ["web", "api", "worker", "cart"][pod % 4],
        pod.wrapping_mul(0x9e37_79b9) as u32,
        pod,
        if pod % 9 == 0 {
            format!(r#""{} (3h{}m ago)""#, pod % 40, pod % 60)
        } else {
            (pod % 7).to_string()
        },
        pod % 300 + 2,
        pod % 200,
        pod % 250,
        pod % 254,
        pod % 80,
        ["web", "api", "worker", "cart"][pod % 4],
        pod % 30,
    )
}

/// As heavy as metadata gets: 11 KB an object, most of it the field sets of
/// those who wrote to it.
fn metadata(pod: usize) -> String {
    let mut fields = String::new();
    for at in 0..150 {
        let _ = write!(
            fields,
            r#""k:{{\"name\":\"SETTING_{at}\"}}":{{".":{{}},"f:name":{{}},"f:value":{{}}}},"#
        );
    }
    format!(
        r#"{{"kind":"PartialObjectMetadata","apiVersion":"meta.k8s.io/v1","metadata":{{"name":"pod-{pod}","namespace":"team-{}","uid":"0b2e8a52-0000-4000-8000-{pod:012}","resourceVersion":"{pod}","creationTimestamp":"2026-{:02}-{:02}T10:00:00Z","labels":{{"app.kubernetes.io/name":"web","app.kubernetes.io/instance":"shop","pod-template-hash":"{pod:x}"}},"annotations":{{"note":"{}"}},"managedFields":[{{"manager":"controller","operation":"Update","apiVersion":"v1","fieldsType":"FieldsV1","fieldsV1":{{"f:spec":{{{fields}"f:x":{{}}}}}}}}]}}}}"#,
        pod % 40,
        pod % 11 + 1,
        pod % 28 + 1,
        "x".repeat(400),
    )
}

fn list(pods: usize, heavy: bool) -> String {
    let mut text = format!(
        r#"{{"kind":"Table","apiVersion":"meta.k8s.io/v1","metadata":{{"resourceVersion":"1"}},"columnDefinitions":{COLUMNS},"rows":["#
    );
    // By name, as a server lists them.
    let mut order: Vec<usize> = (0..pods).collect();
    order.sort_by_cached_key(|pod| cells(*pod, ""));
    for (at, pod) in order.into_iter().enumerate() {
        let object = if heavy { metadata(pod) } else { "null".into() };
        let _ = write!(
            text,
            r#"{}{{"cells":{},"object":{object}}}"#,
            if at == 0 { "" } else { "," },
            cells(pod, "Running")
        );
    }
    text + "]}"
}

/// `what`, as often as fits in some seconds: the median, and the spread.
fn timed<T>(what: &str, mut run: impl FnMut() -> T) -> T {
    let mut times: Vec<Duration> = Vec::new();
    let began = Instant::now();
    let mut last = None;
    while times.len() < 5 || began.elapsed() < Duration::from_secs(4) && times.len() < 2_000 {
        drop(last.take());
        let start = Instant::now();
        last = Some(black_box(run()));
        times.push(start.elapsed());
    }
    times.sort();
    let at = |part: usize| times[(times.len() - 1) * part / 100];
    println!(
        "{what}: {:?} (from {:?}, nine in ten under {:?}, {} times)",
        at(50),
        at(0),
        at(90),
        times.len()
    );
    last.expect("run at least five times")
}

/// A watch's word that `pods` changed.
fn changes(pods: impl Iterator<Item = usize>, status: &str) -> String {
    let mut text = String::new();
    for pod in pods {
        let _ = writeln!(
            text,
            r#"{{"type":"MODIFIED","object":{{"kind":"Table","apiVersion":"meta.k8s.io/v1","metadata":{{"resourceVersion":"2"}},"columnDefinitions":null,"rows":[{{"cells":{},"object":null}}]}}}}"#,
            cells(pod, status)
        );
    }
    text
}

/// 1,000 kinds in 100 groups, all of it in one answer.
fn serves() -> String {
    const VERBS: &str =
        r#"["delete","deletecollection","get","list","patch","create","update","watch"]"#;
    let mut text = r#"{"kind":"APIGroupDiscoveryList","apiVersion":"apidiscovery.k8s.io/v2","metadata":{},"items":["#.to_owned();
    for group in 0..100 {
        let comma = if group == 0 { "" } else { "," };
        let _ = write!(
            text,
            r#"{comma}{{"metadata":{{"name":"team{group}.acme.example"}},"versions":[{{"version":"v1","freshness":"Current","resources":["#
        );
        for kind in 0..10 {
            let of = format!(
                r#""responseKind":{{"group":"team{group}.acme.example","version":"v1","kind":"Kind{kind}"}}"#
            );
            let comma = if kind == 0 { "" } else { "," };
            let _ = write!(
                text,
                r#"{comma}{{"resource":"kind{kind}s",{of},"scope":"Namespaced","singularResource":"kind{kind}","verbs":{VERBS},"shortNames":["k{kind}"],"categories":["all","acme"],"subresources":[{{"subresource":"status",{of},"verbs":["get","patch","update"]}},{{"subresource":"scale",{of},"verbs":["get","patch","update"]}}]}}"#
            );
        }
        text += "]}]}";
    }
    text + "]}"
}

/// What is made of it, once each request is answered.
fn walk(groups: &str) -> Read {
    let (mut walk, now) = (Walk::new(7), Now { since: Duration::ZERO, clock: NOW });
    while let Some(Step::Ask { request, ask, .. }) = walk.next(now) {
        let body = match &*ask.path {
            "/version" => r#"{"major":"1","minor":"34","gitVersion":"v1.34.2"}"#,
            "/api" => r#"{"kind":"APIGroupDiscoveryList","items":[]}"#,
            _ => groups,
        };
        walk.heard(
            request,
            Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() },
            now,
        );
    }
    walk.outcome().expect("it is over").expect("it was answered")
}

fn main() {
    let mb = |bytes: usize| bytes as f64 / 1e6;
    let held = || HELD.load(Ordering::Relaxed);
    for heavy in [false, true] {
        let answer = list(PODS, heavy);
        let with = if heavy { "With" } else { "Without" };
        println!("\n{with} metadata, {:.1} MB of JSON", mb(answer.len()));
        let reader = Reader::new(&Kind::pods(), (!heavy).then_some("shop"));
        let before = held();
        MOST.store(before, Ordering::Relaxed);
        let table = timed("read", || reader.read(answer.as_bytes(), None).expect("a list"));
        let most = MOST.load(Ordering::Relaxed) - before;
        println!("held: {:.2} MB, at most {:.2} MB", mb(held() - before), mb(most));
        drop(table);
    }

    println!("\nFollowed: its rows, and a view of every fourth, sorted by restarts");
    let (kind, answer) = (Kind::pods(), list(PODS, false));
    let reader = Reader::new(&kind, Some("shop"));
    let table = reader.read(answer.as_bytes(), None).expect("a list");
    let again = table.clone();
    let before = held();
    let mut list = List::new(kind, Scope::of(["shop"]));
    list.list(0, table, NOW);
    let by = |column| Some(Sort { column: ColumnId::Cell(column), descending: true });
    let mut view = View::new(Filter::new("web"), by(3));
    view.refresh(list.rows().expect("listed"), NOW);
    println!("held beside the rows' own text: {:.2} MB", mb(held() - before));

    let mut decoder = Decoder::new(reader, list.columns().clone());
    let mut turn = 0;
    for count in [1, 100] {
        // Every other time as it was; and each a change.
        let texts = ["Running", "CrashLoopBackOff"]
            .map(|status| changes((0..count).map(|at| at * 96), status));
        let what = format!("{count} changed: read, applied, and the view right again");
        timed(&what, || {
            turn += 1;
            let mut events = Vec::new();
            decoder.take(texts[turn % 2].as_bytes(), &mut events).expect("events");
            list.take(0, events, decoder.columns(), NOW).expect("changes");
            let drawn = view.refresh(list.rows().expect("listed"), NOW);
            assert!(matches!(drawn, Drawn::Some(_)), "{drawn:?}");
        });
    }
    timed("listed again, all of it the same: applied, and the view right again", || {
        list.list(0, again.clone(), NOW);
        view.refresh(list.rows().expect("listed"), NOW)
    });
    let rows = list.rows().expect("listed");
    view.set_filter(Filter::default());
    timed("all sorted by restarts, then by node", || {
        for column in [3, 6] {
            view.set_sort(by(column));
            view.refresh(rows, NOW);
        }
    });
    timed("filtered by `web`, then by `s:running worker`", || {
        for words in ["web", "s:running worker"] {
            view.set_filter(Filter::new(words));
            view.refresh(rows, NOW);
        }
    });
    timed("40 rows' text, 12 columns each", || {
        let text = |place| {
            let row = view.row(rows, place).expect("a row");
            (0..12).map(|column| row.text(ColumnId::Cell(column), NOW).len()).sum::<usize>()
        };
        (1_000..1_040).map(text).sum::<usize>()
    });

    drop(again);
    let full = held();
    list.list(0, Default::default(), NOW);
    view.refresh(list.rows().expect("listed"), NOW);
    println!("held once all rows are gone: {:.3} MB less", mb(full - held()));
    println!("still held: {:.3} MB", mb(held().saturating_sub(before)));

    let groups = serves();
    println!("\nServed: 1,000 kinds, {:.2} MB of JSON", mb(groups.len()));
    let before = held();
    MOST.store(before, Ordering::Relaxed);
    let read = timed("read", || walk(&groups));
    assert_eq!(read.discovery.kinds().len(), 1_000);
    let most = MOST.load(Ordering::Relaxed) - before;
    println!("held: {:.2} MB, at most {:.2} MB", mb(held() - before), mb(most));
    timed("a kind found by its name, the last of them", || {
        read.discovery.find("kind9s.team99.acme.example").expect("it is there").kind.clone()
    });
}
