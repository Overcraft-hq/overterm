//! What is asked of the server, and what is made of its answers.

mod common;

use std::sync::Arc;

use common::*;
use overterm_kube_rows::ask::{Carried, Listing, Pages, refuses_streams, serves_streams};
use overterm_kube_rows::filter::Filter;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::{Columns, Table};
use overterm_kube_rows::view::{Drawn, View};
use overterm_kube_rows::watch::{Event, What};
use serde_json::{Value, json};

const NOW: i64 = 1_793_700_000_000;
const TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io";

#[test]
fn a_list_is_asked_for_in_pages_of_rows() {
    let shop = Listing::new(Kind::pods(), Some("shop"));
    let ask = shop.page(None);
    assert_eq!(ask.path, "/api/v1/namespaces/shop/pods?limit=500&includeObject=None");
    assert_eq!(ask.accept, format!("{TABLE}, application/json"));
    let ask = shop.first(200);
    assert_eq!(ask.path, "/api/v1/namespaces/shop/pods?limit=200&includeObject=None");
    assert_eq!(ask.accept, TABLE, "for a look nobody is sent whole objects");
    let (selectors, _) =
        Selectors::read(&Filter::new("label:app=web field:status.phase!=Running,spec.nodeName=n1"));
    assert_eq!(
        shop.of(selectors).page(Some("a/b=")).path,
        "/api/v1/namespaces/shop/pods?limit=500&continue=a%2Fb%3D&labelSelector=app%3Dweb\
         &fieldSelector=status.phase%21%3DRunning%2Cspec.nodeName%3Dn1&includeObject=None"
    );
}

#[test]
fn more_than_rows_comes_only_where_it_is_needed() {
    let path = |kind: &Kind, namespace, carried| {
        Listing::new(kind.clone(), namespace).with(carried).page(None).path
    };
    let pods = Kind::pods();
    assert_eq!(
        path(&pods, None, Carried::Nothing),
        "/api/v1/pods?limit=500&includeObject=Metadata",
        "which namespace a row is in"
    );
    assert!(path(&pods, Some("shop"), Carried::Metadata).ends_with("includeObject=Metadata"));
    assert!(
        path(&deployments(), None, Carried::Object)
            .ends_with("/deployments?limit=500&includeObject=Object")
    );
    // What is made of it needs it.
    let keeping = Listing::new(pods.clone(), Some("shop")).keeping(|_| vec![]);
    for listing in [keeping.clone(), keeping.with(Carried::Nothing)] {
        assert!(listing.page(None).path.ends_with("includeObject=Metadata"));
    }
    let nodes = Kind::new("", "v1", "nodes", false);
    assert_eq!(
        path(&nodes, Some("shop"), Carried::Nothing),
        "/api/v1/nodes?limit=500&includeObject=None"
    );
}

#[test]
fn a_secrets_values_are_never_asked_for() {
    let secrets = Kind::new("", "v1", "secrets", true);
    for carried in [Carried::Nothing, Carried::Metadata, Carried::Object] {
        for (namespace, include) in [(Some("shop"), "None"), (None, "Metadata")] {
            let listing = Listing::new(secrets.clone(), namespace).with(carried);
            let keeping = listing.clone().keeping(|_| panic!("a Secret's metadata"));
            let asks = |list: &Listing| [list.page(None), list.watch("5", 300), list.stream(300)];
            for ask in [asks(&listing), asks(&keeping)].concat() {
                assert!(ask.path.ends_with(&format!("includeObject={include}")), "{}", ask.path);
                assert_eq!(ask.accept, TABLE, "a plain list is whole objects");
            }
        }
    }
}

#[test]
fn a_watch_goes_on_from_a_version_and_a_stream_begins_with_all() {
    let shop = Listing::new(Kind::pods(), Some("shop"));
    assert_eq!(
        shop.watch("42", 321).path,
        "/api/v1/namespaces/shop/pods?watch=1&timeoutSeconds=321&resourceVersion=42&allowWatchBookmarks=true&includeObject=None"
    );
    assert_eq!(
        shop.stream(321).path,
        "/api/v1/namespaces/shop/pods?watch=1&timeoutSeconds=321&allowWatchBookmarks=true&sendInitialEvents=true\
         &resourceVersionMatch=NotOlderThan&includeObject=None"
    );
    let served: Vec<_> = (30..37).filter(|minor| serves_streams(*minor)).collect();
    assert_eq!(served, [32, 34, 35, 36]);
    let refused = |code| refuses_streams(&Status::of_answer(code, None, b""));
    assert!(
        refused(400)
            && refused(406)
            && refused(422)
            && !refused(410)
            && !refused(403)
            && !refused(500)
    );
}

fn page(names: &[&str], next: &str, version: &str, columns: bool) -> Vec<u8> {
    let cells: Vec<Value> = names.iter().map(|name| json!([name])).collect();
    let mut answer = table(if columns { definitions(&["Name"]) } else { Value::Null }, &cells);
    answer["metadata"] =
        json!({"resourceVersion": version, "continue": next, "remainingItemCount": 1});
    answer.to_string().into_bytes()
}

#[test]
fn pages_become_one_list() {
    let mut pages = Pages::new(Listing::new(Kind::pods(), Some("shop")));
    assert!(!pages.ask().path.contains("continue"));
    assert_eq!(pages.take(&page(&["a", "b"], "t1", "7", true)), Ok(None));
    assert!(pages.ask().path.contains("limit=500&continue=t1&"));
    assert_eq!(pages.take(&page(&[], "t2", "8", false)), Ok(None), "a page may be empty");
    let whole = pages.take(&page(&["c"], "", "9", false)).expect("a page").expect("the last");
    assert_eq!(ids(&whole), ["shop/a", "shop/b", "shop/c"]);
    assert_eq!(
        (whole.version.as_deref(), whole.next, whole.remaining, whole.columns.len()),
        (Some("7"), None, None, 1)
    );
}

#[test]
fn a_place_that_is_forgotten_begins_again_three_times() {
    let gone = Status::of_answer(410, None, b"");
    let mut pages = Pages::new(Listing::new(Kind::pods(), Some("shop")));
    assert!(!pages.refused(&gone), "nothing to begin again");
    for _ in 0..3 {
        pages.take(&page(&["old"], "t", "7", true)).expect("a page");
        assert!(!pages.refused(&Status::of_answer(403, None, b"")));
        assert!(pages.refused(&gone));
        assert!(!pages.ask().path.contains("continue"));
    }
    pages.take(&page(&["a"], "t", "7", true)).expect("a page");
    assert!(!pages.refused(&gone), "and no more");
    let whole = pages.take(&page(&["b"], "", "8", true)).expect("a page").expect("the last");
    assert_eq!(ids(&whole), ["shop/a", "shop/b"], "nothing of those before");
}

#[test]
fn pages_without_end_are_refused() {
    let mut pages = Pages::new(Listing::new(Kind::pods(), Some("shop")));
    let answer = page(&[], "again", "7", true);
    let taken = (0..).take_while(|_| pages.take(&answer) == Ok(None)).count();
    assert!(taken < 20_000, "{taken}");
}

// A list of several namespaces.

fn part(namespace: &str, names: &[&str], version: &str) -> Table {
    let rows: Vec<Value> = names.iter().map(|name| json!([name, "Running"])).collect();
    Table {
        version: Some(version.into()),
        ..read(&Kind::pods(), Some(namespace), &table(definitions(&["Name", "Status"]), &rows))
    }
}

fn columns() -> Arc<Columns> {
    part("shop", &[], "1").columns
}

fn put(namespace: &str, name: &str, version: &str) -> Event {
    Event {
        version: Some(version.into()),
        what: What::Modified(part(namespace, &[name], "").rows.remove(0)),
    }
}

fn gone(namespace: &str, name: &str, version: &str) -> Event {
    Event {
        version: Some(version.into()),
        what: What::Deleted(part(namespace, &[name], "").rows.remove(0)),
    }
}

fn bookmark(version: &str, ends_first_list: bool) -> Event {
    Event { version: Some(version.into()), what: What::Bookmark { ends_first_list } }
}

fn shown(list: &List) -> Option<Vec<String>> {
    Some(list.rows()?.iter().map(|row| row.id().to_string()).collect())
}

const PAYMENTS: usize = 0;
const SHOP: usize = 1;

fn two() -> List {
    let list = List::new(Kind::pods(), Scope::of(["shop", "payments"]));
    assert_eq!(list.parts().collect::<Vec<_>>(), [Some("payments"), Some("shop")]);
    list
}

fn some(ids: &[&str]) -> Option<Vec<String>> {
    Some(ids.iter().map(ToString::to_string).collect())
}

#[test]
fn several_namespaces_are_shown_once_each_was_heard() {
    let mut list = two();
    list.list(SHOP, part("shop", &["web-1"], "5"), NOW);
    list.take(SHOP, vec![put("shop", "api-1", "6"), bookmark("7", false)], &columns(), NOW)
        .expect("changes");
    assert_eq!((shown(&list), list.version(SHOP), list.version(PAYMENTS)), (None, Some("7"), None));
    list.list(PAYMENTS, part("payments", &["web-1"], "9"), NOW);
    assert_eq!(shown(&list), some(&["payments/web-1", "shop/api-1", "shop/web-1"]));
    list.take(SHOP, vec![gone("shop", "api-1", "8")], &columns(), NOW).expect("a change");
    // Listed again: only that namespace, whatever its rows say of another.
    let mut again = part("payments", &["db-0"], "12");
    again.rows.extend(part("shop", &["stray"], "").rows);
    list.list(PAYMENTS, again, NOW);
    list.take(PAYMENTS, vec![put("shop", "stray", "13")], &columns(), NOW).expect("a change");
    assert_eq!(shown(&list), some(&["payments/db-0", "shop/web-1"]));
    assert_eq!((list.version(PAYMENTS), list.version(SHOP)), (Some("13"), Some("8")));
}

#[test]
fn one_that_waits_keeps_its_rows_and_hides_no_other() {
    let busy = Status::of_answer(503, None, b"the server is busy");
    let mut list = two();
    list.wait(PAYMENTS, busy.clone());
    assert_eq!((shown(&list), list.busy()), (None, Some(&busy)), "nothing listed yet");
    list.list(SHOP, part("shop", &["web-1"], "5"), NOW);
    assert_eq!((shown(&list), list.busy()), (some(&["shop/web-1"]), Some(&busy)));
    list.take(SHOP, vec![put("shop", "api-1", "6")], &columns(), NOW).expect("a change");
    assert_eq!(list.busy(), Some(&busy), "not all current still");
    list.list(PAYMENTS, part("payments", &["web-1"], "9"), NOW);
    assert_eq!((shown(&list).map(|ids| ids.len()), list.busy()), (Some(3), None));
    list.wait(SHOP, busy);
    list.take(SHOP, vec![bookmark("10", false)], &columns(), NOW).expect("a bookmark");
    assert_eq!(
        (shown(&list).map(|ids| ids.len()), list.busy()),
        (Some(3), None),
        "its next word says it is back"
    );
}

#[test]
fn one_that_refuses_is_left_out_and_said() {
    let forbidden = Status::of_answer(403, None, b"pods is forbidden");
    let mut list = two();
    list.list(SHOP, part("shop", &["web-1"], "5"), NOW);
    list.refuse(PAYMENTS, forbidden.clone());
    assert_eq!((shown(&list), list.is_refused()), (some(&["shop/web-1"]), false));
    assert_eq!(list.refused().collect::<Vec<_>>(), [(Some("payments"), &forbidden)]);
    // Later, too: what it had is no longer to be seen.
    list.refuse(SHOP, forbidden.clone());
    assert_eq!((shown(&list), list.is_refused()), (some(&[]), true));
    list.list(PAYMENTS, part("payments", &["web-1"], "9"), NOW);
    assert_eq!((shown(&list), list.is_refused()), (some(&["payments/web-1"]), false));

    let mut none = two();
    none.refuse(PAYMENTS, forbidden.clone());
    none.refuse(SHOP, forbidden);
    assert!(none.rows().is_none() && none.is_refused());
}

#[test]
fn a_list_may_come_as_events() {
    let mut list = two();
    list.list(PAYMENTS, part("payments", &["web-1"], "9"), NOW);
    list.begin(SHOP);
    let early = vec![
        put("shop", "a", "1"),
        put("shop", "b", "2"),
        bookmark("3", false),
        gone("shop", "a", "4"),
    ];
    list.take(SHOP, early, &columns(), NOW).expect("events");
    assert_eq!((shown(&list), list.version(SHOP)), (None, None), "not all of it yet");
    list.take(
        SHOP,
        vec![put("shop", "c", "5"), bookmark("6", true), gone("shop", "c", "7")],
        &columns(),
        NOW,
    )
    .expect("events");
    assert_eq!(
        (shown(&list), list.version(SHOP)),
        (some(&["payments/web-1", "shop/b"]), Some("7"))
    );

    // Again after its version was lost: what isn't named is gone at the end.
    list.forget(SHOP);
    assert_eq!(list.version(SHOP), None);
    list.begin(SHOP);
    list.take(SHOP, vec![put("shop", "d", "8")], &columns(), NOW).expect("events");
    assert_eq!(shown(&list), some(&["payments/web-1", "shop/b", "shop/d"]));
    list.take(SHOP, vec![bookmark("9", true)], &columns(), NOW).expect("events");
    assert_eq!(shown(&list), some(&["payments/web-1", "shop/d"]));

    // Once more, all of it in one piece: it is the same row, not another.
    let mut view = View::default();
    view.refresh(list.rows().expect("shown"), NOW);
    list.begin(SHOP);
    list.take(SHOP, vec![put("shop", "d", "9"), bookmark("9", true)], &columns(), NOW)
        .expect("events");
    assert_eq!(view.refresh(list.rows().expect("shown"), NOW), Drawn::Same);

    // Ended half way: what came is taken, and there is nothing to go on from.
    list.begin(SHOP);
    let expired = Status::of_answer(410, None, b"");
    let failed = Event { version: None, what: What::Failed(expired.clone()) };
    assert_eq!(
        list.take(
            SHOP,
            vec![put("shop", "e", "10"), failed, put("shop", "f", "11")],
            &columns(),
            NOW
        ),
        Err(expired)
    );
    assert_eq!(
        (shown(&list), list.version(SHOP)),
        (some(&["payments/web-1", "shop/d", "shop/e"]), None)
    );
    list.list(SHOP, part("shop", &["e"], "12"), NOW);
    assert_eq!(
        (shown(&list), list.version(SHOP)),
        (some(&["payments/web-1", "shop/e"]), Some("12"))
    );
}

#[test]
fn past_ten_the_whole_cluster_is_kept_to_them() {
    let names: Vec<String> = (0..11).map(|at| format!("n{at}")).collect();
    let mut list = List::new(Kind::pods(), Scope::of(&names));
    assert_eq!(list.parts().collect::<Vec<_>>(), [None]);
    let mut all = part("n1", &["a"], "4");
    all.rows.extend(part("default", &["b"], "").rows);
    list.list(0, all, NOW);
    list.take(
        0,
        vec![put("default", "x", "5"), put("n2", "y", "6"), put("default", "z", "7")],
        &columns(),
        NOW,
    )
    .expect("events");
    assert_eq!((shown(&list), list.version(0)), (some(&["n1/a", "n2/y"]), Some("7")));
}

#[test]
fn a_list_without_a_version_is_not_watched() {
    let mut list =
        List::within(Kind::pods(), Scope::of(["shop"]), Limits { rows: 1, bytes: 1_000 });
    list.list(0, part("shop", &["a", "b"], ""), NOW);
    assert_eq!((shown(&list), list.version(0)), (some(&["shop/a"]), None));
    assert!(list.rows().expect("shown").is_cut() && !list.columns().is_empty());
}
