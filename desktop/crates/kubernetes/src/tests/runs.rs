//! A CronJob's runs beside the list.

use overterm_kube_detail::object::Link;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::{Group, resource, version};
use serde_json::{Value, json};

use super::metrics::stamp;
use super::*;

const JOBS: &str = "/apis/batch/v1/namespaces/shop/jobs";

/// One that failed twice, after it went well, and runs now.
pub fn runs(fake: &Fake) -> Link {
    let mut api = shop();
    let batch = vec![resource("cronjobs", "CronJob", &["cj"]), resource("jobs", "Job", &["job"])];
    api.groups.retain(|it| it.name != "batch");
    api.groups.push(Group { name: "batch", versions: vec![version("v1", batch)] });
    fake.serves(api);
    let cron = json!({ "apiVersion": "batch/v1", "kind": "CronJob",
        "metadata": { "name": "bill", "namespace": "shop", "uid": "c", "resourceVersion": "3" },
        "spec": { "schedule": "0 4 * * *", "timeZone": "Europe/Berlin" } });
    let now = clusters::wall() / 1_000;
    let job = |name: &str, hours: i64, end: Option<&str>| {
        let began = now - hours * 3_600 - 40;
        let mut status = json!({ "startTime": stamp(began), "active": 1 });
        if let Some(end) = end {
            status = json!({ "startTime": stamp(began), "failed": 1, "conditions": [
                { "type": end, "status": "True", "reason": "BackoffLimitExceeded",
                    "lastTransitionTime": stamp(began + 42) }] });
        }
        if end == Some("Complete") {
            status["failed"] = Value::Null;
            status["succeeded"] = 1.into();
            status["completionTime"] = stamp(began + 42).into();
        }
        json!({ "metadata": { "name": name, "namespace": "shop", "uid": name,
            "creationTimestamp": stamp(began), "ownerReferences": [{ "uid": "c" }] },
            "status": status })
    };
    let failed = Some("Failed");
    let jobs = [
        job("bill-4", 0, None),
        job("bill-3", 24, failed),
        job("bill-2", 48, failed),
        job("bill-1", 72, Some("Complete")),
    ];
    let one = "/apis/batch/v1/namespaces/shop/cronjobs/bill";
    fake.says(one, Some(Reply::json(200, cron.to_string())));
    fake.says(&format!("{JOBS}?"), Some(Reply::json(200, json!({ "items": jobs }).to_string())));
    Link::new("batch/v1", "CronJob", Some("shop"), "bill")
}

#[gpui::test]
fn a_run_leads_to_its_logs(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    let cron = runs(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.update(|it, window, cx| {
        it.tab = Tab::Runs;
        it.follow_link(&cron, cx);
        window.focus(&it.focus, cx);
    });
    stage.until("the runs", |it| it.cx.debug_bounds("run bill-1").is_some());
    let on = |it: &mut Stage| it.update(|it, _, _| it.opened_detail().unwrap().run.clone());
    assert_eq!(on(&mut stage), None);
    stage.keys("tab");
    assert_eq!(on(&mut stage).as_deref(), Some("bill-4"));
    stage.keys("down down down down up");
    assert_eq!(on(&mut stage).as_deref(), Some("bill-2"));
    stage.keys("escape");
    assert_eq!((on(&mut stage), stage.opened().as_deref()), (None, Some("bill")));
    stage.keys("tab down enter");
    let shows = |it: &mut Stage| {
        it.update(|it, _, _| (it.opened_detail().unwrap().place.name.clone(), it.tab))
    };
    assert_eq!(shows(&mut stage), ("bill-3".into(), Tab::Logs));
    stage.types("[");
    assert_eq!(shows(&mut stage).0, "bill");
}
