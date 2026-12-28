//! Nodes, namespaces, and what a namespace may use.

use overterm_kube_metrics::quantity;
use serde_json::Value;

use super::{Item, Overview, Tone, network};
use crate::object::{count, each, map, said, selector, text, texts, whole};

impl Overview {
    pub(super) fn node(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let labels = &object["metadata"]["labels"];
        let ready = each(&status["conditions"]).find(|it| it["type"] == "Ready");
        let ready = ready.and_then(|it| text(&it["status"])).unwrap_or("Unknown");
        let tone = if ready == "True" { Tone::Good } else { Tone::Bad };
        self.fact(Item::new("Ready", ready).tone(tone));
        if spec["unschedulable"] == true {
            self.fact(Item::new("Scheduling", "cordoned").tone(Tone::Waiting));
        }
        let roles = network::roles(labels).join(", ");
        self.fact(Item::new("Roles", if roles.is_empty() { "<none>".into() } else { roles }));
        let info = &status["nodeInfo"];
        self.fact_of("Version", &info["kubeletVersion"]);
        for (label, keys) in [
            (
                "Instance type",
                ["node.kubernetes.io/instance-type", "beta.kubernetes.io/instance-type"],
            ),
            ("Node group", ["eks.amazonaws.com/nodegroup", "karpenter.sh/nodepool"]),
        ] {
            if let Some(value) = keys.iter().find_map(|it| text(&labels[*it])) {
                self.fact(Item::new(label, value));
            }
        }
        let mut system = Vec::new();
        for (label, key) in [
            ("OS image", "osImage"),
            ("Kernel", "kernelVersion"),
            ("Runtime", "containerRuntimeVersion"),
            ("Architecture", "architecture"),
        ] {
            system.extend(text(&info[key]).map(|it| Item::new(label, it)));
        }
        system
            .extend(each(&status["addresses"]).filter_map(|it| {
                Some(Item::new(text(&it["type"])?, text(&it["address"])?).mono())
            }));
        let provider = text(&spec["providerID"]);
        system.extend(provider.map(|it| Item::new("Provider ID", it).tone(Tone::Dim).mono()));
        self.section_of("System", system);

        let (capacity, allocatable) = (&status["capacity"], &status["allocatable"]);
        let mut names: Vec<_> = map(capacity).chain(map(allocatable)).map(|it| it.0).collect();
        let first = ["cpu", "memory", "pods", "ephemeral-storage"];
        names.sort_unstable_by_key(|name| {
            (first.iter().position(|it| it == name).unwrap_or(first.len()), *name)
        });
        names.dedup();
        let resource = |name: &String| {
            let amounts = format!("{} · {}", said(&capacity[name]), said(&allocatable[name]));
            Item::new(name, amounts).mono()
        };
        self.section_of("Capacity · allocatable", names.into_iter().map(resource).collect());
        let taint = |taint: &Value| {
            let value = text(&taint["value"]).map(|it| format!("={it}")).unwrap_or_default();
            let item = Item::new(format!("{}{value}", said(&taint["key"])), said(&taint["effect"]));
            item.tone(Tone::Waiting).mono()
        };
        self.section_of("Taints", each(&spec["taints"]).map(taint).collect());
    }

    pub(super) fn namespace(&mut self, object: &Value) {
        let phase = text(&object["status"]["phase"]).unwrap_or("Active");
        let tone = if phase == "Active" { Tone::Good } else { Tone::Waiting };
        self.fact(Item::new("Status", phase).tone(tone));
    }

    /// What is used of what may be: the limits as the server holds everyone to them, and
    /// before it has counted, as they were written.
    pub(super) fn quota(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let hard = if status["hard"].is_object() { &status["hard"] } else { &spec["hard"] };
        let mut lines: Vec<_> = map(hard).map(|(name, most)| limit(name, most, status)).collect();
        lines.sort_by(|a, b| a.label.cmp(&b.label));
        let is_full = |it: &&Item| it.tone == Tone::Bad;
        let full: Vec<_> = lines.iter().filter(is_full).map(|it| it.label.clone()).collect();
        self.fact(if !status["used"].is_object() {
            Item::new("Usage", "not counted yet").tone(Tone::Waiting)
        } else if full.is_empty() {
            Item::new("Usage", "within every limit").tone(Tone::Good)
        } else {
            let detail = Some("what needs more of it is refused");
            Item::new("Exhausted", full.join(", ")).tone(Tone::Bad).detail(detail)
        });
        let scopes = texts(&spec["scopes"]);
        if !scopes.is_empty() {
            self.fact(Item::new("Scopes", scopes.join(", ")));
        }
        let scope = |of: &Value| {
            let values = texts(&of["values"]).join(",");
            let values = if values.is_empty() { values } else { format!(" ({values})") };
            Some(format!("{} {}{values}", text(&of["scopeName"])?, said(&of["operator"])))
        };
        let scopes: Vec<_> =
            each(&spec["scopeSelector"]["matchExpressions"]).filter_map(scope).collect();
        if !scopes.is_empty() {
            self.fact(Item::new("Scope selector", scopes.join("; ")).mono());
        }
        self.section_of("Used of its limits", lines);
    }

    pub(super) fn limit_range(&mut self, object: &Value) {
        let limits: Vec<_> = each(&object["spec"]["limits"]).collect();
        self.fact(Item::new("Limits", limits.len().to_string()));
        for (at, limit) in limits.into_iter().enumerate() {
            let mut items: Vec<Item> = Vec::new();
            for (key, words) in [
                ("default", "default limit"),
                ("defaultRequest", "default request"),
                ("min", "min"),
                ("max", "max"),
                ("maxLimitRequestRatio", "limit/request at most"),
            ] {
                for (name, value) in map(&limit[key]) {
                    let words = format!("{words} {}", said(value));
                    match items.iter_mut().find(|it| it.label == *name) {
                        Some(item) => item.value = format!("{} · {words}", item.value),
                        None => items.push(Item::new(name, words).mono()),
                    }
                }
            }
            items.sort_by(|a, b| a.label.cmp(&b.label));
            if items.is_empty() {
                items.push(Item::new("None", "").tone(Tone::Dim));
            }
            let sort = text(&limit["type"]).map_or_else(|| format!("Limit {}", at + 1), Into::into);
            self.section_of(format!("{sort} limits"), items);
        }
    }

    pub(super) fn disruption_budget(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let expected = whole(&status["expectedPods"]);
        if let Some(allowed) = whole(&status["disruptionsAllowed"]) {
            let is_none = allowed == 0 && expected.unwrap_or(0) > 0;
            let detail = is_none.then_some("a node with one of its pods can't be drained now");
            let tone = if is_none { Tone::Bad } else { Tone::Good };
            let item = Item::new("Disruptions allowed", allowed.to_string());
            self.fact(item.tone(tone).detail(detail));
        }
        if let Some(healthy) = whole(&status["currentHealthy"]) {
            let expected = expected.map_or_else(|| "?".into(), |it| it.to_string());
            let needed = whole(&status["desiredHealthy"]).map(|it| format!(", {it} needed"));
            let needed = needed.unwrap_or_default();
            self.fact(Item::new("Healthy", format!("{healthy} of {expected}{needed}")));
        }
        for (label, key) in
            [("Min available", "minAvailable"), ("Max unavailable", "maxUnavailable")]
        {
            if !spec[key].is_null() {
                self.fact(Item::new(label, said(&spec[key])));
            }
        }
        self.fact_of("Unhealthy pods", &spec["unhealthyPodEvictionPolicy"]);
        self.pods = selector(&spec["selector"]).map(|_| spec["selector"].clone());
    }

    /// What it scales, between which bounds, each number now against its target, and how
    /// fast it may go.
    pub(super) fn autoscaler(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let target = &spec["scaleTargetRef"];
        if let (Some(kind), Some(name)) = (text(&target["kind"]), text(&target["name"])) {
            let version = text(&target["apiVersion"]).unwrap_or("apps/v1");
            let namespace = object["metadata"]["namespace"].as_str();
            let link = crate::object::Link::new(version, kind, namespace, name);
            self.fact(Item::new("Scales", format!("{kind} {name}")).link(Some(link)));
        }
        let (now, next) = (count(&status["currentReplicas"]), count(&status["desiredReplicas"]));
        let bounds = (whole(&spec["minReplicas"]).unwrap_or(1), count(&spec["maxReplicas"]));
        let item = if now == next {
            Item::new("Replicas", now.to_string()).tone(Tone::Good)
        } else {
            Item::new("Replicas", format!("{now}, going to {next}")).tone(Tone::Waiting)
        };
        self.fact(item.detail(Some(format!("between {} and {}", bounds.0, bounds.1))));
        let is_held = each(&status["conditions"])
            .any(|it| it["type"] == "ScalingLimited" && it["status"] == "True");
        if is_held {
            let words = "by its bounds: it would scale further";
            self.fact(Item::new("Held back", words).tone(Tone::Waiting));
        }
        let currents: Vec<_> = each(&status["currentMetrics"])
            .filter_map(|it| Some((measured(it)?, amount(it, "current"))))
            .collect();
        let metric = |metric: &Value| {
            let name = measured(metric)?;
            let now = currents.iter().find(|it| it.0 == name).and_then(|it| it.1.clone());
            let tone = if now.is_none() { Tone::Waiting } else { Tone::Plain };
            let now = now.unwrap_or_else(|| "not read".into());
            let wanted = amount(metric, "target").unwrap_or_else(|| "no target".into());
            Some(Item::new(name, format!("{now} of {wanted}")).tone(tone))
        };
        let metrics = each(&spec["metrics"]).filter_map(metric).collect();
        self.section_of("Metrics, now of target", metrics);
        let mut speeds = Vec::new();
        for (key, label) in [("scaleUp", "Up"), ("scaleDown", "Down")] {
            let rules = &spec["behavior"][key];
            let policy = |policy: &Value| {
                let of = if policy["type"] == "Percent" { "%" } else { " pods" };
                format!("{}{of} every {} s", said(&policy["value"]), said(&policy["periodSeconds"]))
            };
            let mut words: Vec<_> = each(&rules["policies"]).map(policy).collect();
            if rules["selectPolicy"] == "Disabled" {
                words = vec!["never".into()];
            }
            if let Some(steady) = whole(&rules["stabilizationWindowSeconds"]) {
                words.push(format!("steady for {steady} s first"));
            }
            if !words.is_empty() {
                speeds.push(Item::new(label, words.join(" · ")));
            }
        }
        self.section_of("How fast", speeds);
    }
}

fn limit(name: &str, most: &Value, status: &Value) -> Item {
    let (most, used) = (said(most), &status["used"][name]);
    let used = (!used.is_null()).then(|| said(used));
    let of = |amount: &str| quantity::read(amount);
    let share = used.as_deref().and_then(of).zip(of(&most).filter(|it| *it > 0.0));
    let share = share.map(|(used, most)| used / most).filter(|it| it.is_finite());
    let percent = share.map(|it| format!(" · {:.0}%", it * 100.0)).unwrap_or_default();
    let used = used.unwrap_or_else(|| "not counted".into());
    let tone = match share {
        Some(share) if share >= 1.0 => Tone::Bad,
        Some(share) if share >= 0.9 => Tone::Waiting,
        _ => Tone::Plain,
    };
    let item = Item::new(name, format!("{used} of {most}{percent}")).tone(tone).mono();
    Item { fraction: share, ..item }
}

/// The part of an autoscaler's metric that its type names: `resource` of a `Resource`.
fn part(metric: &Value) -> Option<&Value> {
    let sort = text(&metric["type"])?;
    let mut signs = sort.chars();
    let key = signs.next()?.to_ascii_lowercase().to_string() + signs.as_str();
    metric.get(&key)
}

fn measured(metric: &Value) -> Option<&str> {
    let part = part(metric)?;
    text(&part["name"]).or_else(|| text(&part["metric"]["name"])).or_else(|| text(&metric["type"]))
}

fn amount(metric: &Value, side: &str) -> Option<String> {
    let of = &part(metric)?[side];
    if let Some(percent) = whole(&of["averageUtilization"]) {
        return Some(format!("{percent}%"));
    }
    text(&of["averageValue"]).or_else(|| text(&of["value"])).map(Into::into)
}
