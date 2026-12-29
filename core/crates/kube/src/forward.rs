//! A port of the computer that leads into a cluster: `kubectl port-forward`, one for each.
//!
//! - `kubectl` is always told **one pod**. Whom a Service or a workload means is looked up
//!   ([`Points`]) each time one starts, so a forward goes on after a rollout.
//! - It listens at **127.0.0.1 and nowhere else**.
//! - One that ended is started again after a while ([`Backoff`]), and given up after eight
//!   tries: each may run a program that signs in.
//!
//! It changes no object, so a context that is read-only has it.

use std::collections::HashSet;
use std::fmt;
use std::hash::{BuildHasher as _, RandomState};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use overterm_kube_detail::object::Place;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::selectors::Selectors;
use overterm_masking as masking;
use serde_json::Value;

use crate::change::Access;

/// What a forward can go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum To {
    Pod,
    Service,
    Deployment,
    StatefulSet,
}

impl To {
    const ALL: [Self; 4] = [Self::Pod, Self::Service, Self::Deployment, Self::StatefulSet];

    fn kind(self) -> Kind {
        match self {
            Self::Pod => Kind::pods(),
            Self::Service => Kind::new("", "v1", "services", true),
            Self::Deployment => Kind::new("apps", "v1", "deployments", true),
            Self::StatefulSet => Kind::new("apps", "v1", "statefulsets", true),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Pod => "Pod",
            Self::Service => "Service",
            Self::Deployment => "Deployment",
            Self::StatefulSet => "StatefulSet",
        }
    }

    /// By its [`word`](Self::word).
    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.word() == word)
    }

    /// As `kubectl` has it for short.
    pub fn word(self) -> &'static str {
        match self {
            Self::Pod => "pod",
            Self::Service => "svc",
            Self::Deployment => "deploy",
            Self::StatefulSet => "sts",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub to: To,
    pub namespace: String,
    pub name: String,
}

impl Target {
    pub fn of(place: &Place) -> Option<Self> {
        let is_its = |it: &To| {
            let kind = it.kind();
            place.is(&kind.group, &kind.resource)
        };
        let to = To::ALL.into_iter().find(is_its)?;
        Some(Self { to, namespace: place.namespace.clone()?, name: place.name.clone() })
    }

    pub fn place(&self) -> Place {
        Place::new(self.to.kind(), self.to.title(), Some(&self.namespace), &self.name)
    }

    /// Whether its own spec says what its pods run: a Service's doesn't.
    pub fn runs_pods(&self) -> bool {
        self.to != To::Service
    }

    /// Whichever of its pods is ready is meant, and not one of them.
    pub fn has_pods(&self) -> bool {
        self.to != To::Pod
    }

    /// What the cluster is asked about: that pod, or any of the namespace.
    pub(crate) fn reviewed(&self) -> Place {
        let name = if self.to == To::Pod { &*self.name } else { "" };
        Place::new(Kind::pods(), "Pod", Some(&self.namespace), name)
    }
}

/// `svc/web`.
impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.to.word(), self.name)
    }
}

pub(crate) fn access() -> Access {
    Access {
        verb: "create",
        group: String::new(),
        resource: "pods".into(),
        subresource: Some("portforward"),
    }
}

/// A port that an object says it has. `kubectl` forwards TCP and nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub port: u16,
    pub name: Option<String>,
    /// Whose it is, but for a Service's.
    pub container: Option<String>,
    /// Where a Service's goes in the pod: a number, or a name.
    pub leads_to: Option<String>,
}

impl Offered {
    pub fn all(target: &Target, object: &Value) -> Vec<Self> {
        let spec = match target.to {
            To::Pod | To::Service => &object["spec"],
            To::Deployment | To::StatefulSet => &object["spec"]["template"]["spec"],
        };
        let text = |it: &Value| it.as_str().filter(|it| !it.is_empty()).map(ToOwned::to_owned);
        let mut all: Vec<Self> = Vec::new();
        let mut take = |it: &Value, number: &str, container: Option<String>| {
            let Some(port) = port(&it[number]).filter(|_| is_tcp(it)) else { return };
            if all.iter().any(|it| it.port == port) {
                return;
            }
            let leads_to = text(&it["targetPort"]).or_else(|| {
                Some(it["targetPort"].as_u64()?.to_string()).filter(|it| *it != port.to_string())
            });
            all.push(Self { port, name: text(&it["name"]), container, leads_to });
        };
        if target.to == To::Service {
            each(&spec["ports"]).for_each(|it| take(it, "port", None));
        } else {
            for container in each(&spec["containers"]) {
                let name = text(&container["name"]);
                each(&container["ports"]).for_each(|it| take(it, "containerPort", name.clone()));
            }
        }
        all
    }

    /// Whether what answers there is taken to speak TLS.
    pub fn is_https(&self) -> bool {
        matches!(self.port, 443 | 8443)
            || self.name.as_ref().is_some_and(|it| it.starts_with("https"))
    }
}

/// `80 (http) → 8080`.
impl fmt::Display for Offered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.port)?;
        if let Some(name) = &self.name {
            write!(f, " ({name})")?;
        }
        if let Some(container) = &self.container {
            write!(f, " · {container}")?;
        }
        if let Some(leads_to) = &self.leads_to {
            write!(f, " → {leads_to}")?;
        }
        Ok(())
    }
}

/// A pod, and a port of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    pub pod: String,
    /// Another pod may come to have its name.
    pub uid: String,
    pub port: u16,
}

/// Whom a target means now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Points {
    At(Pinned),
    /// Nobody just now, and why: it may be somebody in a while.
    Nowhere(String),
    /// It is gone itself.
    Gone(String),
}

/// Why a forward doesn't go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub why: String,
    /// It would fail again, or run a program that signs in again.
    pub is_for_good: bool,
}

/// What one `kubectl` is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub namespace: String,
    pub to: Pinned,
    pub local: u16,
}

/// One that listens. It ends when it is dropped, or before.
pub trait Forwards: Send + Sync + 'static {
    fn is_running(&self) -> bool;
    fn pid(&self) -> u32;
    /// The last that it said of what went wrong.
    fn said(&self) -> String;
    fn close(&self);
}

/// The last line of what `kubectl` printed, without what looks secret.
pub(crate) fn last_line(printed: &str) -> Option<String> {
    let line = printed.lines().rev().map(str::trim).find(|it| !it.is_empty())?;
    Some(masking::excerpt(line, 200)).filter(|it| !it.is_empty())
}

// Whom it means, by what the cluster says.

pub(crate) fn each(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn port(value: &Value) -> Option<u16> {
    let number = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
    u16::try_from(number).ok().filter(|it| *it > 0)
}

fn is_tcp(port: &Value) -> bool {
    port["protocol"].as_str().is_none_or(|it| it == "TCP")
}

fn is_going(pod: &Value) -> bool {
    !pod["metadata"]["deletionTimestamp"].is_null()
}

fn is_running(pod: &Value) -> bool {
    !is_going(pod) && pod["status"]["phase"] == "Running"
}

fn is_ready(pod: &Value) -> bool {
    let says = |it: &&Value| it["type"] == "Ready";
    is_running(pod)
        && match each(&pod["status"]["conditions"]).find(says) {
            Some(ready) => ready["status"] == "True",
            None => {
                let mut all = each(&pod["status"]["containerStatuses"]).peekable();
                all.peek().is_some() && all.all(|it| it["ready"] == true)
            }
        }
}

pub(crate) fn name(object: &Value) -> &str {
    object["metadata"]["name"].as_str().unwrap_or_default()
}

/// Whether a forward to `pod` goes on; else why not. `ready`: it must be ready for that.
pub(crate) fn unfit(pod: &Value, ready: bool) -> Option<String> {
    let name = name(pod);
    if is_going(pod) {
        return Some(format!("pod {name} is terminating"));
    }
    if !is_running(pod) {
        let phase = pod["status"]["phase"].as_str().unwrap_or("Unknown");
        return Some(format!("pod {name} is {}", masking::excerpt(phase, 40)));
    }
    (ready && !is_ready(pod)).then(|| format!("pod {name} isn't ready"))
}

pub(crate) fn pinned(pod: &Value, port: u16) -> Pinned {
    let uid = pod["metadata"]["uid"].as_str().unwrap_or_default();
    Pinned { pod: name(pod).to_owned(), uid: uid.to_owned(), port }
}

/// The pods behind a Service that take connections, by its `EndpointSlice`s.
pub(crate) fn in_slices(slices: &Value) -> Vec<String> {
    let endpoints = each(&slices["items"]).flat_map(|it| each(&it["endpoints"]));
    let takes =
        |it: &&Value| it["conditions"]["ready"] != false && it["conditions"]["terminating"] != true;
    named(endpoints.filter(takes))
}

/// The same by the older `Endpoints`: those that aren't ready have a list of their own.
pub(crate) fn in_endpoints(endpoints: &Value) -> Vec<String> {
    named(each(&endpoints["subsets"]).flat_map(|it| each(&it["addresses"])))
}

fn named<'a>(endpoints: impl Iterator<Item = &'a Value>) -> Vec<String> {
    let pods = endpoints.map(|it| &it["targetRef"]).filter(|it| it["kind"] == "Pod");
    let mut names: Vec<_> =
        pods.filter_map(|it| it["name"].as_str()).map(ToOwned::to_owned).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The one before goes before the others: what works isn't moved.
pub(crate) fn first(names: &mut [String], before: Option<&str>) {
    names.sort_by_key(|it| Some(&**it) != before);
}

/// The oldest of those that are ready, for it stays while newer ones come and go; or the one
/// before, if it is among them.
pub(crate) fn of_a_workload<'a>(pods: &'a Value, before: Option<&str>) -> Option<&'a Value> {
    let ready = each(&pods["items"]).filter(|it| is_ready(it));
    ready.min_by_key(|it| {
        let made = it["metadata"]["creationTimestamp"].as_str().unwrap_or_default();
        (Some(name(it)) != before, made, name(it))
    })
}

/// How a workload's pods are asked for. `None`: it can't be said whole.
pub(crate) fn selector(workload: &Value) -> Option<String> {
    let selector = serde_json::value::to_raw_value(&workload["spec"]["selector"]).ok()?;
    Selectors::of_object(&selector)?.label
}

/// The port of `service` as `pod` has it: `None` where the pod has none by that name.
pub(crate) fn behind(service: &Value, of: u16, pod: &Value) -> Option<u16> {
    let entry = each(&service["spec"]["ports"]).find(|it| port(&it["port"]) == Some(of))?;
    let target = &entry["targetPort"];
    if target.is_null() {
        return Some(of);
    }
    if let Some(number) = port(target) {
        return Some(number);
    }
    let ports = each(&pod["spec"]["containers"]).flat_map(|it| each(&it["ports"]));
    ports.filter(|it| it["name"] == *target).find_map(|it| port(&it["containerPort"]))
}

// When one that ended is started again.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backoff {
    failures: usize,
}

impl Backoff {
    const WAITS: [u64; 6] = [1, 2, 4, 8, 15, 30];
    /// One that ran for so long worked: what ended it is the first failure again.
    const WORKED: Duration = Duration::from_secs(30);
    pub const MOST: usize = 8;

    /// How long to wait after one that ran for that long. `None`: it is given up.
    pub fn next(&mut self, ran: Duration) -> Option<Duration> {
        if ran >= Self::WORKED {
            self.failures = 0;
        }
        self.failures += 1;
        let wait = Self::WAITS[(self.failures - 1).min(Self::WAITS.len() - 1)];
        (self.failures <= Self::MOST).then(|| Duration::from_secs(wait))
    }
}

// The port on this computer.

/// Why `port` can't be the near end; `taken` are the other forwards'. Asks the system, which
/// may take a moment.
pub fn unusable(port: u16, taken: &HashSet<u16>) -> Option<String> {
    match port {
        0 => Some("A port is 1 to 65535.".into()),
        1..1024 => Some("Ports under 1024 may need an administrator: pick one above.".into()),
        _ if taken.contains(&port) => Some(format!("Another forward listens on {port}.")),
        _ if is_used(port) => {
            Some(format!("Something on this computer listens on {port} already."))
        }
        _ => None,
    }
}

/// Who listens at all addresses doesn't keep others from one of them everywhere, and would
/// be hidden by a forward. A listener of our own at all of them would have a firewall ask.
fn is_used(port: u16) -> bool {
    let answers = |address: SocketAddr| {
        TcpStream::connect_timeout(&address, Duration::from_millis(150)).is_ok()
    };
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err()
        || answers((Ipv4Addr::LOCALHOST, port).into())
        || answers((Ipv6Addr::LOCALHOST, port).into())
}

/// The one that is wanted, if it is free; else any between 30000 and 39999.
pub fn free_port(wanted: Option<u16>, taken: &HashSet<u16>) -> Option<u16> {
    let random = RandomState::new();
    let any = (0..64_u64).map(|it| 30_000 + (random.hash_one(it) % 10_000) as u16);
    wanted.into_iter().chain(any).find(|it| unusable(*it, taken).is_none())
}

/// `8080:80`, as `kubectl` has it, or one number for both ends.
pub fn typed(text: &str) -> Result<(u16, u16), String> {
    let number = |it: &str| {
        let it = it.trim();
        let number = it.parse().ok().filter(|_| it.bytes().all(|it| it.is_ascii_digit()));
        number.filter(|it: &u16| *it > 0).ok_or_else(|| "A port is 1 to 65535.".to_owned())
    };
    match text.split_once(':') {
        Some((local, remote)) => Ok((number(local)?, number(remote)?)),
        None => number(text).map(|it| (it, it)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn target(to: To) -> Target {
        Target { to, namespace: "shop".into(), name: "web".into() }
    }

    fn pod(name: &str, made: &str, ready: bool) -> Value {
        let ready = if ready { "True" } else { "False" };
        json!({
            "metadata": {"name": name, "uid": name, "creationTimestamp": made},
            "spec": {"containers": [{"name": "web", "ports": [
                {"name": "http", "containerPort": 8080},
            ]}]},
            "status": {"phase": "Running", "conditions": [{"type": "Ready", "status": ready}]},
        })
    }

    #[test]
    fn what_can_be_forwarded_to() {
        for to in To::ALL {
            assert_eq!(Target::of(&target(to).place()), Some(target(to)));
        }
        let node = Place::new(Kind::new("", "v1", "nodes", false), "Node", None, "a");
        assert_eq!(Target::of(&node), None);
        assert_eq!(target(To::Service).to_string(), "svc/web");
        // A Service's pods aren't known by name before it is looked at.
        assert_eq!(target(To::Service).reviewed().name, "");
        assert_eq!(target(To::Pod).reviewed().name, "web");
    }

    #[test]
    fn ports_that_are_offered() {
        let service = json!({"spec": {"ports": [
            {"name": "http", "port": 80, "targetPort": "http"},
            {"port": 53, "protocol": "UDP"},
            {"port": 443, "targetPort": 8443},
            {"port": 90, "targetPort": 90},
        ]}});
        let all = Offered::all(&target(To::Service), &service);
        let said: Vec<_> = all.iter().map(ToString::to_string).collect();
        assert_eq!(said, ["80 (http) → http", "443 → 8443", "90"]);
        assert!(!all[0].is_https() && all[1].is_https());
        let spec = json!({"containers": [
            {"name": "web", "ports": [{"containerPort": 8080}]},
            {"name": "side", "ports": [{"containerPort": 8080}, {"containerPort": 9090}]},
        ]});
        let said = |to, object: Value| {
            Offered::all(&target(to), &object).iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        let wanted = ["8080 · web", "9090 · side"];
        assert_eq!(said(To::Pod, json!({"spec": spec})), wanted);
        assert_eq!(said(To::StatefulSet, json!({"spec": {"template": {"spec": spec}}})), wanted);
        assert!(said(To::Pod, json!({})).is_empty());
    }

    #[test]
    fn who_is_behind_a_service() {
        let endpoint = |name: &str, conditions: Value| json!({"conditions": conditions, "targetRef": {"kind": "Pod", "name": name}});
        let slices = json!({"items": [
            {"endpoints": [
                endpoint("b", json!({})),
                endpoint("not-ready", json!({"ready": false})),
                endpoint("going", json!({"ready": true, "terminating": true})),
                {"targetRef": {"kind": "Node", "name": "n"}},
            ]},
            {"endpoints": [endpoint("a", json!({"ready": true})), endpoint("b", json!({}))]},
        ]});
        let mut names = in_slices(&slices);
        assert_eq!(names, ["a", "b"]);
        first(&mut names, Some("b"));
        assert_eq!(names, ["b", "a"]);
        let old = json!({"subsets": [{
            "addresses": [{"targetRef": {"kind": "Pod", "name": "a"}}, {"ip": "10.0.0.1"}],
            "notReadyAddresses": [{"targetRef": {"kind": "Pod", "name": "b"}}],
        }]});
        assert_eq!(in_endpoints(&old), ["a"]);
    }

    #[test]
    fn a_services_port_is_another_in_the_pod() {
        let service = json!({"spec": {"ports": [
            {"port": 80, "targetPort": "http"},
            {"port": 81, "targetPort": 9090},
            {"port": 82},
            {"port": 83, "targetPort": "gone"},
        ]}});
        let pod = pod("a", "", true);
        let of = |port| behind(&service, port, &pod);
        assert_eq!(
            [of(80), of(81), of(82), of(83), of(84)],
            [Some(8080), Some(9090), Some(82), None, None]
        );
    }

    #[test]
    fn a_workloads_oldest_ready_pod_is_taken() {
        let pods = json!({"items": [
            pod("new", "2026-12-02T00:00:00Z", true),
            pod("oldest", "2026-11-01T00:00:00Z", false),
            pod("old", "2026-12-01T00:00:00Z", true),
        ]});
        let taken = |before| of_a_workload(&pods, before).map(name);
        assert_eq!(taken(None), Some("old"));
        assert_eq!(taken(Some("new")), Some("new"));
        assert_eq!(taken(Some("oldest")), Some("old"), "it isn't ready any more");
        let of = |it: Value| selector(&json!({"spec": {"selector": it}}));
        assert_eq!(of(json!({"matchLabels": {"app": "web"}})).as_deref(), Some("app=web"));
        assert_eq!(of(json!({})), None, "that would be everybody's");
    }

    #[test]
    fn why_a_pod_is_unfit() {
        let mut one = pod("a", "", false);
        assert_eq!(unfit(&one, false), None);
        assert_eq!(unfit(&one, true).as_deref(), Some("pod a isn't ready"));
        one["status"]["phase"] = "Pending".into();
        assert_eq!(unfit(&one, false).as_deref(), Some("pod a is Pending"));
        one["metadata"]["deletionTimestamp"] = "2026-12-01T00:00:00Z".into();
        assert_eq!(unfit(&one, false).as_deref(), Some("pod a is terminating"));
    }

    #[test]
    fn it_waits_longer_and_gives_up() {
        let mut backoff = Backoff::default();
        let mut waits = Vec::new();
        while let Some(wait) = backoff.next(Duration::ZERO) {
            waits.push(wait.as_secs());
        }
        assert_eq!(waits, [1, 2, 4, 8, 15, 30, 30, 30]);
        assert_eq!(backoff.next(Duration::from_secs(30)), Some(Duration::from_secs(1)));
    }

    #[test]
    fn a_port_somebody_has_isnt_taken() {
        let none = HashSet::new();
        let theirs = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = theirs.local_addr().unwrap().port();
        assert!(unusable(port, &none).unwrap().contains("Something on this computer"));
        let free = free_port(Some(port), &none).unwrap();
        assert!((30_000..40_000).contains(&free));
        assert_eq!(free_port(Some(free), &none), Some(free));
        assert!(unusable(free, &HashSet::from([free])).unwrap().contains("Another forward"));
        assert!(unusable(80, &none).is_some() && unusable(0, &none).is_some());
    }

    #[test]
    fn ports_as_they_are_typed() {
        assert_eq!(typed(" 8080 "), Ok((8080, 8080)));
        assert_eq!(typed("8080:80"), Ok((8080, 80)));
        for wrong in ["", "a", "0", "+80", "70000", "8080:", ":80", "1:2:3"] {
            assert!(typed(wrong).is_err(), "{wrong}");
        }
    }
}
