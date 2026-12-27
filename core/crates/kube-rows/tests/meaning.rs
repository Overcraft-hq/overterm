//! What a row's cells say of its object, and the words that ask for it.

mod common;

use common::*;
use overterm_kube_rows::filter::{Filter, Key, WORDS};
use overterm_kube_rows::health::{Rollout, Tone, is_numeric, says_what_is_wrong};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::rows::{Listed, Rows};
use overterm_kube_rows::shown::ColumnId;
use overterm_kube_rows::table::{Column, Columns};
use serde_json::{Value, json};

const NOW: i64 = 1_793_700_000_000;

fn list(kind: &Kind, names: &[&str], cells: &[Value]) -> Rows {
    let mut rows = Rows::new(kind.clone());
    rows.list(None, read(kind, Some("shop"), &table(definitions(names), cells)), NOW);
    rows
}

fn first(rows: &Rows) -> Listed<'_> {
    rows.iter().next().expect("a row")
}

fn pod(status: &str, ready: &str, restarts: Value) -> Rows {
    list(&Kind::pods(), &POD_COLUMNS[..5], &[json!(["web-1", ready, status, restarts, "5m"])])
}

#[test]
fn a_pod_fails_where_kubectl_says_so() {
    for (status, reason) in [
        ("CrashLoopBackOff", Some("CrashLoopBackOff")),
        ("Init:CrashLoopBackOff", Some("CrashLoopBackOff (init container)")),
        ("Init:ExitCode:3", Some("ExitCode:3 (init container)")),
        ("Signal:9", Some("Signal:9")),
        ("OOMKilled", Some("OOMKilled")),
        ("Evicted", Some("Evicted")),
        ("Running", None),
        ("Init:0/2", None),
        ("PodInitializing", None),
        ("Terminating", None),
        ("", None),
    ] {
        let rows = pod(status, "0/1", json!(0));
        let row = first(&rows);
        assert_eq!(
            row.pod().expect("a pod").failure().map(|f| f.to_string()).as_deref(),
            reason,
            "{status}"
        );
        assert_eq!((row.is_wrong(), rows.wrong()), (reason.is_some(), reason.iter().count()));
        assert_eq!(row.text(ColumnId::Cell(2), NOW), reason.unwrap_or(status));
        assert_eq!(row.status(), status, "a filter finds it by kubectl's word");
    }
}

#[test]
fn a_pods_restarts_may_say_when() {
    for (cell, restarts, last) in [
        (json!(3), Some(3), None),
        (json!("5 (2m ago)"), Some(5), Some("2m ago")),
        (json!("5 (2m"), Some(5), None),
        (json!(") 5 ("), None, None),
        (json!("many"), None, None),
        (json!(null), None, None),
    ] {
        let rows = pod("Running", "1/1", cell.clone());
        let pod = first(&rows).pod().expect("a pod");
        assert_eq!((pod.restarts, pod.last_restart), (restarts, last), "{cell}");
    }
}

#[test]
fn a_status_is_drawn_by_what_it_means() {
    for (status, ready, tone) in [
        ("Running", "1/1", Tone::Good),
        ("Running", "1/2", Tone::Waiting),
        ("Completed", "0/1", Tone::Done),
        ("Pending", "0/1", Tone::Waiting),
        ("Error", "0/1", Tone::Failed),
    ] {
        assert_eq!(first(&pod(status, ready, json!(0))).tone(), Some(tone), "{status} {ready}");
    }
    let kind = |group: &str, resource: &str| Kind::new(group, "v1", resource, true);
    for (kind, status, tone) in [
        (kind("", "nodes"), "Ready", Some(Tone::Good)),
        (kind("", "nodes"), "Ready,SchedulingDisabled", Some(Tone::Waiting)),
        (kind("", "nodes"), "NotReady,SchedulingDisabled", Some(Tone::Failed)),
        (kind("batch", "jobs"), "Complete", Some(Tone::Done)),
        (kind("batch", "jobs"), "Failed", Some(Tone::Failed)),
        (kind("", "persistentvolumeclaims"), "Lost", Some(Tone::Failed)),
        (kind("", "namespaces"), "Terminating", Some(Tone::Waiting)),
        (kind("example.com", "widgets"), "Failed", None),
    ] {
        assert_eq!(Tone::of_status(status, &kind), tone, "{kind} {status}");
    }
    assert_eq!(
        [Tone::of_release("deployed"), Tone::of_release("pending-upgrade")],
        [Tone::Good, Tone::Waiting]
    );
    assert_eq!(
        [Tone::of_release("failed"), Tone::of_release("superseded")],
        [Tone::Failed, Tone::Done]
    );
}

const DEPLOYMENT: [&str; 5] = ["Name", "Ready", "Up-to-date", "Available", "Age"];

#[test]
fn a_deployments_status_is_read_off_its_counts() {
    use Rollout::{Available, NotReady, RollingOut, ScaledToZero, Unavailable};
    for (ready, updated, available, state, words, wrong) in [
        ("3/3", 3, 3, Some(Available), "Available", false),
        ("0/0", 0, 0, Some(ScaledToZero), "Scaled to 0", false),
        ("2/3", 1, 2, Some(RollingOut { updated: 1, desired: 3 }), "Rolling out 1/3", true),
        ("0/1", 1, 0, Some(Unavailable { available: 0, desired: 1 }), "Unavailable 0/1", true),
        ("2/3", 3, 3, Some(NotReady { ready: 2, desired: 3 }), "Not ready 2/3", true),
        ("three", 3, 3, None, "", false),
    ] {
        let rows =
            list(&deployments(), &DEPLOYMENT, &[json!(["web", ready, updated, available, "1d"])]);
        let row = first(&rows);
        assert_eq!(
            (row.rollout(), &*row.status(), row.is_wrong()),
            (state, words, wrong),
            "{ready}"
        );
        assert_eq!(row.text(ColumnId::Status, NOW), words);
    }
    let columns =
        |names: &[&str]| Columns::new(names.iter().map(|name| Column::new(name)).collect());
    assert!(Rollout::applies(&deployments(), &columns(&DEPLOYMENT)));
    assert!(
        !Rollout::applies(&deployments(), &columns(&["Name", "Ready", "Status"])),
        "the server's own wins"
    );
    assert!(!Rollout::applies(&Kind::pods(), &columns(&DEPLOYMENT)));
}

#[test]
fn a_workload_is_wrong_short_of_its_replicas() {
    let apps = |resource| Kind::new("apps", "v1", resource, true);
    let wrong = |kind: &Kind, names: &[&str], cells: Value| {
        assert!(says_what_is_wrong(kind));
        first(&list(kind, names, &[cells])).is_wrong()
    };
    assert!(wrong(&apps("statefulsets"), &["Name", "Ready"], json!(["a", "1/2"])));
    assert!(!wrong(&apps("statefulsets"), &["Name", "Ready"], json!(["a", "0/0"])));
    let counts = ["Name", "Desired", "Current", "Ready"];
    assert!(
        wrong(&apps("daemonsets"), &counts, json!(["a", 3, 3, 2]))
            && !wrong(&apps("daemonsets"), &counts, json!(["a", 3, 3, 3]))
    );
    assert!(
        wrong(&apps("replicasets"), &counts, json!(["a", 3, 3, 2]))
            && !wrong(&apps("replicasets"), &counts, json!(["a", 0, 0, 0]))
    );
    let jobs = Kind::new("batch", "v1", "jobs", true);
    assert!(
        wrong(&jobs, &["Name", "Status"], json!(["a", "Failed"]))
            && !wrong(&jobs, &["Name", "Status"], json!(["a", "Running"]))
    );
    let nodes = Kind::new("", "v1", "nodes", false);
    assert!(wrong(&nodes, &["Name", "Status"], json!(["a", "NotReady,SchedulingDisabled"])));
    assert!(!wrong(&nodes, &["Name", "Status"], json!(["a", "Ready,SchedulingDisabled"])));
    // Nothing is said of what isn't known: a cell that is missing, another kind.
    assert!(!wrong(&apps("daemonsets"), &["Name"], json!(["a"])));
    let widgets = Kind::new("example.com", "v1", "widgets", true);
    assert!(
        !says_what_is_wrong(&widgets)
            && !first(&list(&widgets, &["Name", "Ready"], &[json!(["a", "0/1"])])).is_wrong()
    );
}

/// Only a person's mark makes something production, and it is no business of
/// the rows: nothing is made of a name.
#[test]
fn a_name_says_nothing_of_how_a_row_does() {
    let rows = list(
        &Kind::pods(),
        &POD_COLUMNS[..5],
        &[
            json!(["prod-api", "1/1", "Running", 0, "5m"]),
            json!(["dev-api", "1/1", "Running", 0, "5m"]),
        ],
    );
    let said: Vec<_> = rows.iter().map(|row| (row.is_wrong(), row.tone(), row.status())).collect();
    assert_eq!(said[0], said[1]);
}

#[test]
fn numbers_are_told_by_type_then_by_name() {
    let widgets = Kind::new("example.com", "v1", "widgets", true);
    let typed = Column { kind: "integer".into(), ..Column::new("Replicas") };
    assert!(is_numeric(&typed, &widgets) && is_numeric(&Column::new("Age"), &widgets));
    assert!(
        is_numeric(&Column::new("Ready"), &Kind::pods())
            && !is_numeric(&Column::new("Ready"), &widgets)
    );
    assert!(!is_numeric(&Column::new("Status"), &Kind::pods()));
}

fn some_pods() -> Rows {
    let mut answer = table(
        definitions(&POD_COLUMNS[..5]),
        &[
            json!(["api-7f9", "1/1", "Running", 0, "45s"]),
            json!(["Worker-2c1", "0/1", "CrashLoopBackOff", "7 (2m ago)", "12m"]),
            json!(["coredns-x1", "1/1", "Running", 3, "2d"]),
            json!(["çay-1", "0/1", "ImagePullBackOff", null, "<unknown>"]),
        ],
    );
    for (at, namespace) in ["shop", "shop", "kube-system", "shop"].iter().enumerate() {
        answer["rows"][at]["object"] = json!({"metadata": {"namespace": namespace}});
    }
    let mut rows = Rows::new(Kind::pods());
    rows.list(None, read(&Kind::pods(), None, &answer), NOW);
    rows
}

#[test]
fn a_filter_asks_what_its_words_say() {
    let rows = some_pods();
    let all = ["coredns-x1", "Worker-2c1", "api-7f9", "çay-1"];
    for (filter, wanted) in [
        ("", &all[..]),
        (" \t ", &all),
        ("API", &["api-7f9"]),
        ("ÇAY", &["çay-1"]),
        ("shop", &["Worker-2c1", "api-7f9", "çay-1"]),
        ("crash", &["Worker-2c1"]),
        ("name:shop", &[]),
        ("ns:shop", &["Worker-2c1", "api-7f9", "çay-1"]),
        ("ns:sho", &[]),
        ("NAMESPACE:Kube-System", &["coredns-x1"]),
        ("-ns:shop", &["coredns-x1"]),
        ("status:running ns:shop", &["api-7f9"]),
        ("status:crash|imagepull", &["Worker-2c1", "çay-1"]),
        ("-state:crash|imagepull", &["coredns-x1", "api-7f9"]),
        ("s:crash|", &["Worker-2c1"]),
        ("api|core", &["coredns-x1", "api-7f9"]),
        ("|", &[]),
        ("is:failing", &["Worker-2c1", "çay-1"]),
        ("is:failed", &["Worker-2c1", "çay-1"]),
        ("-is:failing", &["coredns-x1", "api-7f9"]),
        ("is:running", &["coredns-x1", "api-7f9"]),
        ("restarts:>3", &["Worker-2c1"]),
        ("restarts:>=3", &["coredns-x1", "Worker-2c1"]),
        ("restarts:<3", &["api-7f9"]),
        ("restarts:<=3", &["coredns-x1", "api-7f9"]),
        ("restarts:=7", &["Worker-2c1"]),
        ("restarts:0", &["api-7f9"]),
        ("-restarts:>0", &["api-7f9", "çay-1"]),
        ("restarts:many", &[]),
        ("restarts:>", &[]),
        ("restarts:>+3", &[]),
        ("restarts:=>3", &[]),
        ("restarts:٣", &[]),
        ("restarts:99999999999999999999", &[]),
        ("-restarts:many", &all),
        ("age:<10m", &["api-7f9"]),
        ("age:>1.5h", &["coredns-x1"]),
        ("age:12min", &["Worker-2c1"]),
        ("age:<=720", &["Worker-2c1", "api-7f9"]),
        ("age:<2w", &[]),
        ("age:<1.2.3m", &[]),
        // The server's: the rows it sends are those asked for.
        ("label:app=worker -field:status.phase=Running node:worker-1", &all),
        // A word that is still being typed, and one that is no key.
        ("ns:", &all),
        ("-ns:", &all),
        ("-", &["Worker-2c1", "api-7f9", "coredns-x1", "çay-1"]),
        ("http://x", &[]),
    ] {
        let filter_read = Filter::new(filter);
        let mut held: Vec<_> = rows
            .iter()
            .filter(|row| filter_read.holds(*row, NOW))
            .map(|row| row.id().name)
            .collect();
        let mut wanted = wanted.to_vec();
        held.sort();
        wanted.sort();
        assert_eq!(held, wanted, "{filter}");
    }
}

#[test]
fn a_filters_words_are_read_as_typed() {
    let terms = |text: &str| {
        Filter::new(text)
            .terms()
            .iter()
            .map(|t| (t.key, t.negated, t.raw.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        terms("label:app=API -field:status.phase=Running Api-7F :x l:a:b"),
        [
            (Key::Label, false, "app=API".into()),
            (Key::Field, true, "status.phase=Running".into()),
            (Key::Text, false, "Api-7F".into()),
            (Key::Text, false, ":x".into()),
            (Key::Label, false, "a:b".into()),
        ]
    );
    assert!(Filter::new("label:app node:x").is_empty() && !Filter::new("label:app x").is_empty());
    assert!(Filter::new("web age:<5m").asks_age() && !Filter::new("web").asks_age());
}

#[test]
fn the_help_names_every_key_once() {
    let mut names: Vec<_> = WORDS.iter().flat_map(|word| word.names).collect();
    assert!(names.iter().all(|name| !name.is_empty() && **name == name.to_lowercase()));
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all);
    for word in WORDS {
        let read = Filter::new(&format!("{}:5", word.names[0]));
        assert_eq!(read.terms()[0].key, word.key);
        assert!(!word.takes.is_empty());
    }
}
