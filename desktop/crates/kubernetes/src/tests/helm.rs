//! Helm's releases, from their records' labels.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use overterm_kube_fake::Reply;
use serde_json::{Value, json};

use super::metrics::stamp;
use super::*;
use crate::helm::Part;
use crate::helm::record::Came;
use crate::page::Shows;

pub fn releases(fake: &Fake) {
    let ago = |minutes: i64| (clusters::wall() / 1_000 - minutes * 60).to_string();
    let record = |release: &str, revision: u32, status: &str, minutes| {
        json!({ "metadata": { "name": format!("sh.helm.release.v1.{release}.v{revision}"),
            "namespace": "shop", "creationTimestamp": stamp(0),
            "labels": { "name": release, "owner": "helm", "status": status,
                "version": revision.to_string(), "modifiedAt": ago(minutes) } },
            "data": { "release": "hunter22" } })
    };
    let secrets = [
        record("till", 1, "superseded", 90),
        record("till", 2, "failed", 30),
        record("cart", 7, "deployed", 600),
        record("cart", 6, "superseded", 4_000),
        record("mail", 3, "pending-upgrade", 2),
    ];
    let list = |items| Reply::json(200, json!({ "metadata": {}, "items": items }).to_string());
    fake.says("/api/v1/namespaces/shop/secrets", Some(list(json!(secrets))));
    let old = [record("desk", 1, "deployed", 90_000)];
    fake.says("/api/v1/namespaces/shop/configmaps?labelSelector=owner", Some(list(json!(old))));
}

/// Every record of a release has this in its path.
const RECORD: &str = "/secrets/sh.helm.release.v1.";

/// Two revisions of `till`, and what is in them.
pub fn records(fake: &Fake) {
    for (revision, replicas, password) in [(1, 2, "hunter22"), (2, 3, "ghp_fake")] {
        let manifest = format!(
            "---\n# Source: till/templates/till.yaml\napiVersion: apps/v1\nkind: Deployment\n\
             metadata:\n  name: till\nspec:\n  replicas: {replicas}\n---\napiVersion: v1\n\
             kind: Secret\nmetadata:\n  name: till\nstringData:\n  pin: {password}\n"
        );
        let release = json!({ "name": "till", "version": revision,
            "info": { "description": "Upgrade complete",
                "notes": format!("Open https://shop:{password}@shop.acme.example") },
            "chart": { "metadata": { "name": "till", "version": "1.2.3", "appVersion": "4.5" },
                "values": { "replicas": 1, "level": "debug" } },
            "config": { "replicas": replicas, "database": { "password": password } },
            "manifest": manifest });
        let kept = STANDARD.encode(STANDARD.encode(release.to_string()));
        let secret = json!({ "kind": "Secret", "data": { "release": kept } });
        let path = format!("/api/v1/namespaces/shop{RECORD}till.v{revision}");
        fake.says(&path, Some(Reply::json(200, secret.to_string())));
    }
}

/// With the releases listed and `till` opened.
pub fn till(cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::shown(cx);
    releases(&stage.fake);
    records(&stage.fake);
    stage.keys("8");
    stage.until("they are read", |it| names(it).is_some());
    stage.press("release shop/till");
    stage
}

/// What is there of the record: its revision and all that may be shown of it, or why there
/// is none.
pub fn record(page: &Page) -> Option<Result<(u32, String), String>> {
    let reading = page.looks.as_ref()?.helm.reading.as_ref()?;
    match &reading.came {
        Came::Reads => None,
        Came::Here(it) => {
            let all = [&it.values, &it.all_values, &it.manifest, &it.notes].map(|it| &**it);
            Some(Ok((reading.revision, all.join("\n"))))
        }
        Came::Failed(why) => Some(Err(why.clone())),
        Came::Hidden => Some(Err("hidden".into())),
    }
}

fn names(stage: &mut Stage) -> Option<Vec<String>> {
    stage.update(|it, _, _| {
        let found = it.looks.as_ref()?.helm.found.as_ref()?;
        Some(found.releases.iter().map(|it| it.latest().release.clone()).collect())
    })
}

fn opened(stage: &mut Stage) -> Option<(String, Vec<u32>)> {
    stage.update(|it, _, _| {
        let release = it.looks.as_ref()?.helm.opened()?;
        let revisions = release.history.iter().map(|it| it.revision).collect();
        Some((release.latest().release.clone(), revisions))
    })
}

#[gpui::test]
fn releases_are_listed_with_their_revisions(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    releases(&stage.fake);
    stage.keys("8");
    stage.until("they are read", |it| names(it).is_some());
    assert_eq!(names(&mut stage).unwrap(), ["cart", "desk", "mail", "till"]);
    assert_eq!(stage.asked("owner%3Dhelm"), 2, "Secrets and ConfigMaps, each once");

    stage.keys("down down enter");
    assert_eq!(opened(&mut stage), Some(("desk".into(), vec![1])));
    stage.press("release shop/till");
    assert_eq!(opened(&mut stage), Some(("till".into(), vec![2, 1])));
    let line = stage.update(|it, _, _| it.as_helm()).unwrap();
    assert_eq!(line, "helm history till --kube-context fake-dev -n shop");
    stage.keys("escape");
    assert_eq!(opened(&mut stage), None);
    let line = stage.update(|it, _, _| it.as_helm()).unwrap();
    assert_eq!(line, "helm list --kube-context fake-dev -n shop");

    // No record itself was asked for, nor would its values have been kept.
    assert_eq!(stage.asked(RECORD), 0);
    let kept = stage.update(|it, _, _| format!("{:?}", it.looks.as_ref().unwrap().helm.found));
    assert!(!kept.contains("hunter22"));

    // Asked again only by hand; and a list of a kind takes its place.
    stage.keys("2");
    stage.until("the pods", |it| !it.names().is_empty());
    stage.keys("8");
    assert_eq!(stage.asked("owner%3Dhelm"), 2);
    stage.update(|it, _, cx| it.try_again(cx));
    stage.until("read again", |it| it.asked("owner%3Dhelm") == 4);
    assert!(names(&mut stage).is_some(), "the last ones stand until then");
}

#[gpui::test]
fn who_may_not_list_secrets_gets_helms_own_line(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let refused = json!({ "kind": "Status", "code": 403, "reason": "Forbidden" }).to_string();
    let path = "/api/v1/namespaces/shop/secrets";
    stage.fake.says(path, Some(Reply::json(403, refused)));
    let none = json!({ "metadata": {}, "items": [] }).to_string();
    let path = "/api/v1/namespaces/shop/configmaps?labelSelector=owner";
    stage.fake.says(path, Some(Reply::json(200, none)));
    stage.update(|it, _, cx| it.show_section(crate::catalog::Section::Helm, cx));
    stage.until("it is refused", |it| names(it).is_some());
    let refused = stage.update(|it, _, _| {
        assert_eq!(it.shows, Shows::Helm);
        it.looks.as_ref().unwrap().helm.found.as_ref().unwrap().refused.clone()
    });
    assert!(refused.unwrap().contains("can't list Secrets in shop"));
    assert!(stage.cx.debug_bounds("helm refused").is_some());
}

#[gpui::test]
fn a_record_is_read_by_a_press_and_shown_masked(cx: &mut TestAppContext) {
    let mut stage = till(cx);
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert_eq!(stage.asked(RECORD), 0, "a release that is open says only what its labels say");

    stage.press("tab Values");
    stage.until("it is read", |it| it.update(|it, _, _| record(it).is_some()));
    let (revision, all) = stage.update(|it, _, _| record(it)).unwrap().unwrap();
    assert_eq!(revision, 2);
    assert!(all.contains("replicas: 3") && all.contains("level: debug"), "{all}");
    assert!(all.contains("••••••") && !all.contains("ghp_fake"), "{all}");
    for part in ["tab Manifest", "tab Notes", "tab History", "tab Values"] {
        stage.press(part);
    }
    assert_eq!(stage.asked(RECORD), 1, "one record for all its parts");
    assert_eq!(stage.asked("till.v2"), 1);
    // Its chart is known from now on; the list still asks for none.
    let chart = stage.update(|it, _, _| {
        let helm = &it.looks.as_ref().unwrap().helm;
        helm.chart(helm.chosen.as_ref().unwrap(), 2).map(ToString::to_string)
    });
    assert_eq!(chart.as_deref(), Some("till-1.2.3"));

    // Another revision is one more press.
    stage.press("tab History");
    stage.press("revision 1");
    assert_eq!(stage.asked(RECORD), 1);
    stage.press("tab Values");
    stage.until("the other", |it| it.update(|it, _, _| matches!(record(it), Some(Ok((1, _))))));
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn a_record_is_let_go_of_when_nobody_looks(cx: &mut TestAppContext) {
    let mut stage = till(cx);
    let read = |stage: &mut Stage| {
        stage.press("tab Values");
        stage.until("it is read", |it| it.update(|it, _, _| matches!(record(it), Some(Ok(_)))));
    };
    let here = |stage: &mut Stage| stage.update(|it, _, _| record(it));
    read(&mut stage);
    stage.toggle();
    stage.toggle();
    assert_eq!(here(&mut stage), Some(Err("hidden".into())));
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert_eq!(stage.asked(RECORD), 1, "it doesn't come back by itself");
    stage.press("Read Again");
    stage.until("again", |it| it.update(|it, _, _| matches!(record(it), Some(Ok(_)))));

    // Another section, another release, and Escape.
    stage.keys("2");
    assert_eq!(here(&mut stage), Some(Err("hidden".into())));
    stage.keys("8");
    read(&mut stage);
    stage.press("release shop/cart");
    assert_eq!(here(&mut stage), None);
    let part = |it: &mut Stage| it.update(|it, _, _| it.looks.as_ref().unwrap().helm.part);
    assert_eq!(part(&mut stage), Part::History);
    stage.press("release shop/till");
    read(&mut stage);
    stage.keys("escape");
    assert_eq!(here(&mut stage), None);
}

#[gpui::test]
fn two_revisions_are_compared_by_their_records(cx: &mut TestAppContext) {
    let mut stage = till(cx);
    let of = |it: &mut Stage| it.update(|it, _, _| super::compare::compared(it));
    stage.press("compare revision 2");
    stage.until("compared", |it| of(it).is_some());
    let (title, lines) = of(&mut stage).unwrap();
    assert_eq!(title, "Helm till: revision 1 → 2");
    let lines = lines.unwrap().join("\n");
    assert!(lines.contains("replicas: 2") && lines.contains("replicas: 3"), "{lines}");
    assert!(lines.contains("password: •••••• (before)"), "{lines}");
    assert!(!lines.contains("hunter22") && !lines.contains("ghp_fake"), "{lines}");
    assert_eq!(stage.asked(RECORD), 2);
    stage.keys("escape");
    // One that isn't picked, against the one that is.
    stage.press("compare revision 1");
    stage.until("compared", |it| of(it).is_some());
    assert_eq!(of(&mut stage).unwrap().0, title);
}

#[gpui::test]
fn on_production_the_person_is_asked_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    releases(&stage.fake);
    records(&stage.fake);
    stage.toggle();
    stage.until("it is there", |it| it.names().len() == 2);
    stage.update(|it, _, cx| {
        it.pick_context("fake-prod", cx);
        it.show_namespaces(Scope::of(["shop"]), cx);
    });
    stage.until("another cluster", |it| it.names().len() == 2);
    stage.keys("8");
    stage.until("they are read", |it| names(it).is_some());
    stage.press("release shop/till");
    let asks = |it: &mut Stage| {
        let window = it.window;
        window.update(&mut it.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    };
    stage.press("tab Values");
    assert_eq!(asks(&mut stage).unwrap().title, "Read a release on fake-prod?");
    stage.keys("escape");
    assert_eq!((stage.asked(RECORD), asks(&mut stage)), (0, None));
    assert_eq!(stage.update(|it, _, _| it.looks.as_ref().unwrap().helm.part), Part::History);

    stage.press("tab Manifest");
    assert!(asks(&mut stage).is_some());
    stage.keys("enter");
    stage.until("it is read", |it| it.update(|it, _, _| record(it).is_some()));
    stage.press("tab History");
    stage.press("compare revision 2");
    assert!(asks(&mut stage).is_none(), "asked once");
    stage.until("both", |it| it.asked(RECORD) == 3);
}

#[gpui::test]
fn why_a_record_isnt_there_is_said(cx: &mut TestAppContext) {
    let mut stage = till(cx);
    let path = format!("/api/v1/namespaces/shop{RECORD}till.v2");
    for (code, body, says) in [
        (403, json!({ "kind": "Status", "code": 403, "message": "not for you" }), "not for you"),
        (404, json!({ "kind": "Status", "code": 404 }), "Revision 2 isn't there any more."),
        (200, json!({ "kind": "Secret", "data": { "release": "hunter22" } }), "Helm's encoding"),
    ] as [(u16, Value, &str); 3]
    {
        stage.fake.says(&path, Some(Reply::json(code, body.to_string())));
        stage.press("tab History");
        stage.press("tab Values");
        stage.until("it says why", |it| {
            it.update(|it, _, _| matches!(record(it), Some(Err(why)) if why.contains(says)))
        });
        assert!(!stage.update(|it, _, _| record(it)).unwrap().unwrap_err().contains("hunter22"));
    }
}
