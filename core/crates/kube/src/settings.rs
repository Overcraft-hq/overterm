//! What a person set for a context: its entry in `kubernetes.contexts`.

pub mod draft;

use std::collections::BTreeMap;

use overterm_kube_prometheus::service::Service;
use overterm_settings::value::Value;

/// What a context is to whoever uses it. Production is marked, asked about and
/// typed; none is that but by its entry, whatever it or its cluster is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Production,
    Remote,
    /// On this computer: kind, minikube and the like. By the names those
    /// programs give, never by the address: a tunnel to a cluster far away is on
    /// 127.0.0.1 too.
    Local,
}

/// Where a context's usage comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metrics {
    /// metrics-server where it is served, and Prometheus where it is found.
    Auto,
    Server,
    Prometheus,
    Nothing,
}

/// Whether a context's Prometheus is asked, and which that is: what the person set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Use {
    #[default]
    Off,
    /// It is looked for in the usual places.
    Detect,
    At(Service),
    /// What is set isn't a Service.
    Invalid(String),
}

impl Use {
    pub fn of(settings: &ContextSettings) -> Self {
        match (settings.metrics, &settings.prometheus) {
            (Some(Metrics::Nothing | Metrics::Server), _) => Self::Off,
            (_, Some(text)) => match Service::of_setting(text) {
                Some(service) => Self::At(service),
                None => Self::Invalid(format!(
                    "The context's prometheus setting isn't namespace/service:port: {text}"
                )),
            },
            (Some(Metrics::Prometheus | Metrics::Auto), None) => Self::Detect,
            (None, None) => Self::Off,
        }
    }
}

/// One context's own settings. What isn't set is `None`, or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextSettings {
    pub class: Option<Class>,
    /// Somebody wrote a class that is none: before a change that is taken for production.
    pub is_class_unclear: bool,
    /// Whether Overterm may change objects there: unless this says no, in every
    /// class.
    pub writable: Option<bool>,
    pub display_name: Option<String>,
    /// Where the page opens, in place of the context's own.
    pub default_namespace: Option<String>,
    /// All there are, for whoever may not list them: then nobody asks.
    pub accessible_namespaces: Vec<String>,
    pub favourite_namespaces: Vec<String>,
    /// Where a terminal in this context opens; `~` is the person's home.
    pub terminal_directory: Option<String>,
    /// `Some(false)`: no shell in its pods.
    pub shells: Option<bool>,
    pub debug_image: Option<String>,
    pub node_shell_image: Option<String>,
    pub node_shell: bool,
    /// Whether agents may change a production context.
    pub apply_on_production: bool,
    pub metrics: Option<Metrics>,
    /// `namespace/service:port`.
    pub prometheus: Option<String>,
    /// Queries that are drawn on a workload's page, in this order.
    pub charts: Vec<SavedChart>,
    /// The names of two saved connections, for older logs and for traces.
    pub loki: Option<String>,
    pub tempo: Option<String>,
    pub is_hidden: bool,
}

/// A query of the person's own for the context's Prometheus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedChart {
    pub title: String,
    pub query: String,
    /// What its numbers are, by the setting's own word: `perSecond`.
    pub unit: Option<String>,
}

impl SavedChart {
    /// Swift takes only one that has a title and a query.
    fn of(fields: &BTreeMap<String, String>) -> Option<Self> {
        let text = |name: &str| {
            let text = fields.get(name)?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        Some(Self { title: text("title")?, query: text("query")?, unit: text("unit") })
    }
}

/// Every context's, by its name, from the value of `kubernetes.contexts`.
pub fn of_contexts(value: Option<&Value>) -> BTreeMap<String, ContextSettings> {
    let entries = value.and_then(Value::as_entries);
    let read = |(name, fields): (&String, _)| (name.clone(), ContextSettings::of(fields));
    entries.into_iter().flatten().map(read).collect()
}

impl ContextSettings {
    /// A field of another type than it should have is as good as none, but for
    /// one that forbids something when it is off: then it is off.
    fn of(fields: &BTreeMap<String, Value>) -> Self {
        let is = |name: &str| fields.get(name).map(|value| value.as_bool() == Some(true));
        let text = |name: &str| {
            let text = fields.get(name).and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let list = |name: &str| {
            fields.get(name).and_then(Value::as_list).map(<[_]>::to_vec).unwrap_or_default()
        };
        let class = text("class").and_then(|class| match &*class {
            "production" => Some(Class::Production),
            "remote" => Some(Class::Remote),
            "local" => Some(Class::Local),
            _ => None,
        });
        // An empty one says nothing; a number or a list was meant for something.
        let is_empty = |it: &Value| it.as_str().is_some_and(|it| it.trim().is_empty());
        let is_said = fields.get("class").is_some_and(|it| !is_empty(it));
        Self {
            class,
            is_class_unclear: class.is_none() && is_said,
            writable: is("writable"),
            display_name: text("displayName"),
            default_namespace: text("defaultNamespace"),
            accessible_namespaces: list("accessibleNamespaces"),
            favourite_namespaces: list("favouriteNamespaces"),
            terminal_directory: text("terminalDirectory"),
            shells: is("shells"),
            debug_image: text("debugImage"),
            node_shell_image: text("nodeShellImage"),
            node_shell: is("nodeShell") == Some(true),
            apply_on_production: is("applyOnProduction") == Some(true),
            metrics: text("metrics").and_then(|metrics| match &*metrics {
                "auto" => Some(Metrics::Auto),
                "metricsServer" => Some(Metrics::Server),
                "prometheus" => Some(Metrics::Prometheus),
                "none" => Some(Metrics::Nothing),
                _ => None,
            }),
            prometheus: text("prometheus"),
            charts: match fields.get("charts") {
                Some(Value::Records(charts)) => charts.iter().filter_map(SavedChart::of).collect(),
                _ => Vec::new(),
            },
            loki: text("loki"),
            tempo: text("tempo"),
            is_hidden: is("hidden") == Some(true),
        }
    }
}
