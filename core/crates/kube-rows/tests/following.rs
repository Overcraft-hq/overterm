//! Lists that change, and views kept right over them.

mod common;

use std::collections::BTreeMap;

use common::*;
use overterm_kube_rows::filter::Filter;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::rows::{Change, Limits, Rows};
use overterm_kube_rows::shown::ColumnId;
use overterm_kube_rows::table::Table;
use overterm_kube_rows::view::{Drawn, Sort, Steps, View};
use serde_json::{Value, json};

const NOW: i64 = 1_793_700_000_000;
const MINUTE: i64 = 60_000;

/// Pods of any namespace, each with the metadata that says which.
fn pods(rows: &[(&str, Value)]) -> Table {
    let cells: Vec<Value> = rows.iter().map(|(_, cells)| cells.clone()).collect();
    let mut answer = table(pod_definitions(), &cells);
    for (at, (namespace, _)) in rows.iter().enumerate() {
        answer["rows"][at]["object"] = json!({"metadata": {"namespace": namespace}});
    }
    read(&Kind::pods(), None, &answer)
}

fn pod(namespace: &str, name: &str, status: &str) -> Change {
    Change::Put(pods(&[(namespace, json!([name, "1/1", status, 0, "5m"]))]).rows.remove(0))
}

fn gone(namespace: &str, name: &str) -> Change {
    Change::Gone(RowId::new(Some(namespace), name))
}

fn all(rows: &Rows) -> Vec<String> {
    rows.iter().map(|row| row.id().to_string()).collect()
}

fn shown(view: &View, rows: &Rows) -> Vec<String> {
    (0..view.len()).map(|place| view.row(rows, place).expect("a row").id().to_string()).collect()
}

fn listed(rows: &[(&str, Value)]) -> Rows {
    let mut list = Rows::new(Kind::pods());
    list.list(None, pods(rows), NOW);
    list
}

fn by(column: ColumnId, descending: bool) -> Option<Sort> {
    Some(Sort { column, descending })
}

#[test]
fn changes_are_applied_in_the_order_they_came() {
    let mut rows = listed(&[
        ("b", json!(["x"])),
        ("a", json!(["y"])),
        ("a", json!(["x"])),
        ("a", json!(["y", "2/2"])),
    ]);
    assert_eq!(all(&rows), ["a/x", "a/y", "b/x"]);
    assert_eq!(
        rows.get(RowId::new(Some("a"), "y").as_ref()).expect("listed twice").row().cell(1).text,
        "2/2",
        "the last stands"
    );
    rows.change(
        vec![
            pod("a", "z", "Running"),
            gone("a", "z"),
            gone("a", "x"),
            pod("a", "x", "Pending"),
            gone("c", "no"),
            pod("a", "a", "Running"),
        ],
        NOW,
    );
    assert_eq!(all(&rows), ["a/a", "a/x", "a/y", "b/x"]);
    assert_eq!(rows.get(RowId::new(Some("a"), "x").as_ref()).expect("again").status(), "Pending");
    assert!(rows.get(RowId::new(Some("a"), "z").as_ref()).is_none());
}

#[test]
fn a_namespace_is_listed_again_and_left_alone_by_the_others() {
    let mut rows = listed(&[
        ("a", json!(["1"])),
        ("b", json!(["1"])),
        ("b", json!(["2"])),
        ("b-c", json!(["1"])),
        ("c", json!(["1"])),
    ]);
    rows.list(
        Some("b"),
        pods(&[("b", json!(["0"])), ("b", json!(["2"])), ("a", json!(["elsewhere"]))]),
        NOW,
    );
    assert_eq!(all(&rows), ["a/1", "b/0", "b/2", "b-c/1", "c/1"]);
    rows.leave("b");
    rows.leave("nowhere");
    assert_eq!(all(&rows), ["a/1", "b-c/1", "c/1"]);
    rows.list(Some("b"), pods(&[("b", json!(["9"]))]), NOW);
    assert_eq!(all(&rows), ["a/1", "b/9", "b-c/1", "c/1"]);
    rows.list(None, pods(&[]), NOW);
    assert!(rows.is_empty() && rows.size() == 0);
}

#[test]
fn whoever_draws_hears_what_changed() {
    let mut rows = listed(&[
        ("a", json!(["1", "1/1", "Running", 0, "5m"])),
        ("a", json!(["2", "1/1", "Running", 0, "5m"])),
        ("a", json!(["3"])),
    ]);
    let mut view = View::default();
    assert_eq!(view.refresh(&rows, NOW), Drawn::All);
    assert_eq!(view.refresh(&rows, NOW), Drawn::Same);

    // The same again says nothing; a list again says only what differs.
    rows.change(vec![pod("a", "1", "Running")], NOW);
    assert_eq!(view.refresh(&rows, NOW), Drawn::Same);
    rows.list(
        None,
        pods(&[
            ("a", json!(["1", "0/1", "Error", 0, "5m"])),
            ("a", json!(["3"])),
            ("b", json!(["0"])),
        ]),
        NOW,
    );
    let Drawn::Some(steps) = view.refresh(&rows, NOW) else { panic!() };
    assert_eq!((&*steps.gone, &*steps.came, &*steps.moved), (&[1][..], &[2][..], &[][..]));
    let [(0, changed)] = steps.changed[..] else { panic!("{steps:?}") };
    assert_eq!(
        (0..7).filter(|at| changed.has(*at)).collect::<Vec<_>>(),
        [1, 2],
        "Ready and Status"
    );

    // Another object of the same name is another row.
    rows.change(vec![gone("a", "3")], NOW);
    rows.change(vec![pod("a", "3", "Running")], NOW);
    assert_eq!(
        view.refresh(&rows, NOW),
        Drawn::Some(Steps { gone: vec![1], came: vec![1], ..Steps::default() })
    );

    let mut sorted = View::new(Filter::default(), by(ColumnId::Cell(2), false));
    sorted.refresh(&rows, NOW);
    assert_eq!(shown(&sorted, &rows), ["a/1", "a/3", "b/0"], "Error, Running, and none");
    rows.change(vec![pod("a", "1", "Unknown")], NOW);
    let Drawn::Some(steps) = sorted.refresh(&rows, NOW) else { panic!() };
    assert_eq!((steps.moved, steps.changed.len()), (vec![(0, 1)], 1));
    assert_eq!(sorted.place_of(&rows, RowId::new(Some("a"), "1").as_ref()), Some(1));
    assert_eq!(sorted.place_of(&rows, RowId::new(Some("a"), "0").as_ref()), None);
}

#[test]
fn a_change_a_filter_hides_is_no_change() {
    let mut rows =
        listed(&[("a", json!(["1", "1/1", "Running"])), ("a", json!(["2", "0/1", "Error"]))]);
    let mut view = View::new(Filter::new("is:failing"), None);
    view.refresh(&rows, NOW);
    assert_eq!(shown(&view, &rows), ["a/2"]);
    rows.change(vec![pod("a", "1", "Pending"), pod("a", "3", "Running")], NOW);
    assert_eq!(view.refresh(&rows, NOW), Drawn::Same);
    rows.change(vec![pod("a", "3", "CrashLoopBackOff"), pod("a", "2", "Running")], NOW);
    assert_eq!(
        view.refresh(&rows, NOW),
        Drawn::Some(Steps { gone: vec![0], came: vec![0], ..Steps::default() })
    );
    assert_eq!(rows.wrong(), 1);
    view.set_filter(Filter::new("is:failing"));
    assert_eq!(view.refresh(&rows, NOW), Drawn::Same, "the same filter is no other");
    view.set_filter(Filter::new("pend"));
    assert_eq!(
        (view.refresh(&rows, NOW), shown(&view, &rows)),
        (Drawn::All, vec!["a/1".to_owned()])
    );
}

#[test]
fn an_age_goes_on_and_never_back() {
    let aged = |text: &str| {
        Change::Put(pods(&[("a", json!(["1", "1/1", "Running", 0, text]))]).rows.remove(0))
    };
    let mut rows = Rows::new(Kind::pods());
    rows.list(None, pods(&[("a", json!(["1", "1/1", "Running", 0, "5h"]))]), NOW);
    let mut view = View::default();
    view.refresh(&rows, NOW);
    let text = |rows: &Rows, now| {
        rows.iter().next().expect("a row").text(ColumnId::Cell(4), now).into_owned()
    };
    assert_eq!((text(&rows, NOW), text(&rows, NOW + 59 * MINUTE)), ("5h".into(), "5h59m".into()));
    // Reckoned as 5h40m, and said to be 5h40m: nothing new.
    rows.change(vec![aged("5h40m")], NOW + 40 * MINUTE);
    assert_eq!(view.refresh(&rows, NOW), Drawn::Same);
    // The server knows better, for its first word was rounded down.
    rows.change(vec![aged("6h10m")], NOW + 41 * MINUTE);
    assert!(
        matches!(view.refresh(&rows, NOW), Drawn::Some(steps) if steps.changed[0].1.has(4) && !steps.changed[0].1.has(3))
    );
    assert_eq!(text(&rows, NOW + 42 * MINUTE), "6h11m");
    // Made again while nobody looked.
    rows.change(vec![aged("3s")], NOW + 50 * MINUTE);
    assert_eq!(text(&rows, NOW + 50 * MINUTE), "3s");
    // Past eight hours a cell says whole hours: the minutes known stay known.
    let mut days = listed(&[("a", json!(["1", "1/1", "Running", 0, "9h"]))]);
    days.change(vec![aged("9h")], NOW + 50 * MINUTE);
    assert_eq!(text(&days, NOW + 60 * MINUTE), "10h");
    // Its metadata says it to the second, whatever the cell says.
    let mut answer = table(pod_definitions(), &[json!(["1", "1/1", "Running", 0, "<unknown>"])]);
    answer["rows"][0]["object"] =
        json!({"metadata": {"creationTimestamp": "2026-11-03T09:58:20Z"}});
    days.list(None, read(&Kind::pods(), None, &answer), NOW);
    assert_eq!(
        (text(&days, NOW), days.iter().next().expect("a row").age(NOW)),
        ("100s".into(), Some(100))
    );
    assert_eq!(text(&days, NOW - MINUTE * 5), "0s", "a clock behind the server's");
}

#[test]
fn a_filter_by_age_lets_rows_go_as_they_grow_old() {
    let rows = listed(&[
        ("a", json!(["old", "", "", 0, "9m50s"])),
        ("a", json!(["young", "", "", 0, "1m"])),
        ("a", json!(["none"])),
    ]);
    let mut view = View::new(Filter::new("age:<10m"), by(ColumnId::Cell(4), false));
    view.refresh(&rows, NOW);
    assert_eq!(shown(&view, &rows), ["a/young", "a/old"]);
    assert_eq!(view.refresh(&rows, NOW + 5_000), Drawn::Same);
    assert_eq!(
        view.refresh(&rows, NOW + 11_000),
        Drawn::Some(Steps { gone: vec![1], ..Steps::default() })
    );
}

#[test]
fn numbers_ages_and_texts_are_sorted_each_their_way() {
    let rows = listed(&[
        ("a", json!(["Zeta", "1/1", "running", "10 (2m ago)", "2d"])),
        ("a", json!(["alpha", "0/1", "Pending", 9, "45s"])),
        ("a", json!(["beta", "1/1", null, 0, "5m30s"])),
        ("b", json!(["alpha", "1/1", "Error", null, null])),
        ("b", json!(["çay", "1/1", "ÖDE", 9, "2d"])),
    ]);
    let sorted = |column, descending| {
        let mut view = View::new(Filter::default(), by(column, descending));
        view.refresh(&rows, NOW);
        shown(&view, &rows).join(" ")
    };
    assert_eq!(sorted(ColumnId::Cell(0), false), "a/alpha b/alpha a/beta a/Zeta b/çay");
    assert_eq!(
        sorted(ColumnId::Cell(0), true),
        "b/çay a/Zeta a/beta a/alpha b/alpha",
        "equal ones as they were"
    );
    assert_eq!(
        sorted(ColumnId::Cell(2), false),
        "b/alpha a/alpha a/Zeta b/çay a/beta",
        "a cell that says nothing is last"
    );
    assert_eq!(
        sorted(ColumnId::Cell(2), true),
        "b/çay a/Zeta a/alpha b/alpha a/beta",
        "either way"
    );
    assert_eq!(sorted(ColumnId::Cell(3), false), "a/beta a/alpha b/çay a/Zeta b/alpha");
    assert_eq!(sorted(ColumnId::Cell(4), false), "a/alpha a/beta a/Zeta b/çay b/alpha");
    assert_eq!(sorted(ColumnId::Namespace, true), "b/alpha b/çay a/Zeta a/alpha a/beta");
    assert_eq!(
        sorted(ColumnId::Cell(99), true),
        "a/Zeta a/alpha a/beta b/alpha b/çay",
        "no such column"
    );
}

#[test]
fn a_cron_jobs_last_schedule_is_a_time() {
    let kind = Kind::new("batch", "v1", "cronjobs", true);
    let columns = definitions(&["Name", "Last Schedule"]);
    let mut rows = Rows::new(kind.clone());
    rows.list(
        None,
        read(
            &kind,
            Some("a"),
            &table(columns, &[json!(["x", "2d"]), json!(["y", "<none>"]), json!(["z", "50m"])]),
        ),
        NOW,
    );
    let mut view = View::new(Filter::default(), by(ColumnId::Cell(1), false));
    view.refresh(&rows, NOW);
    assert_eq!(shown(&view, &rows), ["a/z", "a/x", "a/y"]);
}

#[test]
fn other_columns_make_every_row_another() {
    let kind = Kind::new("example.com", "v1", "widgets", true);
    let mut rows = Rows::new(kind.clone());
    rows.list(
        None,
        read(&kind, Some("a"), &table(definitions(&["Name", "Size"]), &[json!(["x", 1])])),
        NOW,
    );
    let mut view = View::default();
    view.refresh(&rows, NOW);
    rows.list(
        None,
        read(&kind, Some("a"), &table(definitions(&["Size", "Name"]), &[json!([1, "x"])])),
        NOW,
    );
    assert_eq!(view.refresh(&rows, NOW), Drawn::All);
    assert_eq!(rows.columns().find("name"), Some(1));
    // An answer without columns has none to say, not none at all.
    rows.list(
        None,
        Table {
            columns: Default::default(),
            rows: vec![],
            version: None,
            next: None,
            remaining: None,
        },
        NOW,
    );
    assert_eq!((rows.len(), rows.columns().len()), (0, 2));
}

#[test]
fn a_list_too_long_is_cut_and_says_so() {
    let many: Vec<_> =
        (0..20).map(|at| ("a", json!([format!("{at:02}"), "1/1", "Error"]))).collect();
    let mut rows = Rows::within(Kind::pods(), Limits { rows: 5, bytes: usize::MAX });
    rows.list(None, pods(&many[..5]), NOW);
    assert!(!rows.is_cut());
    rows.change(vec![pod("a", "new", "Running"), pod("a", "00", "Running")], NOW);
    assert_eq!(
        (rows.len(), rows.is_cut(), rows.wrong()),
        (5, true, 4),
        "one known is still kept up"
    );
    rows.list(None, pods(&many[..2]), NOW);
    assert!(!rows.is_cut());

    let mut rows = Rows::within(Kind::pods(), Limits { rows: usize::MAX, bytes: 400 });
    rows.list(None, pods(&many), NOW);
    assert!(rows.is_cut() && rows.size() <= 400 && !rows.is_empty());
    let first = rows.iter().next().expect("a row").id().to_owned();
    rows.change(vec![pod("a", first.as_ref().name, &"x".repeat(500))], NOW);
    assert!(rows.get(first.as_ref()).is_none(), "never shown as it no longer is");
    rows.change(all(&rows).iter().map(|id| gone("a", &id[2..])).collect(), NOW);
    assert_eq!((rows.len(), rows.size(), rows.wrong()), (0, 0, 0));
}

/// Another way to the same answer: the rows in a map, filtered and sorted from
/// nothing each time.
struct Model(BTreeMap<(String, String), Value>);

impl Model {
    fn rows(&self) -> Rows {
        let cells: Vec<_> =
            self.0.iter().map(|((namespace, _), cells)| (&**namespace, cells.clone())).collect();
        listed(&cells)
    }
}

const NAMESPACES: [&str; 4] = ["a", "a-b", "b", "c"];

fn any_pod(chance: &mut Chance, name: usize) -> Value {
    json!([
        format!("p{name}"),
        chance.one(&["1/1", "0/1", "2/2"]),
        chance.one(&["Running", "running", "Error", "CrashLoopBackOff", "Pending", "Init:Error"]),
        chance.one(&[json!(0), json!(3), json!("4 (2m ago)"), json!(12), Value::Null]),
        chance.one(&["5m", "3s", "2d", "9m59s", "<unknown>"]),
    ])
}

#[test]
fn a_view_kept_up_is_the_view_made_anew() {
    let filters =
        ["", "is:failing", "running", "ns:a", "restarts:>3", "-status:error p1", "age:<10m"];
    let mut chance = Chance(42);
    let (mut moved, mut stepped) = (0, 0);
    for round in 0..60 {
        // Its columns come with a list, and nothing is followed without one.
        let mut rows = listed(&[]);
        let mut model = Model(BTreeMap::new());
        let mut views: Vec<(View, Vec<String>)> = Vec::new();
        for filter in filters {
            let column = *chance.one(&[
                ColumnId::Namespace,
                ColumnId::Cell(0),
                ColumnId::Cell(2),
                ColumnId::Cell(3),
                ColumnId::Cell(4),
            ]);
            let sort = if chance.below(4) == 0 { None } else { by(column, chance.below(2) == 0) };
            views.push((View::new(Filter::new(filter), sort), Vec::new()));
        }
        for _ in 0..60 {
            match chance.below(12) {
                0 => {
                    let mut again = Model(BTreeMap::new());
                    for name in 0..chance.below(40) {
                        let namespace = *chance.one(&NAMESPACES);
                        again.0.insert(
                            (namespace.into(), format!("p{name}")),
                            any_pod(&mut chance, name),
                        );
                    }
                    // As lists again are: mostly what there was.
                    let known: Vec<_> = model
                        .0
                        .iter()
                        .filter(|_| chance.below(3) > 0)
                        .map(|(id, cells)| (id.clone(), cells.clone()))
                        .collect();
                    again.0.extend(known);
                    let cells: Vec<_> = again
                        .0
                        .iter()
                        .map(|((namespace, _), cells)| (&**namespace, cells.clone()))
                        .collect();
                    if chance.below(2) == 0 {
                        rows.list(None, pods(&cells), NOW);
                    } else {
                        // The same, row by row; one is told of and gone again.
                        rows.begin(None);
                        rows.change(vec![pod("a", "p99", "Running")], NOW);
                        for some in pods(&cells).rows.chunks(7) {
                            rows.change(some.iter().cloned().map(Change::Put).collect(), NOW);
                        }
                        rows.change(vec![gone("a", "p99")], NOW);
                        rows.end(None);
                    }
                    model = again;
                }
                1 => {
                    let namespace = *chance.one(&NAMESPACES);
                    model.0.retain(|(of, _), _| of != namespace);
                    let new: Vec<_> = (0..chance.below(6))
                        .map(|name| (namespace, any_pod(&mut chance, name)))
                        .collect();
                    model.0.extend(new.iter().enumerate().map(|(name, (_, cells))| {
                        ((namespace.into(), format!("p{name}")), cells.clone())
                    }));
                    if new.is_empty() {
                        rows.leave(namespace)
                    } else {
                        rows.list(Some(namespace), pods(&new), NOW)
                    }
                }
                _ => {
                    let mut changes = Vec::new();
                    for _ in 0..1 + chance.below(6) {
                        let (namespace, name) = (*chance.one(&NAMESPACES), chance.below(30));
                        if chance.below(3) == 0 {
                            model.0.remove(&(namespace.into(), format!("p{name}")));
                            changes.push(gone(namespace, &format!("p{name}")));
                        } else {
                            let cells = any_pod(&mut chance, name);
                            model.0.insert((namespace.into(), format!("p{name}")), cells.clone());
                            changes.push(Change::Put(pods(&[(namespace, cells)]).rows.remove(0)));
                        }
                    }
                    rows.change(changes, NOW);
                }
            }
            let anew = model.rows();
            assert_eq!(all(&rows), all(&anew));
            assert_eq!((rows.wrong(), rows.size()), (anew.wrong(), anew.size()));
            for (view, before) in &mut views {
                // Some are drawn seldom.
                if chance.below(3) == 0 {
                    continue;
                }
                let drawn = view.refresh(&rows, NOW);
                let mut fresh = View::new(view.filter().clone(), view.sort());
                fresh.refresh(&anew, NOW);
                let now = shown(view, &rows);
                assert_eq!(
                    now,
                    shown(&fresh, &anew),
                    "round {round}, {:?} {:?}",
                    view.filter(),
                    view.sort()
                );
                match drawn {
                    Drawn::All => {}
                    Drawn::Same => assert_eq!(*before, now),
                    Drawn::Some(steps) => {
                        let mut taken: Vec<usize> = steps
                            .gone
                            .iter()
                            .copied()
                            .chain(steps.moved.iter().map(|(from, _)| *from))
                            .collect();
                        taken.sort();
                        let mut put: Vec<(usize, String)> =
                            steps.came.iter().map(|to| (*to, now[*to].clone())).collect();
                        put.extend(
                            steps.moved.iter().map(|(from, to)| (*to, before[*from].clone())),
                        );
                        put.sort();
                        taken.iter().rev().for_each(|place| drop(before.remove(*place)));
                        put.into_iter().for_each(|(place, id)| before.insert(place, id));
                        assert_eq!(*before, now, "{steps:?}");
                        moved += steps.moved.len();
                        stepped += 1;
                    }
                }
                *before = now;
            }
        }
    }
    assert!(stepped > 10_000 && moved > 1_000, "{stepped} {moved}");
}

#[test]
fn a_view_that_comes_late_is_made_anew() {
    let mut rows = listed(&[("a", json!(["1"]))]);
    let mut view = View::default();
    view.refresh(&rows, NOW);
    for at in 0..2_000 {
        rows.change(
            vec![pod(
                "a",
                &format!("{:03}", at % 700),
                if at % 2 == 0 { "Running" } else { "Error" },
            )],
            NOW,
        );
    }
    assert_eq!(view.refresh(&rows, NOW), Drawn::All);
    assert_eq!(shown(&view, &rows), all(&rows));
}

#[test]
fn a_view_of_another_list_is_made_anew() {
    let (one, other) =
        (listed(&[("a", json!(["1"]))]), listed(&[("a", json!(["2"])), ("a", json!(["3"]))]));
    let mut view = View::default();
    view.refresh(&one, NOW);
    assert_eq!(
        (view.refresh(&other, NOW), shown(&view, &other)),
        (Drawn::All, vec!["a/2".into(), "a/3".into()])
    );
    assert!(view.row(&one, 1).is_none() && view.row(&other, 2).is_none());
}

#[test]
fn a_list_that_was_long_gives_its_room_back() {
    let many: Vec<_> = (0..5_000)
        .map(|at| ("a", json!([format!("p{at:04}"), "1/1", "Running", 0, "5m"])))
        .collect();
    let mut rows = listed(&many);
    let mut view = View::new(Filter::default(), by(ColumnId::Cell(0), true));
    view.refresh(&rows, NOW);
    let full = rows.size();
    rows.list(None, pods(&many[..100]), NOW);
    assert!(rows.size() * 50 == full, "{} of {full}", rows.size());
    view.refresh(&rows, NOW);
    assert_eq!((view.len(), shown(&view, &rows)[0].as_str()), (100, "a/p0099"));
    rows.change(vec![pod("a", "p9", "Running"), gone("a", "p0000")], NOW);
    assert!(matches!(view.refresh(&rows, NOW), Drawn::Some(_)));
    assert_eq!((view.len(), shown(&view, &rows)[0].as_str()), (100, "a/p9"));
}

#[test]
fn a_view_stays_right_while_a_long_list_empties() {
    let names: Vec<String> = (0..1_500).map(|at| format!("p{at:04}")).collect();
    let cells: Vec<_> =
        names.iter().map(|name| ("a", json!([name, "1/1", "Running", 0, "5m"]))).collect();
    let mut rows = listed(&cells);
    let mut view = View::new(Filter::default(), by(ColumnId::Cell(0), true));
    view.refresh(&rows, NOW);
    // A few at a time, so the view always knows what went; on the way the list
    // gives its empty places back.
    for (at, some) in names.chunks(50).enumerate() {
        rows.change(some.iter().map(|name| gone("a", name)).collect(), NOW);
        view.refresh(&rows, NOW);
        let left: Vec<_> =
            names[(at + 1) * 50..].iter().rev().map(|name| format!("a/{name}")).collect();
        assert_eq!(shown(&view, &rows), left);
    }
}
