//! Helm's releases, from their records' labels.

use overterm_kube_fake::Reply;
use serde_json::json;

use super::metrics::stamp;
use super::*;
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
    let whole = |it: &String| it.contains("/secrets") && !it.contains("owner%3Dhelm");
    assert!(!stage.fake.asked().iter().any(whole));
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
