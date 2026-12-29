//! What the person may do in a cluster, as its own rules tell it, and who holds which role.
//! All of it is asked when somebody wants to see it, once, and nothing is decided by it: each
//! change is reviewed before it is sent, whatever stands here.

use std::collections::BTreeMap;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_masking as masking;
use overterm_net::Method;
use serde_json::{Value, json};

use crate::change::Request;

/// The longest that is said of a server's own words.
const WORDS: usize = 400;
/// So many bindings of a list are read, in one page.
pub const MOST_BINDINGS: usize = 500;
/// So many roles are shown at once.
pub const MOST_ROLES: usize = 200;

pub(crate) const RULES: &str = "/apis/authorization.k8s.io/v1/selfsubjectrulesreviews";
/// Served since Kubernetes 1.28.
pub(crate) const WHO: &str = "/apis/authentication.k8s.io/v1/selfsubjectreviews";
const RBAC: &str = "/apis/rbac.authorization.k8s.io/v1";

/// What is said of a kind, in this order.
const VERBS: [&str; 8] =
    ["get", "list", "watch", "create", "update", "patch", "delete", "deletecollection"];

/// These verbs on these resources, of these names if there are any.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    verbs: u8,
    groups: Vec<String>,
    resources: Vec<String>,
    is_by_name: bool,
}

/// What the person may do in one namespace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    rules: Vec<Rule>,
    /// Another one that the cluster asks may allow more, and can't be listed.
    pub is_incomplete: bool,
    pub problem: Option<String>,
}

/// What may be done with the objects of a kind, and what only with some that a rule names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    verbs: u8,
    named: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Nothing,
    Named,
    Reads,
    Writes,
    All,
}

/// Who is given a role, by one binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// `RoleBinding`, `ClusterRoleBinding`.
    pub title: &'static str,
    pub namespace: Option<String>,
    pub name: String,
    /// `User alice`, `ServiceAccount shop/web`.
    pub subjects: Vec<String>,
}

/// `ClusterRole admin`, `Role shop/reader`, by its name first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Role {
    pub name: String,
    pub title: String,
    pub namespace: Option<String>,
}

/// Every role that a binding names, with those bindings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holders(BTreeMap<Role, Vec<Binding>>);

fn texts(list: &Value) -> Vec<String> {
    let all = list.as_array().into_iter().flatten();
    all.filter_map(|it| Some(it.as_str()?.to_owned())).collect()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|it| !it.is_empty()).map(ToOwned::to_owned)
}

fn bits(verbs: &[String]) -> u8 {
    let has = |verb: &str| verbs.iter().any(|it| it == verb || it == "*");
    VERBS.iter().enumerate().filter(|it| has(it.1)).fold(0, |all, (at, _)| all | 1 << at)
}

fn covers(listed: &[String], it: &str) -> bool {
    listed.iter().any(|one| one == it || one == "*")
}

fn asks(path: &str, version: &str, kind: &str, spec: Value) -> Request {
    let body = json!({ "apiVersion": version, "kind": kind, "spec": spec });
    Request {
        method: Method::POST,
        path: path.into(),
        query: "",
        content_type: "application/json",
        body: body.to_string().into_bytes(),
    }
}

/// Asks what this person may do in `namespace`. A POST that changes nothing.
pub(crate) fn asks_rules(namespace: &str) -> Request {
    let spec = json!({ "namespace": namespace });
    asks(RULES, "authorization.k8s.io/v1", "SelfSubjectRulesReview", spec)
}

/// Asks who this person is, for the cluster.
pub(crate) fn asks_who() -> Request {
    asks(WHO, "authentication.k8s.io/v1", "SelfSubjectReview", json!({}))
}

/// `alice (dev, system:authenticated)`.
pub(crate) fn who(body: &[u8]) -> Option<String> {
    let read: Value = serde_json::from_slice(body).ok()?;
    let user = &read["status"]["userInfo"];
    let (name, groups) = (text(&user["username"])?, texts(&user["groups"]));
    Some(if groups.is_empty() { name } else { format!("{name} ({})", groups.join(", ")) })
}

impl Rules {
    pub(crate) fn read(body: &[u8]) -> Option<Self> {
        let read: Value = serde_json::from_slice(body).ok()?;
        let status = read["status"].as_object()?;
        let of = |name: &str| status.get(name).unwrap_or(&Value::Null);
        let rule = |it: &Value| Rule {
            verbs: bits(&texts(&it["verbs"])),
            groups: texts(&it["apiGroups"]),
            resources: texts(&it["resources"]),
            is_by_name: !texts(&it["resourceNames"]).is_empty(),
        };
        Some(Self {
            rules: of("resourceRules").as_array()?.iter().map(rule).collect(),
            is_incomplete: of("incomplete").as_bool().unwrap_or(false),
            problem: text(of("evaluationError")).map(|it| masking::excerpt(&it, WORDS)),
        })
    }

    /// Of the kind itself, not of what is under its objects.
    pub fn of(&self, kind: &Kind) -> Cell {
        let mut cell = Cell::default();
        for it in &self.rules {
            if covers(&it.groups, &kind.group) && covers(&it.resources, &kind.resource) {
                let on = if it.is_by_name { &mut cell.named } else { &mut cell.verbs };
                *on |= it.verbs;
            }
        }
        cell.named &= !cell.verbs;
        cell
    }
}

const READS: u8 = 0b0000_0111;
const WRITES: u8 = 0b0011_1000;
const DELETES: u8 = 0b0100_0000;

/// `read, write`, or each verb where it isn't all of them.
fn words(verbs: u8) -> String {
    let mut words = Vec::new();
    for (all, word) in [(READS, "read"), (WRITES, "write"), (DELETES, "delete")] {
        let some = verbs & all;
        if some == all {
            words.push(word);
        } else {
            words.extend((0..8).filter(|at| some & 1 << at != 0).map(|at| VERBS[at]));
        }
    }
    words.join(", ")
}

impl Cell {
    pub fn level(self) -> Level {
        match (self.verbs, self.named) {
            (u8::MAX, _) => Level::All,
            (it, _) if it & !READS != 0 => Level::Writes,
            (0, 0) => Level::Nothing,
            (0, _) => Level::Named,
            _ => Level::Reads,
        }
    }

    /// `all`, `read, write, delete`, `read; patch by name`, `—`.
    pub fn said(self) -> String {
        let all = match self.verbs {
            u8::MAX => return "all".into(),
            it => words(it),
        };
        let named = words(self.named);
        match (all.is_empty(), named.is_empty()) {
            (true, true) => "—".into(),
            (false, true) => all,
            (true, false) => format!("{named} by name"),
            (false, false) => format!("{all}; {named} by name"),
        }
    }

    /// Every verb.
    pub fn exactly(self) -> String {
        let of = |bits: u8| {
            let verbs: Vec<_> =
                (0..8).filter(|at| bits & 1 << at != 0).map(|at| VERBS[at]).collect();
            verbs.join(" ")
        };
        let all = if self.verbs == 0 { "No verb on every object".into() } else { of(self.verbs) };
        match self.named {
            0 => all,
            some => format!("{all} — only on objects that a rule names: {}", of(some)),
        }
    }
}

/// The lists that tell who holds a role: what is asked, whether a binding is of the whole
/// cluster, and where that is. `namespaces`: none, and it is all of them.
pub(crate) fn lists(namespaces: &[String]) -> Vec<(Ask, &'static str, String)> {
    let ask = |of: &str| Ask {
        path: format!("{RBAC}/{of}?limit={MOST_BINDINGS}"),
        accept: "application/json",
    };
    let mut all = vec![(ask("clusterrolebindings"), "ClusterRoleBinding", "the cluster".into())];
    if namespaces.is_empty() {
        all.push((ask("rolebindings"), "RoleBinding", "every namespace".into()));
    }
    all.extend(namespaces.iter().map(|it| {
        (ask(&format!("namespaces/{}/rolebindings", escaped(it))), "RoleBinding", it.clone())
    }));
    all
}

impl Holders {
    /// Takes a list of bindings: their names, the role and the subjects, and nothing else.
    /// Whether there are more of them than were asked for; `None`: it is no list.
    pub(crate) fn take(&mut self, title: &'static str, body: &[u8]) -> Option<bool> {
        let read: Value = serde_json::from_slice(body).ok()?;
        for it in read["items"].as_array()? {
            let (metadata, role) = (&it["metadata"], &it["roleRef"]);
            let named = (text(&metadata["name"]), text(&role["kind"]), text(&role["name"]));
            let (Some(name), Some(of), Some(role)) = named else { continue };
            let namespace = text(&metadata["namespace"]);
            let subject = |it: &Value| {
                let at = text(&it["namespace"]).map(|it| it + "/").unwrap_or_default();
                Some(format!("{} {at}{}", text(&it["kind"])?, text(&it["name"])?))
            };
            let subjects = it["subjects"].as_array().into_iter().flatten().filter_map(subject);
            let subjects = subjects.collect();
            // A ClusterRole is the cluster's, whoever is given it.
            let at = namespace.clone().filter(|_| of == "Role");
            let role = Role { name: role, title: of, namespace: at };
            let binding = Binding { title, namespace, name, subjects };
            self.0.entry(role).or_default().push(binding);
        }
        Some(text(&read["metadata"]["continue"]).is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those with `typed` in the role's name, a binding's or a subject's, and how many more
    /// there are than are shown.
    pub fn named(&self, typed: &str) -> (Vec<(&Role, &[Binding])>, usize) {
        let typed = typed.trim().to_lowercase();
        let has = |it: &str| it.to_lowercase().contains(&typed);
        let is_it = |it: &(&Role, &Vec<Binding>)| {
            has(&it.0.name)
                || it.1.iter().any(|it| has(&it.name) || it.subjects.iter().any(|it| has(it)))
        };
        let all: Vec<_> = self.0.iter().filter(is_it).collect();
        let more = all.len().saturating_sub(MOST_ROLES);
        (all.into_iter().take(MOST_ROLES).map(|(role, of)| (role, &of[..])).collect(), more)
    }
}

fn at(namespace: Option<&String>, name: &str) -> String {
    namespace.map(|it| format!("{it}/")).unwrap_or_default() + name
}

impl Role {
    pub fn said(&self) -> String {
        format!("{} {}", self.title, at(self.namespace.as_ref(), &self.name))
    }
}

impl Binding {
    /// `RoleBinding shop/readers → User alice, ServiceAccount shop/web`.
    pub fn said(&self) -> String {
        let to = match self.subjects.is_empty() {
            true => "nobody".into(),
            false => self.subjects.join(", "),
        };
        format!("{} {} → {to}", self.title, at(self.namespace.as_ref(), &self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(list: Value) -> Rules {
        let body = json!({ "status": { "resourceRules": list, "nonResourceRules": [] } });
        Rules::read(body.to_string().as_bytes()).unwrap()
    }

    fn kind(group: &str, resource: &str) -> Kind {
        Kind::new(group, "v1", resource, true)
    }

    #[test]
    fn a_kind_has_what_all_the_rules_say_of_it() {
        let rules = rules(json!([
            { "verbs": ["get", "list", "watch"], "apiGroups": ["", "apps"], "resources": ["*"] },
            { "verbs": ["create", "update", "patch", "delete"], "apiGroups": ["apps"],
              "resources": ["deployments", "deployments/scale"] },
            { "verbs": ["*"], "apiGroups": ["*"], "resources": ["jobs"] },
            { "verbs": ["get", "patch"], "apiGroups": ["batch"], "resources": ["cronjobs"],
              "resourceNames": ["nightly"] },
            { "verbs": ["get", "patch"], "apiGroups": [""], "resources": ["secrets"],
              "resourceNames": ["cart"] },
            { "verbs": ["impersonate"], "apiGroups": [""], "resources": ["users"] },
            { "verbs": ["get", "create"], "apiGroups": ["x"], "resources": ["y"] },
        ]));
        for (group, resource, said, level) in [
            ("", "pods", "read", Level::Reads),
            ("apps", "deployments", "read, write, delete", Level::Writes),
            ("batch", "jobs", "all", Level::All),
            ("batch", "cronjobs", "get, patch by name", Level::Named),
            ("", "secrets", "read; patch by name", Level::Reads),
            ("x", "y", "get, create", Level::Writes),
            ("batch", "nothing", "—", Level::Nothing),
        ] {
            let cell = rules.of(&kind(group, resource));
            assert_eq!((&*cell.said(), cell.level()), (said, level), "{resource}");
        }
        let exactly = rules.of(&kind("", "secrets")).exactly();
        assert_eq!(exactly, "get list watch — only on objects that a rule names: patch");
        assert_eq!(rules.of(&kind("a", "b")).exactly(), "No verb on every object");
    }

    #[test]
    fn what_the_cluster_cant_tell_is_said() {
        let body = json!({ "status": {
            "resourceRules": [], "incomplete": true, "evaluationError": "webhook password=hunter2",
        } });
        let rules = Rules::read(body.to_string().as_bytes()).unwrap();
        assert!(rules.is_incomplete && !rules.problem.unwrap().contains("hunter2"));
        assert!(Rules::read(b"{}").is_none() && Rules::read(b"[1").is_none());
        let user = json!({ "username": "alice", "groups": ["dev"] });
        let body = json!({ "status": { "userInfo": user } }).to_string();
        assert_eq!(who(body.as_bytes()).as_deref(), Some("alice (dev)"));
        assert_eq!(who(b"{\"status\": {}}"), None);
    }

    #[test]
    fn a_role_is_told_with_all_who_hold_it() {
        let mut all = Holders::default();
        let of = |name: &str, namespace: Value, role: [&str; 2], subjects: Value| {
            json!({ "metadata": { "name": name, "namespace": namespace },
                    "roleRef": { "kind": role[0], "name": role[1] }, "subjects": subjects })
        };
        let list = json!({ "metadata": { "continue": "x" }, "items": [
            of("admins", Value::Null, ["ClusterRole", "admin"], json!([
                { "kind": "Group", "name": "ops" }])),
            { "metadata": { "name": "of nothing" } },
        ] });
        let more = all.take("ClusterRoleBinding", list.to_string().as_bytes());
        assert_eq!(more, Some(true));
        let list = json!({ "items": [
            of("web", json!("shop"), ["ClusterRole", "admin"], json!([
                { "kind": "ServiceAccount", "name": "web", "namespace": "shop" }])),
            of("readers", json!("shop"), ["Role", "reader"], Value::Null),
        ] });
        assert_eq!(all.take("RoleBinding", list.to_string().as_bytes()), Some(false));
        assert_eq!(all.take("RoleBinding", b"no"), None);
        let said = |typed: &str| {
            let (roles, _) = all.named(typed);
            roles.into_iter().map(|(role, of)| (role.said(), of.len())).collect::<Vec<_>>()
        };
        let (admin, reader) = ("ClusterRole admin".to_owned(), "Role shop/reader".to_owned());
        assert_eq!(said(""), [(admin.clone(), 2), (reader.clone(), 1)]);
        assert_eq!(said("OPS"), [(admin, 2)], "by who holds it");
        assert_eq!(said("readers"), [(reader, 1)], "by its binding");
        let (roles, _) = all.named("admin");
        assert_eq!(roles[0].1[1].said(), "RoleBinding shop/web → ServiceAccount shop/web");
        assert!(all.named("reader").0[0].1[0].said().ends_with("→ nobody"));
    }

    #[test]
    fn who_holds_a_role_is_asked_where_the_page_looks() {
        let paths = |of: &[&str]| {
            let of: Vec<_> = of.iter().map(|it| (*it).to_owned()).collect();
            lists(&of).into_iter().map(|it| it.0.path).collect::<Vec<_>>()
        };
        let cluster = format!("{RBAC}/clusterrolebindings?limit=500");
        assert_eq!(paths(&[]), [cluster.clone(), format!("{RBAC}/rolebindings?limit=500")]);
        let shop = format!("{RBAC}/namespaces/shop/rolebindings?limit=500");
        assert_eq!(paths(&["shop"]), [cluster, shop]);
    }
}
