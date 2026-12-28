//! Where a cluster's Prometheus is: a Service, reached through the API server.

use std::fmt;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::query::{duration, pattern};
use crate::span::Span;

/// A Service and its port. Each is what Kubernetes allows and no more, so nothing in them can
/// lead a path elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Service {
    namespace: String,
    name: String,
    /// A number, or a name.
    port: String,
}

/// How long the server may take for a query, in seconds.
pub const TIMEOUT: u32 = 20;

const JSON: &str = "application/json";

/// `monitoring/prometheus:9090`.
impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}:{}", self.namespace, self.name, self.port)
    }
}

impl Service {
    pub fn new(namespace: &str, name: &str, port: &str) -> Option<Self> {
        let is_one = is_label(namespace) && is_label(name) && is_port(port);
        let [namespace, name, port] = [namespace, name, port].map(str::to_owned);
        is_one.then_some(Self { namespace, name, port })
    }

    /// As a person writes it: `namespace/service:port`. Without a port it is 80.
    pub fn of_setting(text: &str) -> Option<Self> {
        let (namespace, service) = text.trim().split_once('/')?;
        let (name, port) = service.split_once(':').unwrap_or((service, "80"));
        Self::new(namespace, name, port)
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn root(&self) -> String {
        let Self { namespace, name, port } = self;
        format!("/api/v1/namespaces/{namespace}/services/{name}:{port}/proxy/api/v1")
    }

    /// The two paths that are ever asked of it: what a proxy is to let through, and nothing
    /// else.
    pub fn paths(&self) -> [String; 2] {
        let root = self.root();
        [format!("{root}/query"), format!("{root}/query_range")]
    }

    /// Those two paths as a pattern of RE2's, for a proxy that lets nothing else through. It
    /// has to hold for all of a path, which `kubectl proxy` has decoded by then: another
    /// Service, one whose name begins the same, a `..` and what follows it aren't in it.
    pub fn accepts(&self) -> String {
        format!("^{}/(query|query_range)$", pattern(&self.root()))
    }

    /// Whether a path, with what follows its `?`, is one of the two.
    pub fn allows(&self, path: &str) -> bool {
        let path = path.split_once('?').map_or(path, |(path, _)| path);
        self.paths().iter().any(|its| its == path)
    }

    /// Asks what a query is at a moment, in seconds since 1970; now with `None`.
    pub fn instant(&self, query: &str, at: Option<i64>) -> Ask {
        let at = at.map(|at| format!("&time={at}")).unwrap_or_default();
        let query = escaped(query);
        let path = format!("{}/query?query={query}{at}&timeout={TIMEOUT}s", self.root());
        Ask { path, accept: JSON }
    }

    /// Asks what a query was over a span.
    pub fn range(&self, query: &str, span: &Span) -> Ask {
        let Span { start, end, step } = span;
        let query = escaped(query);
        let path = format!(
            "{}/query_range?query={query}&start={start}&end={end}&step={}&timeout={TIMEOUT}s",
            self.root(),
            duration(*step)
        );
        Ask { path, accept: JSON }
    }
}

/// A name as Kubernetes has them for namespaces and Services.
fn is_label(text: &str) -> bool {
    let is_inside = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let ends = (text.bytes().next(), text.bytes().last());
    text.len() <= 63
        && ends.0.is_some_and(is_inside)
        && ends.1.is_some_and(is_inside)
        && text.bytes().all(|byte| is_inside(byte) || byte == b'-')
}

fn is_port(text: &str) -> bool {
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.parse::<u16>().is_ok_and(|port| port > 0);
    }
    let has_letter = text.bytes().any(|byte| byte.is_ascii_lowercase());
    text.len() <= 15 && is_label(text) && has_letter
}

/// Who may have installed one, in the order in which they are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Lens's own.
    Lens,
    Operator,
    /// The `prometheus` chart, and as it was before its 15th version.
    Chart,
    OldChart,
}

impl Provider {
    pub const ALL: [Self; 4] = [Self::Lens, Self::Operator, Self::Chart, Self::OldChart];

    /// The labels that its Service has.
    fn labels(self) -> Option<&'static str> {
        match self {
            Self::Lens => None,
            Self::Operator => Some("operated-prometheus=true"),
            Self::Chart => Some(
                "app.kubernetes.io/name=prometheus,app.kubernetes.io/component=server,\
                 app.kubernetes.io/managed-by=Helm",
            ),
            Self::OldChart => Some("app=prometheus,component=server,heritage=Helm"),
        }
    }

    /// Asks whether there is one. One that isn't there may be a 404.
    pub fn ask(self) -> Ask {
        let path = match self.labels() {
            None => "/api/v1/namespaces/lens-metrics/services/prometheus".into(),
            Some(labels) => {
                format!("/api/v1/services?labelSelector={}&limit=20", escaped(labels))
            }
        };
        Ask { path, accept: JSON }
    }

    /// The Service that an answer names; the first by namespace and name of several.
    pub fn read(self, answer: &[u8]) -> Option<Service> {
        #[derive(Deserialize)]
        struct List<'a> {
            #[serde(borrow)]
            items: Vec<&'a RawValue>,
        }
        #[derive(Deserialize)]
        struct Object {
            metadata: Metadata,
            spec: Spec,
        }
        #[derive(Deserialize)]
        struct Metadata {
            namespace: String,
            name: String,
        }
        #[derive(Deserialize)]
        struct Spec {
            ports: Vec<Port>,
        }
        #[derive(Deserialize)]
        struct Port {
            #[serde(default)]
            name: Option<String>,
            port: u16,
        }
        let object = |raw: &str| -> Option<Service> {
            let Object { metadata, spec } = serde_json::from_str(raw).ok()?;
            // The operator's has others beside it.
            let is_its =
                |port: &&Port| self == Self::Operator && port.name.as_deref() == Some("web");
            let port = spec.ports.iter().find(is_its).or(spec.ports.first())?.port;
            Service::new(&metadata.namespace, &metadata.name, &port.to_string())
        };
        let answer = str::from_utf8(answer).ok()?;
        let services: Vec<_> = match serde_json::from_str::<List>(answer) {
            Ok(list) => list.items.iter().filter_map(|item| object(item.get())).collect(),
            Err(_) => object(answer).into_iter().collect(),
        };
        services.into_iter().min_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)))
    }

    /// What is said where none of them is there.
    pub fn nowhere() -> String {
        let labels = Self::ALL.iter().filter_map(|provider| provider.labels());
        let labels = labels.collect::<Vec<_>>().join("; or ");
        format!(
            "No Prometheus found: none at lens-metrics/prometheus, and no Service with the \
             labels {labels}. Name one in the context's prometheus setting \
             (namespace/service:port)."
        )
    }
}

/// `the Prometheus Operator`.
impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Lens => "Lens metrics (lens-metrics/prometheus)",
            Self::Operator => "the Prometheus Operator",
            Self::Chart | Self::OldChart => "the prometheus Helm chart",
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn service() -> Service {
        Service::of_setting("monitoring/prometheus:9090").unwrap()
    }

    #[test]
    fn a_service_is_only_ever_a_service() {
        assert_eq!(service().to_string(), "monitoring/prometheus:9090");
        assert_eq!(Service::of_setting(" a/b ").unwrap().to_string(), "a/b:80");
        assert_eq!(Service::of_setting("a/b:web").unwrap().to_string(), "a/b:web");
        for text in [
            "",
            "prometheus",
            "a/",
            "/b",
            "a/b/c",
            "a/b:",
            "a/b:0",
            "a/b:65536",
            "a/b:1:2",
            "A/b",
            "a/b%2Fc",
            "a/../b",
            "a/b:80/proxy",
            "a/b:-1",
            "a/b:web-",
            "a/b:a-name-that-is-long",
            "a/b?x",
            "a b/c",
        ] {
            assert_eq!(Service::of_setting(text), None, "{text:?}");
        }
        let long = "a".repeat(64);
        assert!(
            Service::new(&long, "b", "80").is_none()
                && Service::new(&long[1..], "b", "80").is_some()
        );
    }

    #[test]
    fn a_query_is_one_word_of_a_path() {
        let ask = service().instant("up{job=\"a&b\"} / 2", Some(1_800_000_000));
        let root = "/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1";
        let query = "up%7Bjob%3D%22a%26b%22%7D%20%2F%202";
        assert_eq!(ask.path, format!("{root}/query?query={query}&time=1800000000&timeout=20s"));
        let span = Span { start: 60, end: 3_660, step: 30 };
        let path = service().range("up", &span).path;
        let of = "?query=up&start=60&end=3660&step=30s&timeout=20s";
        assert_eq!(path, format!("{root}/query_range{of}"));
        let paths = service().paths();
        assert_eq!(paths, [format!("{root}/query"), format!("{root}/query_range")]);
        assert_eq!(
            service().instant("up", None).path,
            format!("{root}/query?query=up&timeout=20s")
        );
    }

    #[test]
    fn nothing_but_its_two_paths_is_let_through() {
        let service = service();
        assert_eq!(
            service.accepts(),
            "^/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1/\
             (query|query_range)$"
        );
        let [query, range] = service.paths();
        for path in [&query, &range, &format!("{query}?query=up"), &format!("{range}?a=/../x")] {
            assert!(service.allows(path), "{path}");
        }
        for path in [
            "",
            "/version",
            &format!("{query}/"),
            &format!("{query}_exemplars"),
            &format!("{query}/../admin/tsdb/snapshot"),
            &format!("{query}%3Fquery=up"),
            &format!("{query}#a"),
            &format!("/{query}"),
            &format!("http://localhost{query}"),
            &query.replace("prometheus:", "prometheus-2:"),
            &query.replace("9090", "90900"),
            &query.replace("monitoring", "shop"),
            &query.to_uppercase(),
        ] {
            assert!(!service.allows(path), "{path}");
        }
        // A `.` can't be in a name: it would stand for any character.
        for text in ["monitoring/prom.theus:9090", "monit.*/a:80", "a/b|c:80", "a/b:80|81"] {
            assert_eq!(Service::of_setting(text), None, "{text}");
        }
    }

    fn object(namespace: &str, name: &str, ports: Value) -> Value {
        json!({
            "kind": "Service", "metadata": { "namespace": namespace, "name": name },
            "spec": { "ports": ports },
        })
    }

    #[test]
    fn one_is_found_where_it_is_usually_put() {
        assert_eq!(
            Provider::Chart.ask().path,
            "/api/v1/services?labelSelector=app.kubernetes.io%2Fname%3Dprometheus%2C\
             app.kubernetes.io%2Fcomponent%3Dserver%2Capp.kubernetes.io%2Fmanaged-by%3DHelm&limit=20"
        );
        let read = |provider: Provider, answer: Value| {
            provider.read(answer.to_string().as_bytes()).map(|service| service.to_string())
        };
        let ports = json!([{ "name": "grpc", "port": 10901 }, { "name": "web", "port": 9090 }]);
        let list = json!({ "kind": "ServiceList", "items": [
            object("monitoring", "z", ports.clone()), object("monitoring", "a", ports.clone()),
            object("Odd", "a", ports.clone()), object("a", "none", json!([])), 7,
        ] });
        assert_eq!(read(Provider::Operator, list.clone()).unwrap(), "monitoring/a:9090");
        assert_eq!(read(Provider::Chart, list).unwrap(), "monitoring/a:10901");
        let one = object("lens-metrics", "prometheus", json!([{ "port": 80 }]));
        assert_eq!(read(Provider::Lens, one).unwrap(), "lens-metrics/prometheus:80");
        for none in [json!({ "items": [] }), json!({ "kind": "Status" }), json!([])] {
            assert_eq!(read(Provider::Operator, none), None);
        }
        assert_eq!(Provider::Lens.read(b"\xff"), None);
        assert!(Provider::nowhere().contains("operated-prometheus=true; or app.kubernetes.io"));
    }
}
