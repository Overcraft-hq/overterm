//! metrics-server's answers: what each pod's containers, or a node, used over the last
//! seconds, and when that was.

use std::time::Duration;

use overterm_kube_rows::row::RowId;
use overterm_kube_rows::table::Malformed;
use overterm_kube_rows::time;
use serde::Deserialize;

use crate::loose;
use crate::quantity;
use crate::usage::Usage;

/// One pod's sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Pod {
    pub id: RowId,
    pub taken: Taken,
    pub containers: Vec<(String, Usage)>,
    /// Which of a workload's templates it runs, as the pod's own label says it.
    pub revision: Option<String>,
}

/// One node's.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub taken: Taken,
    pub usage: Usage,
}

/// When a sample was taken, by the cluster's clock, and over how long.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// Milliseconds since 1970.
    pub at: Option<i64>,
    pub over: Option<Duration>,
}

impl Pod {
    /// All its containers'.
    pub fn usage(&self) -> Usage {
        self.containers.iter().map(|(_, usage)| *usage).sum()
    }
}

/// No pod has as many containers.
const CONTAINERS: usize = 100;

#[derive(Deserialize)]
#[serde(bound(deserialize = "T: serde::de::DeserializeOwned"))]
struct List<T> {
    #[serde(default = "Vec::new", deserialize_with = "loose::list")]
    items: Vec<T>,
}

#[derive(Deserialize)]
struct PodItem {
    metadata: Metadata,
    #[serde(default, deserialize_with = "loose::field")]
    timestamp: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    window: Option<String>,
    #[serde(default, deserialize_with = "loose::list")]
    containers: Vec<Container>,
}

#[derive(Deserialize)]
struct NodeItem {
    metadata: Metadata,
    #[serde(default, deserialize_with = "loose::field")]
    timestamp: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    window: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    usage: Option<Resources>,
}

#[derive(Deserialize)]
struct Metadata {
    name: String,
    #[serde(default, deserialize_with = "loose::field")]
    namespace: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    labels: Option<Labels>,
}

/// metrics-server copies a pod's labels; of them only these.
#[derive(Default, Deserialize)]
struct Labels {
    /// A Deployment's.
    #[serde(default, rename = "pod-template-hash", deserialize_with = "loose::field")]
    template: Option<String>,
    /// A StatefulSet's or a DaemonSet's.
    #[serde(default, rename = "controller-revision-hash", deserialize_with = "loose::field")]
    revision: Option<String>,
}

#[derive(Deserialize)]
struct Container {
    name: String,
    #[serde(default, deserialize_with = "loose::field")]
    usage: Option<Resources>,
}

/// `cpu` and `memory`, as the API writes them.
#[derive(Default, Deserialize)]
pub(crate) struct Resources {
    #[serde(default, deserialize_with = "loose::field")]
    pub(crate) cpu: Option<Quantity>,
    #[serde(default, deserialize_with = "loose::field")]
    pub(crate) memory: Option<Quantity>,
    /// How many a node takes.
    #[serde(default, deserialize_with = "loose::field")]
    pub(crate) pods: Option<Quantity>,
}

/// One quantity; a spec may have a plain number there.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "Written")]
pub(crate) struct Quantity(pub(crate) Option<f64>);

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Text(String),
    Number(f64),
}

impl From<Written> for Quantity {
    fn from(written: Written) -> Self {
        Self(match written {
            Written::Text(text) => quantity::read(&text),
            Written::Number(number) => Some(number),
        })
    }
}

impl Resources {
    /// `None` where neither is a number.
    pub(crate) fn usage(&self) -> Option<Usage> {
        let of = |quantity: Option<Quantity>| quantity.and_then(|quantity| quantity.0);
        let (cpu, memory) = (of(self.cpu), of(self.memory));
        (cpu.is_some() || memory.is_some())
            .then(|| Usage { cpu: cpu.unwrap_or(0.0), memory: memory.unwrap_or(0.0) })
    }
}

fn taken(at: Option<String>, over: Option<String>) -> Taken {
    Taken {
        at: at.as_deref().and_then(time::parse),
        over: over.as_deref().and_then(window).filter(|over| *over <= Duration::from_secs(3_600)),
    }
}

impl PodItem {
    fn pod(self) -> Pod {
        let labels = self.metadata.labels.unwrap_or_default();
        let containers = self
            .containers
            .into_iter()
            .take(CONTAINERS)
            .filter_map(|container| Some((container.name, container.usage?.usage()?)));
        Pod {
            id: RowId::new(self.metadata.namespace.as_deref(), &self.metadata.name),
            taken: taken(self.timestamp, self.window),
            containers: containers.collect(),
            revision: labels.template.or(labels.revision),
        }
    }
}

impl NodeItem {
    fn node(self) -> Option<Node> {
        Some(Node {
            name: self.metadata.name,
            taken: taken(self.timestamp, self.window),
            usage: self.usage?.usage()?,
        })
    }
}

/// Reads the answer to a list of pods' samples.
pub fn pods(answer: &[u8]) -> Result<Vec<Pod>, Malformed> {
    let list: List<PodItem> = serde_json::from_slice(answer)?;
    Ok(list.items.into_iter().map(PodItem::pod).collect())
}

/// The same of nodes'.
pub fn nodes(answer: &[u8]) -> Result<Vec<Node>, Malformed> {
    let list: List<NodeItem> = serde_json::from_slice(answer)?;
    Ok(list.items.into_iter().filter_map(NodeItem::node).collect())
}

/// One pod's own.
pub fn pod(answer: &[u8]) -> Result<Pod, Malformed> {
    Ok(serde_json::from_slice::<PodItem>(answer)?.pod())
}

/// One node's own; `None` where it says no usage.
pub fn node(answer: &[u8]) -> Result<Option<Node>, Malformed> {
    Ok(serde_json::from_slice::<NodeItem>(answer)?.node())
}

/// A duration as Go writes one: `15.012s`, `1m0.5s`, `500ms`.
fn window(text: &str) -> Option<Duration> {
    // The longer ones first: `ms` isn't minutes.
    const UNITS: [(&str, f64); 7] = [
        ("ns", 1e-9),
        ("us", 1e-6),
        ("µs", 1e-6),
        ("ms", 1e-3),
        ("h", 3_600.0),
        ("m", 60.0),
        ("s", 1.0),
    ];
    let (mut rest, mut total) = (text, 0.0);
    while !rest.is_empty() {
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let number: f64 = rest[..end].parse().ok()?;
        rest = &rest[end..];
        let (unit, scale) = UNITS.iter().find(|(unit, _)| rest.starts_with(unit))?;
        rest = &rest[unit.len()..];
        total += number * scale;
    }
    Duration::try_from_secs_f64(total).ok().filter(|total| !total.is_zero())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const AT: i64 = 1_800_000_000_000;

    fn answer(items: serde_json::Value) -> Vec<u8> {
        json!({ "kind": "PodMetricsList", "metadata": {}, "items": items }).to_string().into()
    }

    #[test]
    fn a_pods_sample_is_its_containers() {
        let labels = json!({
            "app": "shop", "pod-template-hash": "7d9f8", "controller-revision-hash": "other",
        });
        let read = pods(&answer(json!([
            {
                "metadata": { "name": "api-1", "namespace": "shop", "labels": labels },
                "timestamp": "2027-01-15T08:00:00Z", "window": "15.5s",
                "containers": [
                    { "name": "api", "usage": { "cpu": "250m", "memory": "48Mi" } },
                    { "name": "proxy", "usage": { "cpu": "1234567n" } },
                    { "name": "odd", "usage": { "cpu": "many" } },
                    { "name": 7 },
                ],
            },
            { "metadata": { "name": "db-0", "labels": { "controller-revision-hash": "db-5c" } } },
            { "metadata": {} }, 7, null,
        ])))
        .unwrap();
        assert_eq!(read.len(), 2);
        let api = &read[0];
        assert_eq!(api.id, RowId::new(Some("shop"), "api-1"));
        assert_eq!((api.taken.at, api.taken.over), (Some(AT), Some(Duration::from_millis(15_500))));
        let names: Vec<_> = api.containers.iter().map(|(name, _)| &**name).collect();
        assert_eq!((names, api.revision.as_deref()), (vec!["api", "proxy"], Some("7d9f8")));
        let usage = api.usage();
        assert!((usage.cpu - 0.251_234_567).abs() < 1e-9 && usage.memory == 50_331_648.0);
        assert_eq!(
            (read[1].revision.as_deref(), read[1].usage()),
            (Some("db-5c"), Usage::default())
        );
        assert_eq!(
            pod(b"{\"metadata\":{\"name\":\"api-1\"}}").unwrap().id,
            RowId::new(None, "api-1")
        );
    }

    #[test]
    fn a_nodes_sample_says_what_it_uses() {
        let read = nodes(&answer(json!([
            { "metadata": { "name": "node-1" }, "usage": { "cpu": "1", "memory": "2Gi" } },
            { "metadata": { "name": "node-2" }, "usage": {} },
            { "metadata": { "name": "node-3" } },
        ])))
        .unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].usage, Usage { cpu: 1.0, memory: 2_147_483_648.0 });
        assert_eq!(read[0].taken, Taken::default());
        assert_eq!(node(b"{\"metadata\":{\"name\":\"node-1\"}}").unwrap(), None);
        // Nobody looks so seldom.
        let odd =
            json!({ "metadata": { "name": "node-1" }, "usage": { "cpu": "1" }, "window": "2h" });
        assert_eq!(node(odd.to_string().as_bytes()).unwrap().unwrap().taken.over, None);
    }

    #[test]
    fn what_is_no_list_is_said_without_a_word_of_it() {
        for answer in [&b"s3cr3t-sentinel"[..], b"", b"7", b"\xff"] {
            let error = pods(answer).unwrap_err().to_string();
            assert!(!error.contains("s3cr3t"), "{error}");
        }
        assert_eq!(pods(b"{}").unwrap(), []);
        assert_eq!(pods(b"{\"items\":\"none\"}").unwrap(), []);
    }

    #[test]
    fn a_window_as_go_writes_it() {
        let seconds = |text| window(text).map(|window| window.as_secs_f64());
        for (text, value) in [
            ("15.012s", 15.012),
            ("1m0.5s", 60.5),
            ("500ms", 0.5),
            ("1h2m", 3_720.0),
            ("20µs", 0.000_02),
        ] {
            assert_eq!(seconds(text), Some(value), "{text}");
        }
        for text in ["", "s", "15", "15 s", "1x", "-5s", "1.2.3s", "0s", "99999999999999999999h"] {
            assert_eq!(seconds(text), None, "{text}");
        }
    }
}
