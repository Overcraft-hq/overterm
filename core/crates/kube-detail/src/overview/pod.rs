//! A pod, and what its spec or a workload's template sets: each container's resources,
//! probes, command and security, its environment, its mounts, then the volumes and where it
//! may be scheduled. A Secret that is named there is a link, and is read by nobody.

use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::masked;
use serde_json::Value;

use super::{Item, Overview, Section, Tone, amounts};
use crate::object::{Link, count, each, is_empty, map, plural, said, text, texts, whole};

/// How the title ends of the part that has a container's environment.
pub const ENVIRONMENT: &str = " · environment";

/// What a container waits for that doesn't pass by itself.
const BAD: [&str; 6] = [
    "CrashLoopBackOff",
    "ImagePullBackOff",
    "ErrImagePull",
    "CreateContainerConfigError",
    "InvalidImageName",
    "RunContainerError",
];

impl Overview {
    pub(super) fn pod(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let phase = text(&status["phase"]).unwrap_or("Unknown");
        self.fact(Item::new("Phase", phase).tone(match phase {
            "Running" | "Succeeded" => Tone::Good,
            "Failed" => Tone::Bad,
            _ => Tone::Waiting,
        }));
        if let Some(reason) = text(&status["reason"]) {
            let detail = text(&status["message"]);
            self.fact(Item::new("Reason", reason).tone(Tone::Bad).detail(detail));
        }
        self.fact(match text(&spec["nodeName"]) {
            Some(node) => Item::new("Node", node).link(Some(Link::new("v1", "Node", None, node))),
            None => Item::new("Node", "not scheduled yet").tone(Tone::Waiting),
        });
        let mut ips: Vec<_> = each(&status["podIPs"]).filter_map(|it| it["ip"].as_str()).collect();
        if ips.is_empty() {
            ips.extend(text(&status["podIP"]));
        }
        if !ips.is_empty() {
            let label = if ips.len() > 1 { "Pod IPs" } else { "Pod IP" };
            self.fact(Item::new(label, ips.join(", ")).mono());
        }
        if let Some(host) = text(&status["hostIP"]) {
            self.fact(Item::new("Host IP", host).mono());
        }
        self.fact_of("QoS", &status["qosClass"]);
        self.fact_of("Service account", &spec["serviceAccountName"]);
        self.fact_of("Priority class", &spec["priorityClassName"]);
        self.fact_of("Restart policy", &spec["restartPolicy"]);
        for (title, containers, statuses) in [
            ("Init containers", "initContainers", "initContainerStatuses"),
            ("Containers", "containers", "containerStatuses"),
            ("Ephemeral containers", "ephemeralContainers", "ephemeralContainerStatuses"),
        ] {
            let of = |container: &Value| {
                let name = &container["name"];
                container_now(container, each(&status[statuses]).find(|it| it["name"] == *name))
            };
            self.section_of(title, each(&spec[containers]).map(of).collect());
        }
        // A container that ended before the others began listens no more.
        let sidecars = each(&spec["initContainers"]).filter(|it| it["restartPolicy"] == "Always");
        let ports = sidecars.chain(each(&spec["containers"])).flat_map(|container| {
            let of = |port: &Value| {
                let number = said(&port["containerPort"]);
                let words = format!("{number}/{}", text(&port["protocol"]).unwrap_or("TCP"));
                let label = text(&port["name"]).unwrap_or("port");
                Item::new(label, words).mono().detail(text(&container["name"])).port(port)
            };
            each(&container["ports"]).map(of).collect::<Vec<_>>()
        });
        self.section_of("Ports", ports.collect());
        self.sections.extend(configuration(spec, object["metadata"]["namespace"].as_str()));
    }
}

/// Its state, its restarts, how it last ended; its image under them.
pub(crate) fn container_now(spec: &Value, status: Option<&Value>) -> Item {
    let name = said(&spec["name"]);
    let image = text(&spec["image"]).or_else(|| text(&status?["image"])).unwrap_or("").to_owned();
    let item = |value: String, tone| Item {
        is_detail_mono: true,
        ..Item::new(name, value).tone(tone).detail(Some(image))
    };
    let Some(status) = status else { return item("no status yet".into(), Tone::Waiting) };
    let state = &status["state"];
    let (mut parts, mut tone) = (Vec::new(), Tone::Waiting);
    if state["waiting"].is_object() {
        let reason = text(&state["waiting"]["reason"]).unwrap_or("Waiting");
        if BAD.contains(&reason) {
            tone = Tone::Bad;
        }
        parts.push(reason.to_owned());
    } else if state["terminated"].is_object() {
        let ended = &state["terminated"];
        let code = count(&ended["exitCode"]);
        parts.push(format!(
            "Terminated: {} (exit {code})",
            text(&ended["reason"]).unwrap_or("exit")
        ));
        tone = if code == 0 { Tone::Dim } else { Tone::Bad };
    } else if state["running"].is_object() {
        let is_ready = status["ready"] == true;
        parts.push(if is_ready { "Running, ready" } else { "Running, not ready" }.to_owned());
        tone = if is_ready { Tone::Good } else { Tone::Waiting };
    }
    let restarts = count(&status["restartCount"]);
    if restarts > 0 {
        parts.push(plural(restarts as usize, "restart"));
    }
    let last = &status["lastState"]["terminated"];
    if last.is_object() {
        let code = whole(&last["exitCode"]).map(|it| format!(" (exit {it})")).unwrap_or_default();
        parts.push(format!("last: {}{code}", text(&last["reason"]).unwrap_or("exited")));
        if tone == Tone::Good && restarts > 0 {
            tone = Tone::Waiting;
        }
    }
    item(parts.join(" · "), tone)
}

/// `namespace`: where the Secrets, ConfigMaps and claims it names are.
pub(super) fn configuration(spec: &Value, namespace: Option<&str>) -> Vec<Section> {
    let mut sections = Vec::new();
    for (key, role) in [("initContainers", " (init)"), ("containers", "")] {
        for container in each(&spec[key]) {
            let name = format!("{}{role}", said(&container["name"]));
            sections.extend([
                Section::new(format!("{name} · configuration"), settings(container)),
                Section::folded(format!("{name}{ENVIRONMENT}"), environment(container, namespace)),
                Section::folded(
                    format!("{name} · mounts"),
                    mounts(container, &spec["volumes"], namespace),
                ),
            ]);
        }
    }
    let volumes = each(&spec["volumes"]).map(|it| volume(it, namespace)).collect();
    sections.push(Section::folded("Volumes", volumes));
    sections.push(Section::new("Scheduling", scheduling(spec)));
    sections.retain(|it| !it.items.is_empty());
    sections
}

fn command(words: &Value) -> String {
    let words: Vec<_> = texts(words).into_iter().map(Into::into).collect();
    mask_arguments(&words).join(" ")
}

fn settings(container: &Value) -> Vec<Item> {
    let mut items = Vec::new();
    for (key, label) in [("requests", "Requests"), ("limits", "Limits")] {
        items.push(match amounts(&container["resources"][key]) {
            none if none.is_empty() => Item::new(label, "none").tone(Tone::Dim),
            amounts => Item::new(label, amounts),
        });
    }
    for (key, label) in [
        ("livenessProbe", "Liveness"),
        ("readinessProbe", "Readiness"),
        ("startupProbe", "Startup"),
    ] {
        if container[key].is_object() {
            items.push(Item::new(label, probe(&container[key])));
        }
    }
    for (key, label) in [("command", "Command"), ("args", "Arguments")] {
        let words = command(&container[key]);
        if !words.is_empty() {
            items.push(Item::new(label, words).mono());
        }
    }
    items.extend(text(&container["workingDir"]).map(|it| Item::new("Working folder", it).mono()));
    items.extend(text(&container["imagePullPolicy"]).map(|it| Item::new("Image pull", it)));
    items.extend(text(&container["restartPolicy"]).map(|it| Item::new("Restart policy", it)));
    let security = &container["securityContext"];
    if !security["runAsUser"].is_null() {
        items.push(Item::new("Runs as user", said(&security["runAsUser"])));
    }
    let loose = held(
        security,
        &[("privileged", "privileged"), ("allowPrivilegeEscalation", "may gain privileges")],
    );
    if !loose.is_empty() {
        items.push(Item::new("Security", loose).tone(Tone::Waiting));
    }
    let added = texts(&security["capabilities"]["add"]);
    if !added.is_empty() {
        items.push(Item::new("Capabilities", added.join(", ")));
    }
    items
}

/// The words of those fields that are true.
fn held(of: &Value, fields: &[(&str, &str)]) -> String {
    let held: Vec<_> = fields.iter().filter(|it| of[it.0] == true).map(|it| it.1).collect();
    held.join(", ")
}

/// `HTTP GET :8080/healthz, every 10s, timeout 1s, 3 failures`.
fn probe(probe: &Value) -> String {
    let port = |of: &Value| if of["port"].is_null() { "?".to_owned() } else { said(&of["port"]) };
    let (http, tcp, grpc) = (&probe["httpGet"], &probe["tcpSocket"], &probe["grpc"]);
    let what = if http.is_object() {
        format!("HTTP GET :{}{}", port(http), text(&http["path"]).unwrap_or("/"))
    } else if tcp.is_object() {
        format!("TCP :{}", port(tcp))
    } else if probe["exec"].is_object() {
        format!("exec {}", command(&probe["exec"]["command"]))
    } else if grpc.is_object() {
        format!("gRPC :{}", port(grpc))
    } else {
        "?".to_owned()
    };
    let or = |key: &str, usual| whole(&probe[key]).unwrap_or(usual);
    let after = match or("initialDelaySeconds", 0) {
        delay if delay > 0 => format!(", after {delay}s"),
        _ => String::new(),
    };
    format!(
        "{what}{after}, every {}s, timeout {}s, {} failures",
        or("periodSeconds", 10),
        or("timeoutSeconds", 1),
        or("failureThreshold", 3)
    )
}

fn link(kind: &str, name: &Value, namespace: Option<&str>) -> Option<Link> {
    Some(Link::new("v1", kind, namespace, text(name)?))
}

/// `Secret web-db`, a link to it.
fn named(label: &str, kind: &str, name: &Value, namespace: Option<&str>) -> Item {
    Item::new(label, format!("{kind} {}", said(name))).link(link(kind, name, namespace))
}

fn environment(container: &Value, namespace: Option<&str>) -> Vec<Item> {
    let mut items = Vec::new();
    for source in each(&container["envFrom"]) {
        let prefix = text(&source["prefix"]).map(|it| format!("prefix {it}"));
        for (key, kind) in [("secretRef", "Secret"), ("configMapRef", "ConfigMap")] {
            if source[key].is_object() {
                let item = named("every key of", kind, &source[key]["name"], namespace);
                items.push(item.detail(prefix.clone()));
            }
        }
    }
    let one = |entry: &Value| {
        let (name, from) = (said(&entry["name"]), &entry["valueFrom"]);
        for (key, kind) in [("secretKeyRef", "Secret"), ("configMapKeyRef", "ConfigMap")] {
            if from[key].is_object() {
                let detail = format!("key {}", said(&from[key]["key"]));
                return named(&name, kind, &from[key]["name"], namespace).detail(Some(detail));
            }
        }
        if from["fieldRef"].is_object() {
            let path = said(&from["fieldRef"]["fieldPath"]);
            return Item::new(name, format!("field {path}")).tone(Tone::Dim);
        }
        if from["resourceFieldRef"].is_object() {
            return Item::new(name, said(&from["resourceFieldRef"]["resource"])).tone(Tone::Dim);
        }
        if !is_empty(from) {
            return Item::new(name, "from elsewhere").tone(Tone::Dim);
        }
        match text(&entry["value"]) {
            Some(value) => {
                let value = masked(&name, value);
                Item::new(name, value).mono()
            }
            None => Item::new(name, "empty").tone(Tone::Dim),
        }
    };
    items.extend(each(&container["env"]).map(one));
    items
}

fn mounts(container: &Value, volumes: &Value, namespace: Option<&str>) -> Vec<Item> {
    let one = |mount: &Value| {
        let name = said(&mount["name"]);
        let held = each(volumes).find(|it| it["name"] == mount["name"]);
        let item = held.map_or_else(|| Item::new("", &name), |it| volume(it, namespace));
        let mut detail = name.clone();
        if mount["readOnly"] == true {
            detail += " · read-only";
        }
        if let Some(only) = text(&mount["subPath"]).or_else(|| text(&mount["subPathExpr"])) {
            detail = format!("{detail} · only {only}");
        }
        Item { label: said(&mount["mountPath"]), detail: Some(detail), ..item }
    };
    each(&container["volumeMounts"]).map(one).collect()
}

/// By what it holds; of a sort that isn't told apart, by that sort's own name.
fn volume(volume: &Value, namespace: Option<&str>) -> Item {
    let name = said(&volume["name"]);
    let is = |key: &str| volume[key].is_object();
    if is("secret") {
        return named(&name, "Secret", &volume["secret"]["secretName"], namespace);
    }
    if is("configMap") {
        return named(&name, "ConfigMap", &volume["configMap"]["name"], namespace);
    }
    if is("persistentVolumeClaim") {
        let claim = &volume["persistentVolumeClaim"]["claimName"];
        let link = link("PersistentVolumeClaim", claim, namespace);
        return Item::new(name, format!("Claim {}", said(claim))).link(link);
    }
    if is("emptyDir") {
        let empty = &volume["emptyDir"];
        let mut value = "Empty folder".to_owned();
        if let Some(medium) = text(&empty["medium"]) {
            value = format!("{value} · {medium}");
        }
        if !empty["sizeLimit"].is_null() {
            value = format!("{value} · up to {}", said(&empty["sizeLimit"]));
        }
        return Item::new(name, value);
    }
    if is("hostPath") {
        let path = format!("Node's {}", said(&volume["hostPath"]["path"]));
        return Item::new(name, path).tone(Tone::Waiting).mono();
    }
    if is("projected") {
        let source = |(key, value): (&String, &Value)| match key.as_str() {
            "secret" => format!("Secret {}", said(&value["name"])),
            "configMap" => format!("ConfigMap {}", said(&value["name"])),
            "serviceAccountToken" => "service account token".to_owned(),
            "downwardAPI" => "the pod's fields".to_owned(),
            key => key.to_owned(),
        };
        let sources = each(&volume["projected"]["sources"]).flat_map(|it| map(it).map(source));
        return Item::new(name, sources.collect::<Vec<_>>().join(", "));
    }
    let sort = map(volume).map(|it| it.0.as_str()).filter(|it| *it != "name").min();
    Item::new(name, sort.unwrap_or("empty"))
}

fn scheduling(spec: &Value) -> Vec<Item> {
    let mut items = Vec::new();
    let mut nodes: Vec<_> =
        map(&spec["nodeSelector"]).map(|(key, value)| format!("{key}={}", said(value))).collect();
    nodes.sort_unstable();
    if !nodes.is_empty() {
        items.push(Item::new("Node selector", nodes.join(", ")).mono());
    }
    for (key, label) in [
        ("nodeAffinity", "Node affinity"),
        ("podAffinity", "Pod affinity"),
        ("podAntiAffinity", "Pod anti-affinity"),
    ] {
        let rules = &spec["affinity"][key];
        let required = &rules["requiredDuringSchedulingIgnoredDuringExecution"];
        let must = each(required).chain(each(&required["nodeSelectorTerms"])).count();
        let should = each(&rules["preferredDuringSchedulingIgnoredDuringExecution"]).count();
        let words: Vec<_> = [(must, "required"), (should, "preferred")]
            .into_iter()
            .filter(|it| it.0 > 0)
            .map(|(count, word)| format!("{count} {word}"))
            .collect();
        if !words.is_empty() {
            items.push(Item::new(label, words.join(", ")));
        }
    }
    for toleration in each(&spec["tolerations"]) {
        let (key, seconds) = (text(&toleration["key"]), &toleration["tolerationSeconds"]);
        // The server gives every pod these two, for a node that is gone.
        if matches!(key, Some("node.kubernetes.io/not-ready" | "node.kubernetes.io/unreachable"))
            && !seconds.is_null()
        {
            continue;
        }
        let mut words = key.unwrap_or("every taint").to_owned();
        if let Some(value) = text(&toleration["value"]) {
            words = format!("{words}={value}");
        }
        if let Some(effect) = text(&toleration["effect"]) {
            words = format!("{words}:{effect}");
        }
        let detail = (!seconds.is_null()).then(|| format!("for {} s", said(seconds)));
        items.push(Item::new("Tolerates", words).mono().detail(detail));
    }
    for spread in each(&spec["topologySpreadConstraints"]) {
        let detail = format!(
            "at most {} apart · {}",
            said(&spread["maxSkew"]),
            said(&spread["whenUnsatisfiable"])
        );
        let item = Item::new("Spread over", said(&spread["topologyKey"])).mono();
        items.push(item.detail(Some(detail)));
    }
    let shared =
        held(spec, &[("hostNetwork", "network"), ("hostPID", "processes"), ("hostIPC", "IPC")]);
    if !shared.is_empty() {
        items.push(Item::new("Shares the node's", shared).tone(Tone::Waiting));
    }
    if let Some(grace) = whole(&spec["terminationGracePeriodSeconds"]) {
        items.push(Item::new("Time to stop", format!("{grace} s")));
    }
    items
}
