//! What a cluster tells of an object: what happened to it, for about an hour.

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::manifest;
use serde_json::Value;

use crate::JSON;
use crate::object::{each, text, time, whole};

/// As `kubectl describe` lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub is_warning: bool,
    pub reason: String,
    pub message: String,
    pub count: i64,
    /// Milliseconds since 1970.
    pub first: Option<i64>,
    pub last: Option<i64>,
    /// Who says it: a component, and the machine it runs on.
    pub by: String,
    /// What it is about: `Pod`, and its name.
    pub kind: String,
    pub name: String,
    /// Its `apiVersion`.
    pub version: String,
}

impl Event {
    pub fn at(&self) -> Option<i64> {
        self.last.or(self.first)
    }

    fn of(item: &Value) -> Self {
        let (series, source) = (&item["series"], &item["source"]);
        let first = time(&item["firstTimestamp"])
            .or_else(|| time(&item["eventTime"]))
            .or_else(|| time(&item["metadata"]["creationTimestamp"]));
        let last = time(&item["lastTimestamp"])
            .or_else(|| time(&series["lastObservedTime"]))
            .or_else(|| time(&item["eventTime"]))
            .or(first);
        let component = text(&source["component"]).or_else(|| text(&item["reportingComponent"]));
        let host = text(&source["host"]).or_else(|| text(&item["reportingInstance"]));
        let by: Vec<_> = [component, host].into_iter().flatten().collect();
        let owned = |value: &Value| value.as_str().unwrap_or("").to_owned();
        let about = &item["involvedObject"];
        let id = &item["metadata"];
        Self {
            id: text(&id["uid"]).or_else(|| text(&id["name"])).unwrap_or("").to_owned(),
            is_warning: item["type"] == "Warning",
            reason: owned(&item["reason"]),
            // Flux says in one what it couldn't apply, a whole Secret.
            message: manifest::without(item["message"].as_str().unwrap_or("")).trim().to_owned(),
            count: whole(&item["count"]).or_else(|| whole(&series["count"])).unwrap_or(1).max(1),
            first,
            last,
            by: by.join(", "),
            kind: owned(&about["kind"]),
            name: owned(&about["name"]),
            version: owned(&about["apiVersion"]),
        }
    }
}

/// As many as are asked for at once.
pub const MOST: usize = 500;

fn ask(namespace: Option<&str>, fields: &str) -> Ask {
    let of = namespace.map(|it| format!("/namespaces/{}", escaped(it))).unwrap_or_default();
    let path = format!("/api/v1{of}/events?limit={MOST}&fieldSelector={}", escaped(fields));
    Ask { path, accept: JSON }
}

/// The events about one object. Without its uid, those of others that had its name too.
pub fn about(kind: &str, name: &str, namespace: Option<&str>, uid: Option<&str>) -> Ask {
    let mut fields = format!("involvedObject.name={name}");
    for (field, value) in [("namespace", namespace), ("kind", Some(kind)), ("uid", uid)] {
        if let Some(value) = value {
            fields = format!("{fields},involvedObject.{field}={value}");
        }
    }
    ask(namespace, &fields)
}

/// The warnings in a namespace about any object of `kind`.
pub fn warnings(kind: &str, namespace: &str) -> Ask {
    ask(Some(namespace), &format!("type=Warning,involvedObject.kind={kind}"))
}

/// The newest first; and whether there are more. `None` of what is no list.
pub fn read(answer: &[u8]) -> Option<(Vec<Event>, bool)> {
    let list: Value = serde_json::from_slice(answer).ok().filter(Value::is_object)?;
    let mut events: Vec<_> = each(&list["items"]).take(MOST).map(Event::of).collect();
    sort(&mut events);
    Some((events, text(&list["metadata"]["continue"]).is_some()))
}

pub(crate) fn sort(events: &mut [Event]) {
    events.sort_by_key(|it| std::cmp::Reverse(it.at()));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_newest_first_and_no_manifest_in_a_message() {
        let list = json!({ "metadata": { "continue": "more" }, "items": [
            { "metadata": { "uid": "1" }, "type": "Normal", "reason": "Pulled", "message": " Pulled ",
              "firstTimestamp": "2026-01-01T00:00:00Z", "source": { "component": "kubelet", "host": "a" } },
            { "metadata": { "uid": "2" }, "type": "Warning", "reason": "Failed",
              "message": "couldn't apply apiVersion: v1\nkind: Secret\ndata:\n  password: aHVudGVyMjI=",
              "eventTime": "2026-01-01T01:00:00.5Z", "series": { "count": 3 } },
        ]});
        let (events, is_more) = read(list.to_string().as_bytes()).unwrap();
        assert!(is_more);
        assert_eq!(events.iter().map(|it| &*it.id).collect::<Vec<_>>(), ["2", "1"]);
        assert!(!events[0].message.contains("aHVud"), "{}", events[0].message);
        assert_eq!((events[0].count, events[0].is_warning), (3, true));
        assert_eq!((&*events[1].by, &*events[1].message), ("kubelet, a", "Pulled"));
        assert_eq!(read(b"no"), None);
    }

    #[test]
    fn asked_for_as_kubectl_does() {
        let ask = about("Pod", "web", Some("shop"), Some("u1"));
        let fields = "involvedObject.name%3Dweb%2CinvolvedObject.namespace%3Dshop%2C\
                      involvedObject.kind%3DPod%2CinvolvedObject.uid%3Du1";
        let path = format!("/api/v1/namespaces/shop/events?limit=500&fieldSelector={fields}");
        assert_eq!(ask.path, path);
        assert!(about("Node", "a", None, None).path.starts_with("/api/v1/events?"));
    }
}
