//! What runs pods: how many there are of how many, how far the rollout is, what a Job did.

use overterm_kube_rows::time::said as lasted;
use serde_json::Value;

use super::{Item, Overview, Tone, pod};
use crate::object::{Link, ago, count, each, said, selector, text, time, whole};
use crate::rollout::{Rollout, State};

impl Overview {
    pub(super) fn workload(&mut self, object: &Value, kind: &str) {
        let (metadata, spec, status) = (&object["metadata"], &object["spec"], &object["status"]);
        let namespace = metadata["namespace"].as_str();
        let is_daemon = kind == "DaemonSet";
        let (wanted, ready) = if is_daemon {
            (count(&status["desiredNumberScheduled"]), count(&status["numberReady"]))
        } else {
            (whole(&spec["replicas"]).unwrap_or(1), count(&status["readyReplicas"]))
        };
        let tone = if ready < wanted { Tone::Waiting } else { Tone::Good };
        self.fact(Item::new("Replicas", format!("{ready}/{wanted} ready")).tone(tone));

        let number = |label, key: &str| Item::new(label, count(&status[key]).to_string());
        let mut replicas = vec![Item::new("Desired", wanted.to_string())];
        if is_daemon {
            replicas.push(number("Current", "currentNumberScheduled"));
        }
        replicas.push(Item::new("Ready", ready.to_string()).tone(tone));
        match kind {
            "DaemonSet" => replicas.push(number("Updated", "updatedNumberScheduled")),
            "ReplicaSet" => {}
            _ => replicas.push(number("Updated", "updatedReplicas")),
        }
        if kind == "StatefulSet" {
            replicas.push(number("Current", "currentReplicas"));
        }
        let available = if is_daemon { "numberAvailable" } else { "availableReplicas" };
        replicas.push(number("Available", available));
        for (label, key, tone) in [
            ("Misscheduled", "numberMisscheduled", Tone::Bad),
            ("Unavailable", "unavailableReplicas", Tone::Waiting),
        ] {
            if count(&status[key]) > 0 && is_daemon == (tone == Tone::Bad) {
                replicas.push(number(label, key).tone(tone));
            }
        }
        self.section_of("Replicas", replicas);

        self.rollout = Rollout::of(object, kind);
        if let Some(rollout) = &self.rollout {
            let tone = match rollout.state {
                State::Complete => Tone::Good,
                State::Stuck => Tone::Bad,
                State::NotTracked => Tone::Dim,
                State::Progressing | State::WaitingForSpec | State::Paused => Tone::Waiting,
            };
            let item = Item::new("Rollout", &rollout.words).tone(tone);
            self.fact(item);
        }
        self.fact_of("Revision", &metadata["annotations"]["deployment.kubernetes.io/revision"]);

        let mut shape = Vec::new();
        let strategy =
            if spec["strategy"].is_object() { &spec["strategy"] } else { &spec["updateStrategy"] };
        if let Some(name) = text(&strategy["type"]) {
            let mut words = name.to_owned();
            for key in ["maxSurge", "maxUnavailable", "partition"] {
                let value = &strategy["rollingUpdate"][key];
                if !value.is_null() {
                    words = format!("{words} · {key} {}", said(value));
                }
            }
            shape.push(Item::new("Strategy", words));
        }
        if spec["paused"] == true {
            shape.push(Item::new("Paused", "yes").tone(Tone::Waiting));
        }
        if let Some(service) = text(&spec["serviceName"]) {
            let link = Link::new("v1", "Service", namespace, service);
            shape.push(Item::new("Service", service).link(Some(link)));
        }
        shape.extend(text(&spec["podManagementPolicy"]).map(|it| Item::new("Pod management", it)));
        let seconds = |label, key: &str| {
            Some(Item::new(label, format!("{} s", whole(&spec[key]).filter(|it| *it > 0)?)))
        };
        shape.extend(seconds("Progress deadline", "progressDeadlineSeconds"));
        shape.extend(seconds("Min ready", "minReadySeconds"));
        shape.extend(
            whole(&spec["revisionHistoryLimit"])
                .map(|it| Item::new("Revisions kept", it.to_string())),
        );
        let selector = selector(&spec["selector"]);
        let picks = selector.is_some();
        shape.extend(selector.map(|it| Item::new("Selector", it).mono()));
        let template = &spec["template"]["spec"];
        shape.extend(
            each(&template["containers"])
                .map(|it| Item::new("Image", said(&it["image"])).mono().detail(text(&it["name"]))),
        );
        self.section_of("Spec", shape);
        self.sections.extend(pod::configuration(template, namespace));
        self.pods = picks.then(|| spec["selector"].clone());
    }

    pub(super) fn job(&mut self, object: &Value, now: i64) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let ended = each(&status["conditions"])
            .filter(|it| it["status"] == "True")
            .filter_map(|it| it["type"].as_str())
            .find(|it| matches!(*it, "Complete" | "Failed"));
        let state = ended.unwrap_or(if spec["suspend"] == true { "Suspended" } else { "Running" });
        self.fact(Item::new("Status", state).tone(match state {
            "Complete" => Tone::Good,
            "Failed" => Tone::Bad,
            _ => Tone::Waiting,
        }));
        let (succeeded, failed) = (count(&status["succeeded"]), count(&status["failed"]));
        let wanted = whole(&spec["completions"]).unwrap_or(1);
        self.fact(Item::new("Completions", format!("{succeeded}/{wanted}")));
        let number = |label, count: i64| Item::new(label, count.to_string());
        let mut counts = vec![
            number("Active", count(&status["active"])),
            number("Succeeded", succeeded),
            number("Failed", failed).tone_if(failed > 0, Tone::Bad),
        ];
        counts.extend(whole(&spec["parallelism"]).map(|it| number("Parallelism", it)));
        counts.extend(whole(&spec["backoffLimit"]).map(|it| number("Backoff limit", it)));
        if let Some(start) = time(&status["startTime"]) {
            let end = time(&status["completionTime"]);
            let took = lasted(((end.unwrap_or(now) - start) / 1000).max(0));
            let so_far = if end.is_none() { " so far" } else { "" };
            counts.push(Item::new("Started", ago(start, now)));
            counts.push(Item::new("Duration", format!("{took}{so_far}")));
        }
        self.section_of("Pods", counts);
        self.pods = selector(&spec["selector"]).map(|_| spec["selector"].clone());
    }

    pub(super) fn cron_job(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let schedule = Item::new("Schedule", said(&spec["schedule"])).mono();
        self.fact(schedule.detail(text(&spec["timeZone"])));
        if spec["suspend"] == true {
            self.fact(Item::new("Suspended", "yes").tone(Tone::Waiting));
        }
        self.fact_of("Concurrency", &spec["concurrencyPolicy"]);
        for (label, key) in
            [("Last scheduled", "lastScheduleTime"), ("Last succeeded", "lastSuccessfulTime")]
        {
            if let Some(last) = text(&status[key]) {
                self.fact(Item::new(label, last).mono());
            }
        }
        let own = object["metadata"]["namespace"].as_str();
        let one = |job: &Value| {
            let name = text(&job["name"])?;
            let version = text(&job["apiVersion"]).unwrap_or("batch/v1");
            let kind = text(&job["kind"]).unwrap_or("Job");
            let namespace = text(&job["namespace"]).or(own);
            Some(Item::new("Job", name).link(Some(Link::new(version, kind, namespace, name))))
        };
        let mut active: Vec<_> = each(&status["active"]).filter_map(one).collect();
        if active.is_empty() {
            active.push(Item::new("None", "").tone(Tone::Dim));
        }
        self.section_of("Active jobs", active);
    }
}
