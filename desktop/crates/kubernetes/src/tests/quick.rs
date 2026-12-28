//! Space's card over the list.

use overterm_kube_detail::quick::Part;
use overterm_kube_fake::Reply;
use serde_json::json;

use super::metrics::stamp;
use super::*;

const HERE: &str = "/api/v1/namespaces/shop";

/// `desk-2b1`, which falls over again and again.
pub fn falls(fake: &Fake) {
    let status = json!({ "phase": "Running", "containerStatuses": [{ "name": "desk",
        "ready": false, "restartCount": 14,
        "state": { "waiting": { "reason": "CrashLoopBackOff",
            "message": "back-off 5m0s restarting failed container" } },
        "lastState": { "terminated": { "reason": "OOMKilled", "exitCode": 137 } } }] });
    let pod = json!({ "kind": "Pod", "metadata": { "name": "desk-2b1", "namespace": "shop" },
        "status": status });
    let log = "2026-01-01T00:00:01Z desk opens\n2026-01-01T00:00:02Z reads 40000 orders\n\
               2026-01-01T00:00:09Z ERROR no memory for the last 2000\n";
    let events = json!({ "items": [{ "metadata": { "uid": "e" }, "type": "Warning",
        "reason": "BackOff", "message": "Back-off restarting failed container", "count": 31,
        "lastTimestamp": stamp(clusters::wall() / 1_000 - 90) }] });
    fake.says(&format!("{HERE}/events"), Some(Reply::json(200, events.to_string())));
    fake.says(&format!("{HERE}/pods/desk-2b1"), Some(Reply::json(200, pod.to_string())));
    fake.says(&format!("{HERE}/pods/desk-2b1/log"), Some(Reply::json(200, log.to_string())));
}

/// Of whom the card is, and whether all of it was read.
pub fn card(page: &Page) -> Option<(String, bool)> {
    let Some(Over::Quick(card)) = &page.over else { return None };
    Some(card.quick.read(|it| {
        let is_read = it.events != Part::Reading && it.log != Part::Reading;
        (it.place.name.clone(), is_read)
    }))
}

#[gpui::test]
fn it_goes_along_with_the_arrows_and_any_other_key_closes_it(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    falls(&stage.fake);
    let of = |it: &mut Stage| it.update(|it, _, _| card(it));
    stage.keys("down space");
    assert_eq!(of(&mut stage).unwrap().0, "cart-7f9");
    stage.keys("down");
    stage.until("the card is of the next", |it| of(it) == Some(("desk-2b1".into(), true)));
    stage.until("and drawn", |it| it.cx.debug_bounds("quick").is_some());
    let asked = stage.fake.asked();
    let of_desk: Vec<_> = asked.iter().filter(|it| it.contains("desk-2b1")).collect();
    assert_eq!(of_desk.len(), 3, "its object, its events and its log, each once: {of_desk:?}");
    assert!(asked.iter().all(|it| !it.contains("desk-2b1/log") || !it.contains("follow")));

    stage.keys("space");
    assert_eq!((of(&mut stage), stage.opened()), (None, None));
    stage.keys("space");
    assert!(of(&mut stage).is_some());
    stage.keys("enter");
    assert_eq!((of(&mut stage), stage.opened().as_deref()), (None, Some("desk-2b1")));
}
