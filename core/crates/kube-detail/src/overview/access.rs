//! Who may do what.

use serde_json::Value;

use super::{Item, Overview, Tone};
use crate::object::{Link, each, said, text, texts};

/// `*`, and the core group's empty name, in words.
fn named(words: &[&str], all: &str) -> String {
    let named = words.iter().map(|it| match *it {
        "" => "core",
        "*" => all,
        it => it,
    });
    named.collect::<Vec<_>>().join(", ")
}

impl Overview {
    pub(super) fn role(&mut self, object: &Value) {
        let rule = |rule: &Value| {
            let (verbs, urls) = (texts(&rule["verbs"]), texts(&rule["nonResourceURLs"]));
            let resources = texts(&rule["resources"]);
            let groups = named(&texts(&rule["apiGroups"]), "every group");
            let mut detail =
                if urls.is_empty() { format!("in {groups}") } else { "URLs".to_owned() };
            let only = texts(&rule["resourceNames"]);
            if !only.is_empty() {
                detail = format!("{detail} · only {}", only.join(", "));
            }
            let is_every = verbs.contains(&"*");
            let label = if is_every { "every verb".to_owned() } else { verbs.join(", ") };
            let what =
                if urls.is_empty() { named(&resources, "every resource") } else { urls.join(", ") };
            Item::new(label, what)
                .tone_if(is_every && resources.contains(&"*"), Tone::Waiting)
                .detail(Some(detail))
        };
        let rules: Vec<_> = each(&object["rules"]).map(rule).collect();
        if rules.is_empty() {
            self.fact(Item::new("Rules", "none: it allows nothing").tone(Tone::Dim));
        }
        if object["aggregationRule"].is_object() {
            self.fact(Item::new("Made of", "other roles, picked by their labels"));
        }
        self.section_of("Allows", rules);
    }

    pub(super) fn binding(&mut self, object: &Value) {
        let namespace = object["metadata"]["namespace"].as_str();
        let role = &object["roleRef"];
        if let (Some(kind), Some(name)) = (text(&role["kind"]), text(&role["name"])) {
            let within = namespace.filter(|_| kind != "ClusterRole");
            let link = Link::new("rbac.authorization.k8s.io/v1", kind, within, name);
            self.fact(Item::new("Gives", format!("{kind} {name}")).link(Some(link)));
            let place = namespace.map_or("in every namespace".into(), |it| format!("in {it}"));
            self.fact(Item::new("Where", place));
        }
        let subject = |subject: &Value| {
            let (kind, name) = (said(&subject["kind"]), said(&subject["name"]));
            if kind != "ServiceAccount" {
                return Item::new(kind, name);
            }
            let home = text(&subject["namespace"]).or(namespace);
            let link = Link::new("v1", &kind, home, &name);
            let detail = home.map(|it| format!("in {it}"));
            Item::new(kind, name).link(Some(link)).detail(detail)
        };
        let mut subjects: Vec<_> = each(&object["subjects"]).map(subject).collect();
        if subjects.is_empty() {
            subjects.push(Item::new("Nobody", "it names no subject").tone(Tone::Dim));
        }
        self.section_of("To", subjects);
    }
}
