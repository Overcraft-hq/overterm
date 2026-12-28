//! Who may reach a pod, and where it may reach, by its namespace's NetworkPolicies: each
//! answer names the policy that allows it, or says that none does.
//!
//! - **Only `networking.k8s.io/v1` is read, and every answer says so** ([`SCOPE`]). Other
//!   plugins' policies, a mesh's, and whether anything enforces them aren't seen.
//! - **What can't be read allows nothing, and what isn't known is undecided**, never
//!   allowed.

use std::collections::BTreeMap;
use std::net::IpAddr;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use serde::Deserialize;
use serde_json::Value;

use crate::JSON;
use crate::object::{is_empty, plural, selector, text, texts};
pub use crate::overview::network::SCOPE;
use crate::overview::network::{is_all, list, peers, ports};

/// So many pods are listed, and named.
const MOST: usize = 500;
/// Of a kind of answer so many are named.
const NAMED: usize = 20;
/// A Service's pods are asked about by their labels: so many sorts of them.
const SORTS: usize = 3;

type Labels = BTreeMap<String, String>;

/// What is asked for it, each once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Policies,
    Pods,
    /// The namespace's own labels, which a policy may name it by.
    Namespace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub is_head: bool,
}

/// The answer, without its scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// How many policies the namespace has.
    pub policies: usize,
    pub lines: Vec<Line>,
}

#[derive(Debug, Default)]
pub struct Reads {
    policies: Option<Result<Vec<Policy>, String>>,
    pods: Option<Vec<Pod>>,
    has_more: bool,
    labels: Option<Labels>,
}

#[derive(Debug, Deserialize)]
struct Policy {
    metadata: Meta,
    #[serde(default)]
    spec: Value,
}

#[derive(Debug, Deserialize)]
struct Meta {
    name: String,
    /// A label is a string; whatever else stands there isn't one.
    #[serde(default)]
    labels: Option<BTreeMap<String, Value>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pod {
    name: String,
    labels: Labels,
    ip: Option<IpAddr>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    In,
    Out,
}

/// What a policy says of a peer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Says {
    Yes,
    No,
    Unknown,
}

impl List {
    pub const ALL: [Self; 3] = [Self::Policies, Self::Pods, Self::Namespace];

    pub fn ask(self, namespace: &str) -> Ask {
        let of = escaped(namespace);
        let path = match self {
            Self::Policies => {
                format!("/apis/networking.k8s.io/v1/namespaces/{of}/networkpolicies?limit={MOST}")
            }
            Self::Pods => format!("/api/v1/namespaces/{of}/pods?limit={MOST}"),
            Self::Namespace => format!("/api/v1/namespaces/{of}"),
        };
        Ask { path, accept: JSON }
    }
}

fn labels(meta: Option<BTreeMap<String, Value>>) -> Labels {
    let one = |(key, value)| match value {
        Value::String(value) => Some((key, value)),
        _ => None,
    };
    meta.unwrap_or_default().into_iter().filter_map(one).collect()
}

#[derive(Deserialize)]
struct Items<T> {
    #[serde(default)]
    metadata: Goes,
    items: Vec<T>,
}

#[derive(Default, Deserialize)]
struct Goes {
    #[serde(default, rename = "continue")]
    on: Option<String>,
}

impl Reads {
    pub fn came(&mut self, list: List, answer: Result<&[u8], &str>) {
        #[derive(Deserialize)]
        struct Status {
            #[serde(default, rename = "podIP")]
            ip: Option<String>,
        }
        #[derive(Deserialize)]
        struct Whole {
            metadata: Meta,
            #[serde(default)]
            status: Option<Status>,
        }
        match list {
            List::Policies => {
                let read = |it| serde_json::from_slice::<Items<Policy>>(it);
                let read = answer.map(|it| read(it).map(|it| it.items));
                self.policies = Some(match read {
                    Ok(Ok(policies)) => Ok(policies),
                    Ok(Err(_)) => Err("the answer is no list".into()),
                    Err(why) => Err(why.into()),
                });
            }
            List::Pods => {
                let Some(read) =
                    answer.ok().and_then(|it| serde_json::from_slice::<Items<Whole>>(it).ok())
                else {
                    return;
                };
                self.has_more = read.metadata.on.is_some_and(|it| !it.is_empty());
                let pod = |it: Whole| Pod {
                    name: it.metadata.name,
                    labels: labels(it.metadata.labels),
                    ip: it.status.and_then(|it| it.ip?.parse().ok()),
                };
                self.pods = Some(read.items.into_iter().map(pod).collect());
            }
            List::Namespace => {
                let read = answer.ok().and_then(|it| serde_json::from_slice::<Whole>(it).ok());
                self.labels = read.map(|it| labels(it.metadata.labels));
            }
        }
    }

    /// Of a pod, or of the pods that a Service picks; or why there is no answer.
    pub fn reach(&self, object: &Value, is_service: bool) -> Result<Reach, String> {
        let namespace = text(&object["metadata"]["namespace"]).unwrap_or_default();
        let policies = match &self.policies {
            Some(Ok(policies)) => policies,
            Some(Err(why)) => {
                return Err(format!("Couldn't list NetworkPolicies in {namespace}: {why}"));
            }
            None => return Err("The NetworkPolicies weren't read.".into()),
        };
        let pods = self.pods.as_deref().unwrap_or_default();
        let world = World { namespace, labels: self.labels.as_ref(), policies, pods };
        let mut lines = Vec::new();
        if is_service {
            world.of_service(object, &mut lines);
        } else {
            world.of_pod(&Pod::of(object), &mut lines);
        }
        let mut notes = Vec::new();
        if self.labels.is_none() && policies.iter().any(Policy::names_namespaces) {
            notes.push(format!(
                "Namespace {namespace} couldn't be read: a rule that names namespaces by label \
                 is undecided for its pods."
            ));
        }
        if self.pods.is_none() {
            notes.push(
                "The namespace's pods couldn't be listed: no pod is named here, only the rules."
                    .into(),
            );
        }
        if self.has_more {
            notes
                .push(format!("More than {MOST} pods in the namespace: only the first are named."));
        }
        if policies.is_empty() {
            notes.push("No NetworkPolicy in this namespace.".into());
        }
        if !notes.is_empty() {
            lines.push(Line::of(""));
            lines.extend(notes.into_iter().map(Line::of));
        }
        Ok(Reach { policies: policies.len(), lines })
    }
}

impl Reach {
    /// All of it, to be copied.
    pub fn said(&self) -> String {
        let lines = self.lines.iter().map(|it| &*it.words);
        [SCOPE, ""].into_iter().chain(lines).collect::<Vec<_>>().join("\n")
    }
}

impl Line {
    fn of(words: impl Into<String>) -> Self {
        Self { words: words.into(), is_head: false }
    }

    fn head(words: impl Into<String>) -> Self {
        Self { words: words.into(), is_head: true }
    }
}

impl Pod {
    fn of(object: &Value) -> Self {
        let own = object["metadata"]["labels"].as_object();
        let own = own.map(|it| it.iter().map(|it| (it.0.clone(), it.1.clone())).collect());
        Self {
            name: text(&object["metadata"]["name"]).unwrap_or_default().into(),
            labels: labels(own),
            ip: text(&object["status"]["podIP"]).and_then(|it| it.parse().ok()),
        }
    }
}

/// As the server matches them. One that can't be read matches nothing.
fn matches(of: &Value, labels: &Labels) -> bool {
    if is_all(of) {
        return true;
    }
    if selector(of).is_none() {
        return false;
    }
    let mut plain = of["matchLabels"].as_object().into_iter().flatten();
    let has = |it: (&String, &Value)| {
        it.1.as_str().is_some_and(|v| labels.get(it.0).is_some_and(|it| it == v))
    };
    plain.all(has)
        && list(&of["matchExpressions"]).all(|it| {
            let (key, values) = (it["key"].as_str().unwrap_or_default(), texts(&it["values"]));
            let own = labels.get(key).map(|it| &**it);
            match it["operator"].as_str() {
                Some("In") => own.is_some_and(|own| values.contains(&own)),
                Some("NotIn") => own.is_none_or(|own| !values.contains(&own)),
                Some("Exists") => own.is_some(),
                Some("DoesNotExist") => own.is_none(),
                _ => false,
            }
        })
}

/// Whether an address is in `10.0.0.0/8`.
fn is_within(ip: IpAddr, block: &str) -> bool {
    let Some((base, bits)) = block.split_once('/') else { return false };
    let (Ok(base), Ok(bits)) = (base.parse::<IpAddr>(), bits.parse::<u32>()) else { return false };
    let same =
        |a: u128, b: u128, wide: u32| bits <= wide && (bits == 0 || (a ^ b) >> (wide - bits) == 0);
    match (ip, base) {
        (IpAddr::V4(ip), IpAddr::V4(base)) => {
            same(ip.to_bits().into(), base.to_bits().into(), u32::BITS)
        }
        (IpAddr::V6(ip), IpAddr::V6(base)) => same(ip.to_bits(), base.to_bits(), u128::BITS),
        _ => false,
    }
}

impl Policy {
    /// Whether it closes this way of a pod with these labels.
    fn closes(&self, way: Way, labels: &Labels) -> bool {
        let types = &self.spec["policyTypes"];
        let is_for = match way {
            _ if types.is_array() => texts(types).contains(&way.name()),
            Way::In => true,
            Way::Out => !self.spec["egress"].is_null(),
        };
        is_for && matches(&self.spec["podSelector"], labels)
    }

    fn rules(&self, way: Way) -> impl Iterator<Item = &Value> {
        list(&self.spec[way.key()])
    }

    fn names_namespaces(&self) -> bool {
        let of = |way: Way| self.rules(way).flat_map(move |it| list(&it[way.peers()]));
        let mut all = of(Way::In).chain(of(Way::Out)).map(|it| &it["namespaceSelector"]);
        all.any(|it| it.is_object() && !is_all(it))
    }
}

impl Way {
    fn name(self) -> &'static str {
        if self == Self::In { "Ingress" } else { "Egress" }
    }

    fn key(self) -> &'static str {
        if self == Self::In { "ingress" } else { "egress" }
    }

    fn peers(self) -> &'static str {
        if self == Self::In { "from" } else { "to" }
    }
}

struct World<'a> {
    namespace: &'a str,
    /// The namespace's own.
    labels: Option<&'a Labels>,
    policies: &'a [Policy],
    /// All in the one namespace.
    pods: &'a [Pod],
}

impl World<'_> {
    /// Whether a rule's peers name a pod of this namespace.
    fn names(&self, of: &Value, pod: &Pod) -> Says {
        let all = list(of);
        if all.len() == 0 {
            return Says::Yes;
        }
        let mut says = Says::No;
        for peer in all {
            let block = &peer["ipBlock"];
            if block.is_object() {
                let is_in = |it: &str| pod.ip.is_some_and(|ip| is_within(ip, it));
                let is_out = texts(&block["except"]).into_iter().any(is_in);
                if text(&block["cidr"]).is_some_and(is_in) && !is_out {
                    return Says::Yes;
                }
                continue;
            }
            let (pods, spaces) = (&peer["podSelector"], &peer["namespaceSelector"]);
            if (!pods.is_object() && !spaces.is_object())
                || (pods.is_object() && !matches(pods, &pod.labels))
            {
                continue;
            }
            if !spaces.is_object() || is_all(spaces) {
                return Says::Yes;
            }
            match self.labels {
                Some(labels) if matches(spaces, labels) => return Says::Yes,
                Some(_) => {}
                None => says = Says::Unknown,
            }
        }
        says
    }

    fn of_pod(&self, pod: &Pod, lines: &mut Vec<Line>) {
        let said = format!("{}/{}", self.namespace, pod.name);
        lines.push(Line::head(format!("Ingress to {said}")));
        self.side(pod, Way::In, lines);
        lines.push(Line::of(""));
        lines.push(Line::head(format!("Egress from {said}")));
        self.side(pod, Way::Out, lines);
    }

    fn side(&self, pod: &Pod, way: Way, lines: &mut Vec<Line>) {
        let closing: Vec<_> =
            self.policies.iter().filter(|it| it.closes(way, &pod.labels)).collect();
        let is_in = way == Way::In;
        if closing.is_empty() {
            lines.push(Line::of(if is_in {
                "No NetworkPolicy selects it for ingress: any pod or address may reach it."
            } else {
                "No NetworkPolicy selects it for egress: it may reach any pod or address."
            }));
            return;
        }
        let mut by: Vec<_> = closing.iter().map(|it| &*it.metadata.name).collect();
        by.sort_unstable();
        let (by, key) = (by.join(", "), way.key());
        let rules = || closing.iter().flat_map(|it| it.rules(way).map(move |rule| (it, rule)));
        if rules().next().is_none() {
            let so = match way {
                Way::In => "nothing may reach it",
                Way::Out => "it may reach nothing (DNS included)",
            };
            let words = format!("Isolated for {key} by {by}, and no policy allows any: {so}.");
            lines.push(Line::of(words));
        } else {
            lines.push(Line::of(format!("Isolated for {key} by {by}; allowed only:")));
        }
        for (policy, rule) in rules() {
            let (name, way) = (&policy.metadata.name, way.peers());
            let (whom, on) = (peers(&rule[way], self.namespace), ports(&rule["ports"]));
            lines.push(Line::of(format!("{name} allows {way} {whom} on {on}")));
        }

        let (mut may, mut not, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
        for other in self.pods.iter().filter(|it| it.name != pod.name) {
            let (mut allows, mut is_unknown) = (Vec::new(), false);
            for (policy, rule) in rules() {
                match self.names(&rule[way.peers()], other) {
                    Says::Yes => {
                        let on = ports(&rule["ports"]);
                        let words = format!("{}: {on}", policy.metadata.name);
                        if !allows.contains(&words) {
                            allows.push(words);
                        }
                    }
                    Says::No => {}
                    Says::Unknown => is_unknown = true,
                }
            }
            if !allows.is_empty() {
                may.push(format!("{} ({})", other.name, allows.join("; ")));
            } else if is_unknown {
                unknown.push(other.name.clone());
            } else {
                not.push(other.name.clone());
            }
        }
        let verb = if is_in { "may reach it" } else { "it may reach" };
        for (title, names) in [
            (format!("Pods here that {verb}"), may),
            ("Pods here that no policy allows".into(), not),
            ("Undecided".into(), unknown),
        ] {
            if names.is_empty() {
                continue;
            }
            let more = names.len().saturating_sub(NAMED);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            let shown = names[..names.len().min(NAMED)].join(", ");
            lines.push(Line::of(format!("{title}: {shown}{more}")));
        }
    }

    /// A connection through a Service reaches one of its pods: what may reach those is its
    /// answer. Pods with the same labels have the same.
    fn of_service(&self, object: &Value, lines: &mut Vec<Line>) {
        let name = text(&object["metadata"]["name"]).unwrap_or_default();
        let said = format!("{}/{name}", self.namespace);
        let picks = &object["spec"]["selector"];
        if is_empty(picks) {
            lines.push(Line::of(format!(
                "Service {said} has no selector: its endpoints are set by hand, so its pods \
                 aren't known here."
            )));
            return;
        }
        let by = serde_json::json!({ "matchLabels": picks });
        let picked: Vec<_> = self.pods.iter().filter(|it| matches(&by, &it.labels)).collect();
        if picked.is_empty() {
            let by = selector(picks).unwrap_or_default();
            lines.push(Line::of(format!("Service {said} selects no listed pod ({by}).")));
            return;
        }
        lines.push(Line::of(format!(
            "Service {said} selects {}; a connection through it reaches one of them, so \
             their ingress answers for it.",
            plural(picked.len(), "pod")
        )));
        let mut sorts: Vec<&Pod> = Vec::new();
        for pod in picked {
            if !sorts.iter().any(|it| it.labels == pod.labels) {
                sorts.push(pod);
            }
        }
        for pod in sorts.iter().take(SORTS) {
            lines.push(Line::of(""));
            self.of_pod(pod, lines);
        }
        if sorts.len() > SORTS {
            let more = sorts.len() - SORTS;
            lines.push(Line::of(""));
            lines.push(Line::of(format!(
                "And {more} more sets of labels among its pods: open one of them for its answer."
            )));
        }
    }
}

#[cfg(test)]
mod tests;
