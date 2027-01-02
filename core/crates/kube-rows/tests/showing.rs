//! A list as it is shown, spoken and taken elsewhere.

mod common;

use common::*;
use overterm_kube_rows::export::{Format, file_name};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::label;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::rows::Rows;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::{Beside, ColumnId, Layout, Layouts, Used, columns};
use overterm_kube_rows::view::{Sort, View};
use serde_json::{Value, json};

const NOW: i64 = 1_793_700_000_000;

fn list(kind: &Kind, columns: Value, cells: &[Value]) -> Rows {
    let mut rows = Rows::new(kind.clone());
    rows.list(None, read(kind, Some("shop"), &table(columns, cells)), NOW);
    rows
}

fn titles(rows: &Rows, scope: &Scope, layout: &Layout) -> Vec<String> {
    columns(rows, scope, layout, Beside::default()).into_iter().map(|column| column.title).collect()
}

fn ids(texts: &[&str]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

#[test]
fn a_list_shows_kubectls_columns() {
    let pods = list(&Kind::pods(), pod_definitions(), &[]);
    let (one, all) = (Scope::of(["shop"]), Scope::all());
    let wide = Layout { wide: true, ..Layout::default() };
    assert_eq!(titles(&pods, &one, &Layout::default()), POD_COLUMNS[..5]);
    assert_eq!(titles(&pods, &one, &wide), POD_COLUMNS);
    assert_eq!(titles(&pods, &all, &Layout::default())[..2], ["Namespace", "Name"]);
    assert_eq!(titles(&pods, &Scope::of(["a", "b"]), &Layout::default())[0], "Namespace");

    let nodes = Kind::new("", "v1", "nodes", false);
    assert_eq!(
        titles(&list(&nodes, definitions(&["Name", "Status"]), &[]), &all, &wide),
        ["Name", "Status"]
    );
    let its_own =
        list(&deployments(), definitions(&["Name", "NAMESPACE", "Ready", "Age", "X"]), &[]);
    assert_eq!(
        titles(&its_own, &all, &wide),
        ["Name", "NAMESPACE", "Ready", "Status", "Age", "X"],
        "one Namespace, and the Status before Age"
    );
    assert!(titles(&Rows::new(Kind::pods()), &all, &wide).is_empty(), "nothing listed yet");

    let shown = columns(&its_own, &one, &Layout::default(), Beside::default());
    assert_eq!(
        shown.iter().map(|column| column.numeric).collect::<Vec<_>>(),
        [false, false, true, false, true, false]
    );
    assert_eq!(
        (shown[3].id, shown[3].help.is_empty(), shown[0].help.is_empty()),
        (ColumnId::Status, false, true)
    );
}

#[test]
fn columns_stay_where_they_were_dragged() {
    let pods = list(&Kind::pods(), pod_definitions(), &[]);
    let one = Scope::of(["shop"]);
    // Age before Ready, IP hidden among them.
    let mut layout = Layout {
        wide: true,
        hidden: ids(&["c5", "c0"]),
        widths: vec![("c4".into(), 80.0)],
        ..Layout::default()
    };
    assert_eq!(
        titles(&pods, &one, &layout),
        ["Name", "Ready", "Status", "Restarts", "Age", "Node"],
        "a list keeps its names"
    );
    layout.drag(&pods, &one, Beside::default(), &[0, 4, 1, 2, 3, 6].map(ColumnId::Cell));
    assert_eq!(layout.order, ["c0", "c4", "c1", "c2", "c3", "c5", "c6"]);
    assert_eq!(
        titles(&pods, &one, &layout),
        ["Name", "Age", "Ready", "Status", "Restarts", "Node"]
    );
    assert_eq!(columns(&pods, &one, &layout, Beside::default())[1].width, Some(80.0));
    // A column that comes later stands behind the one it follows.
    assert_eq!(titles(&pods, &Scope::all(), &layout)[..3], ["Namespace", "Name", "Age"]);
    let without = Layout { order: ids(&["c6", "gone", "c0"]), ..Layout::default() };
    assert_eq!(titles(&pods, &one, &without), ["Name", "Ready", "Status", "Restarts", "Age"]);
    // Dragged while -o wide's are not shown: they keep their places.
    let mut narrow = Layout::default();
    narrow.drag(&pods, &one, Beside::default(), &[0, 2, 1, 3, 4].map(ColumnId::Cell));
    assert_eq!(narrow.order, ["c0", "c2", "c1", "c3", "c4", "c5", "c6"]);
}

#[test]
fn each_kinds_layout_is_kept_and_the_default_forgotten() {
    let sorted = Layout {
        sort: Some("c3".into()),
        ascending: false,
        hidden: ids(&["c1"]),
        widths: vec![("c0".into(), 120.5)],
        ..Layout::default()
    };
    let wide = Layout { wide: true, order: ids(&["c1", "c0"]), ..Layout::default() };
    let mut layouts = Layouts::default();
    assert_eq!(*layouts.of("pods"), Layout::default());
    assert!(layouts.set("pods", sorted.clone()) && !layouts.set("pods", sorted.clone()));
    assert!(layouts.set("deployments.apps", wide.clone()));
    assert_eq!(
        layouts.of("pods").sort(),
        Some(Sort { column: ColumnId::Cell(3), descending: true })
    );
    assert_eq!(Layouts::read(&layouts.to_string()), layouts);
    assert!(layouts.set("deployments.apps", Layout::default()));
    assert!(!layouts.to_string().contains("deployments"));

    for at in 0..Layouts::MOST + 5 {
        layouts.set(&format!("kind{at}"), wide.clone());
    }
    assert_eq!(*layouts.of("pods"), Layout::default(), "the oldest change goes first");
    assert_eq!((layouts.of("kind4").wide, layouts.of("kind5").wide), (false, true));
    assert_eq!(Layouts::read(&layouts.to_string()), layouts);
}

#[test]
fn layouts_of_another_version_are_read_as_far_as_they_go() {
    let old = r#"{"kinds":{"pods":{"sortColumn":"c3","ascending":false,"wide":true,"hidden":["c1"]}},"order":["pods"]}"#;
    let pods = Layout {
        sort: Some("c3".into()),
        ascending: false,
        wide: true,
        hidden: ids(&["c1"]),
        ..Layout::default()
    };
    assert_eq!(*Layouts::read(old).of("pods"), pods);
    let odd = r#"{"kinds":{"a":{"sortColumn":5,"wide":"yes","hidden":[1,"cpu"],"widths":{"c0":-5,"c1":"x","c2":7}},"b":3},"order":["a","b","c",4,"a"]}"#;
    let left =
        Layout { hidden: ids(&["cpu"]), widths: vec![("c2".into(), 7.0)], ..Layout::default() };
    assert_eq!(
        (Layouts::read(odd).of("a").into_owned(), Layouts::read(odd).of("b").into_owned()),
        (left, Layout::default())
    );
    for text in ["", "not json", "[]", "null", r#"{"kinds":[],"order":{}}"#, &"[".repeat(100_000)] {
        assert_eq!(Layouts::read(text), Layouts::default());
    }
    let unknown = Layout { sort: Some("cpu".into()), ..Layout::default() };
    assert_eq!(unknown.sort(), None, "a column nobody knows any more");
}

#[test]
fn a_columns_name_is_read_back() {
    for id in [ColumnId::Cell(0), ColumnId::Cell(12), ColumnId::Namespace, ColumnId::Status] {
        assert_eq!(id.to_string().parse(), Ok(id));
    }
    for text in ["", "c", "c-1", "cpu", "Namespace"] {
        assert_eq!(text.parse::<ColumnId>(), Err(()), "{text}");
    }
}

fn spoken(kind: &Kind, name: &str, columns: &[&str], cells: Value) -> String {
    let rows = list(kind, definitions(columns), &[cells]);
    label::said(rows.iter().next().expect("a row"), name, NOW)
}

#[test]
fn a_row_is_said_in_words() {
    let pod = |cells| spoken(&Kind::pods(), "Pod", &POD_COLUMNS[..5], cells);
    assert_eq!(
        pod(json!(["web-1", "1/1", "Running", 0, "5m"])),
        "web-1, Pod, in namespace shop, Running, 1 of 1 ready, age 5m"
    );
    assert_eq!(
        pod(json!(["api-0", "0/1", "CrashLoopBackOff", "7 (2m ago)", "60m"])),
        "api-0, Pod, in namespace shop, failing: CrashLoopBackOff, 0 of 1 ready, 7 restarts, last 2m ago, age 60m"
    );
    assert_eq!(
        pod(json!(["a", "", " ", 1, "<unknown>"])),
        "a, Pod, in namespace shop, 1 restart, age <unknown>"
    );
    assert_eq!(pod(json!(["a"])), "a, Pod, in namespace shop");
    assert_eq!(
        spoken(
            &deployments(),
            "Deployment",
            &["Name", "Ready", "Up-to-date", "Available", "Age"],
            json!(["web", "1/3", 3, 1, "2d"])
        ),
        "web, Deployment, in namespace shop, Unavailable 1/3, 1 of 3 ready, age 2d"
    );
    let nodes = Kind::new("", "v1", "nodes", false);
    assert_eq!(
        spoken(&nodes, "Node", &["Name", "Status", "Age"], json!(["node-a", "Ready", "9d"])),
        "node-a, Node, Ready, age 9d"
    );
}

#[test]
fn a_list_is_written_as_it_is_shown() {
    let widgets = Kind::new("example.com", "v1", "widgets", true);
    let cells = [
        json!(["web", "plain", "5m"]),
        json!(["a,b", "say \"hi\"", "x"]),
        json!(["multi", "one\ntwo", "a\r\nb"]),
        json!(["=HYPERLINK(\"x\")", "+1", "-2"]),
        json!(["@cmd", "-", "-rf"]),
        json!(["tab", "\tx", "-1.5"]),
        json!(["inf", "-inf", "\n=1"]),
    ];
    let rows = list(&widgets, definitions(&["Name", "=Message", "Third"]), &cells);
    let mut view =
        View::new(Default::default(), Some(Sort { column: ColumnId::Cell(0), descending: false }));
    view.refresh(&rows, NOW);
    let shown = columns(&rows, &Scope::of(["shop"]), &Layout::default(), Beside::default());
    let csv = Format::Commas.write(&rows, &view, 0..view.len(), &shown, NOW, &|_, _| String::new());
    let wanted = [
        "Name,'=Message,Third",
        r#""'=HYPERLINK(""x"")",'+1,-2"#,
        "'@cmd,-,'-rf",
        r#""a,b","say ""hi""",x"#,
        // As the Swift app's: `-inf` is a number, and a line break in front
        // runs nothing.
        "inf,-inf,\"\n=1\"",
        "multi,\"one\ntwo\",\"a\r\nb\"",
        "tab,'\tx,-1.5",
        "web,plain,5m\n",
    ];
    assert_eq!(csv, wanted.join("\n"));
    let tabs = Format::Tabs.write(&rows, &view, [3, 4, 99], &shown, NOW, &|_, _| String::new());
    assert_eq!(tabs, "Name\t'=Message\tThird\ninf\t-inf\t =1\nmulti\tone two\ta  b");
    // Ages and a pod's failure as they are drawn, not as they were sent.
    let pods = list(
        &Kind::pods(),
        definitions(&POD_COLUMNS[..5]),
        &[json!(["a", "0/1", "Init:Error", 0, "5m"])],
    );
    let mut view = View::default();
    view.refresh(&pods, NOW);
    let shown = columns(&pods, &Scope::all(), &Layout::default(), Beside::default());
    let csv =
        Format::Commas.write(&pods, &view, 0..1, &shown, NOW + 3_600_000, &|_, _| String::new());
    assert_eq!(csv.lines().nth(1), Some("shop,a,0/1,Error (init container),0,65m"));
}

#[test]
fn a_file_says_what_list_it_is() {
    let pods = Kind::pods();
    assert_eq!(file_name("dev", &deployments(), &Scope::of(["shop"])), "dev-shop-deployments.csv");
    assert_eq!(file_name("dev", &pods, &Scope::all()), "dev-all-pods.csv");
    assert_eq!(
        file_name("dev", &Kind::new("", "v1", "nodes", false), &Scope::of(["shop"])),
        "dev-nodes.csv"
    );
    assert_eq!(file_name("dev", &pods, &Scope::of(["c", "a", "b"])), "dev-a-b-c-pods.csv");
    assert_eq!(
        file_name("dev", &pods, &Scope::of(["c", "a", "b", "d"])),
        "dev-4-namespaces-pods.csv"
    );
    assert_eq!(
        file_name("arn:x:cluster/acme", &pods, &Scope::of(["shop"])),
        "arn_x_cluster_acme-shop-pods.csv"
    );
    assert_eq!(file_name("../../etc", &pods, &Scope::all()), "_.._etc-all-pods.csv");
    assert!(file_name(&"ç".repeat(500), &pods, &Scope::all()).len() <= 204);
}

#[test]
fn what_is_used_stands_before_the_age_and_sorts_by_what_is_known() {
    let cells = ["b", "c", "a"].map(|name| json!([name, "1/1", "Running", "0", "5m"]));
    let heads = definitions(&["Name", "Ready", "Status", "Restarts", "Age"]);
    let pods = list(&Kind::pods(), heads, &cells);
    let one = Scope::of(["shop"]);
    let titles = |layout: &Layout, beside| {
        let all = columns(&pods, &one, layout, beside).into_iter();
        all.map(|it| it.title).collect::<Vec<_>>()
    };
    let (uses, wide) = (
        Beside { uses: true, shares: true, volumes: false },
        Layout { wide: true, ..Layout::default() },
    );
    let usual = ["Name", "Ready", "Status", "Restarts", "CPU", "Memory", "Age"];
    assert_eq!(titles(&Layout::default(), uses), usual);
    assert_eq!(titles(&wide, uses)[6..], ["%CPU/R", "%CPU/L", "%MEM/R", "%MEM/L", "Age"]);
    assert_eq!(titles(&wide, Beside::default()).len(), 5);
    for used in Used::ALL.map(ColumnId::Used) {
        assert_eq!(used.to_string().parse(), Ok(used));
    }
    // The one of which nothing is known is last either way.
    let by = |descending| Some(Sort { column: ColumnId::Used(Used::Cpu), descending });
    let mut view = View::new(Default::default(), by(true));
    let numbers = [("a", 0.1), ("c", 0.4)];
    view.set_numbers(numbers.map(|(name, it)| (RowId::new(Some("shop"), name), it)).into());
    let names = |view: &mut View| {
        view.refresh(&pods, NOW);
        let names = (0..view.len()).map(|at| view.row(&pods, at).unwrap().id().name.to_owned());
        names.collect::<Vec<_>>()
    };
    assert_eq!(names(&mut view), ["c", "a", "b"]);
    view.set_sort(by(false));
    assert_eq!(names(&mut view), ["a", "c", "b"]);
    view.set_numbers([(RowId::new(Some("shop"), "b"), 0.0)].into());
    assert_eq!(names(&mut view), ["b", "a", "c"]);
    let shown = columns(&pods, &one, &Layout::default(), uses);
    let says = |id: overterm_kube_rows::row::Id, it: Used| format!("{} {it:?}", id.name);
    let csv = Format::Commas.write(&pods, &view, 0..1, &shown, NOW, &says);
    assert!(csv.lines().nth(1).unwrap().contains("b Cpu,b Memory"), "{csv}");
}
