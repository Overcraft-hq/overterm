//! What happened to an object, as the cluster tells of it for an hour: a pod that found no
//! place, an image that nobody has.

use std::cmp::Reverse;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::table::Malformed;

use crate::app::MemberKey;
use crate::ladder::age;
use crate::message;
use crate::object::read;
use crate::read::{Field, Message, Moment, entries, records};
use crate::tracking::is_name;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub is_warning: bool,
    pub reason: String,
    pub message: String,
    pub count: i64,
    /// When it was last so.
    pub at: Option<i64>,
    /// Who says it.
    pub by: Option<String>,
}

/// How many are asked for, and how many said.
const ASKED: usize = 200;
const SAID: usize = 15;

records! {
    List {
        items: Items = "items",
    }

    Item {
        metadata: Metadata = "metadata",
        kind: String = "type",
        reason: String = "reason",
        message: Message = "message",
        count: i64 = "count",
        series: Series = "series",
        first: Moment = "firstTimestamp",
        last: Moment = "lastTimestamp",
        at: Moment = "eventTime",
        source: Source = "source",
        reporter: String = "reportingComponent",
    }

    Metadata {
        created: Moment = "creationTimestamp",
    }

    Series {
        count: i64 = "count",
        last: Moment = "lastObservedTime",
    }

    Source {
        component: String = "component",
    }
}

#[derive(Debug, Default)]
pub(crate) struct Items(Vec<Event>);

impl Field for Items {
    fn read<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut events = Vec::new();
        let read = entries(value, |item: Option<Item>| {
            let event = item.map(Event::of).filter(|event| {
                events.len() < ASKED && !(event.reason.is_empty() && event.message.is_empty())
            });
            events.extend(event);
        })?;
        Ok(read.map(|()| Self(events)))
    }
}

/// Asks for the events of `object`. `None` for a name that is none.
pub fn ask(object: &MemberKey) -> Option<Ask> {
    let namespace = object.namespace.as_deref().filter(|name| is_name(name))?;
    let name = Some(&*object.name).filter(|name| is_name(name))?;
    let about = format!(
        "involvedObject.name={name},involvedObject.namespace={namespace},involvedObject.kind={}",
        object.kind.name()
    );
    let path = format!(
        "/api/v1/namespaces/{}/events?limit={ASKED}&fieldSelector={}",
        escaped(namespace),
        escaped(&about)
    );
    Some(Ask { path, accept: "application/json" })
}

impl Event {
    /// Reads the answer, the newest first.
    pub fn read(answer: &[u8]) -> Result<Vec<Self>, Malformed> {
        let list = read::<List>(answer)?.unwrap_or_default();
        let mut events = list.items.unwrap_or_default().0;
        events.sort_by_key(|event| Reverse(event.at));
        Ok(events)
    }

    fn of(item: Item) -> Self {
        let at = |moment: Option<Moment>| moment.map(|Moment(at)| at);
        let series = item.series.unwrap_or_default();
        let first = at(item.first).or(at(item.metadata.and_then(|it| it.created)));
        let last = at(item.last).or(at(series.last)).or(at(item.at)).or(first);
        Self {
            is_warning: item.kind.as_deref() == Some("Warning"),
            reason: item.reason.unwrap_or_default(),
            message: item.message.map(|message| message::line(&message.0)).unwrap_or_default(),
            count: item.count.or(series.count).unwrap_or(1).max(1),
            at: last,
            by: item.source.and_then(|source| source.component).or(item.reporter),
        }
    }

    /// `Warning FailedScheduling ×14 (2m ago) [default-scheduler]: 0/3 nodes are available`.
    pub fn said(&self, now: i64) -> String {
        let mut said = String::from(if self.is_warning { "Warning " } else { "Normal " });
        said += &self.reason;
        if self.count > 1 {
            said += &format!(" ×{}", self.count);
        }
        said.extend(self.at.map(|at| format!(" ({} ago)", age(now, at))));
        said.extend(self.by.as_ref().map(|by| format!(" [{by}]")));
        if self.message.is_empty() { said } else { said + ": " + &self.message }
    }
}

/// Those of `object`, a line each; `None` where there are none.
pub(crate) fn said(events: &[Event], object: &MemberKey, now: i64) -> Option<String> {
    if events.is_empty() {
        return None;
    }
    let mut lines = vec![format!("Events of {}, newest first:", object.said(true))];
    lines.extend(events.iter().take(SAID).map(|event| event.said(now)));
    if events.len() > SAID {
        lines.push(format!("… {} older left out", events.len() - SAID));
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::health::Kind;

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<String> =
            KEYS.iter().map(|(record, keys)| format!("{record}: {}", keys.join(" "))).collect();
        assert_eq!(
            read,
            [
                "List: items",
                "Item: metadata type reason message count series firstTimestamp lastTimestamp \
                 eventTime source reportingComponent",
                "Metadata: creationTimestamp",
                "Series: count lastObservedTime",
                "Source: component",
            ]
        );
    }

    fn key(kind: Kind, namespace: Option<&str>, name: &str) -> MemberKey {
        MemberKey { kind, namespace: namespace.map(Into::into), name: name.into() }
    }

    #[test]
    fn those_of_one_object_are_asked_for() {
        let ask = ask(&key(Kind::Deployment, Some("shop"), "api")).unwrap();
        let about = "involvedObject.name%3Dapi%2CinvolvedObject.namespace%3Dshop%2C\
                     involvedObject.kind%3DDeployment";
        let path = "/api/v1/namespaces/shop/events?limit=200&fieldSelector=";
        assert_eq!(ask.path, format!("{path}{about}"));
        // No other selector is made of a name.
        for (namespace, name) in [(None, "api"), (Some("shop"), "a,type!=x"), (Some("../x"), "api")]
        {
            assert_eq!(super::ask(&key(Kind::Deployment, namespace, name)), None);
        }
    }

    #[test]
    fn the_newest_is_first_and_says_no_secret() {
        let answer = json!({ "items": [
            {
                "type": "Normal", "reason": "Pulled", "message": "Container image pulled",
                "metadata": { "creationTimestamp": "2027-01-15T07:00:00Z" },
            },
            {
                "type": "Warning", "reason": "FailedScheduling", "count": 14,
                "message": "0/3 nodes are available:\n  2 Insufficient cpu",
                "lastTimestamp": "2027-01-15T07:58:00Z", "source": { "component": "default-scheduler" },
            },
            {
                "type": "Warning", "reason": "FailedCreate", "series": {
                    "count": 3, "lastObservedTime": "2027-01-15T07:57:00.123456Z",
                },
                "message": "no: {\"apiVersion\":\"v1\",\"kind\":\"Secret\",\"data\":{\"pw\":\"s3cr3t-sentinel\"}} password=hunter22",
                "reportingComponent": "replicaset-controller",
            },
            { "count": -4 },
            7,
        ] });
        let events = Event::read(answer.to_string().as_bytes()).unwrap();
        let api = key(Kind::Deployment, Some("shop"), "api");
        assert_eq!(
            said(&events, &api, NOW).unwrap().lines().collect::<Vec<_>>(),
            [
                "Events of Deployment shop/api, newest first:",
                "Warning FailedScheduling ×14 (2m ago) [default-scheduler]: 0/3 nodes are \
                 available: 2 Insufficient cpu",
                "Warning FailedCreate ×3 (2m59s ago) [replicaset-controller]: no: … manifest omitted",
                "Normal Pulled (60m ago): Container image pulled",
            ]
        );
        assert_eq!(said(&[], &api, NOW), None);
        let many = vec![events[0].clone(); 20];
        let said = said(&many, &api, NOW).unwrap();
        assert_eq!((said.lines().count(), said.lines().last()), (17, Some("… 5 older left out")));
        assert!(Event::read(b"no").is_err());
        let one = json!({ "reason": "Pulled" });
        let endless = json!({ "items": vec![one; 1_000] }).to_string();
        assert_eq!(Event::read(endless.as_bytes()).unwrap().len(), ASKED);
    }
}
