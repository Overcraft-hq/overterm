//! How long a list of 10,000 pods with 12 columns takes, and what it weighs:
//! `cargo run --release -p overterm-kube-rows --example measure_rows`
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::table::Reader;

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
    for pod in 0..pods {
        let object = if heavy { metadata(pod) } else { "null".into() };
        let _ = write!(
            text,
            r#"{}{{"cells":{},"object":{object}}}"#,
            if pod == 0 { "" } else { "," },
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

fn main() {
    let mb = |bytes: usize| bytes as f64 / 1e6;
    for heavy in [false, true] {
        let answer = list(PODS, heavy);
        println!(
            "\n{} metadata, {:.1} MB of JSON",
            if heavy { "With" } else { "Without" },
            mb(answer.len())
        );
        let reader = Reader::new(&Kind::pods(), (!heavy).then_some("shop"));
        let before = HELD.load(Ordering::Relaxed);
        MOST.store(before, Ordering::Relaxed);
        let table = timed("read", || reader.read(answer.as_bytes(), None).expect("a list"));
        println!(
            "held: {:.2} MB, at most {:.2} MB",
            mb(HELD.load(Ordering::Relaxed) - before),
            mb(MOST.load(Ordering::Relaxed) - before)
        );
        drop(table);
    }
}
