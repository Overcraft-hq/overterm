//! All of two namespaces, kind by kind: which has what the other hasn't, and what isn't the
//! same in both.
//!
//! - **An object is kept as a number only**, made of it as it is read: nothing of it stays.
//! - **A Secret and a ConfigMap are compared by what their rows say**: their names and how
//!   many keys each has. Neither object is asked for, not even by a server that has no rows
//!   to give. That two have as many keys says nothing of what stands behind them.
//! - A side that wasn't read says nothing of what is only on the other.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use overterm_kube_rows::ask::{Ask, Listing};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::Kind;
use serde_json::Value;

use crate::JSON;
use crate::history::compare::meant;
use crate::object::Object;

/// One page of each list, and no more.
pub const MOST: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// As `kubectl diff` would: all that somebody wrote of it.
    Object(&'static str),
    Row,
}

/// A kind that is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compares {
    pub kind: Kind,
    pub title: &'static str,
    how: How,
}

/// The kinds, as the cluster that `discovery` is of serves them.
pub fn kinds(discovery: Option<&Discovery>) -> Vec<Compares> {
    [
        ("apps", "v1", "deployments", "Deployments", How::Object("Deployment")),
        ("apps", "v1", "statefulsets", "StatefulSets", How::Object("StatefulSet")),
        ("apps", "v1", "daemonsets", "DaemonSets", How::Object("DaemonSet")),
        ("", "v1", "services", "Services", How::Object("Service")),
        (
            "autoscaling",
            "v2",
            "horizontalpodautoscalers",
            "HorizontalPodAutoscalers",
            How::Object("HorizontalPodAutoscaler"),
        ),
        ("", "v1", "configmaps", "ConfigMaps", How::Row),
        ("", "v1", "secrets", "Secrets", How::Row),
    ]
    .map(|(group, version, resource, title, how)| {
        let is_it = |it: &&Kind| it.group == group && it.resource == resource;
        let served = discovery.and_then(|it| it.kinds().iter().map(|it| &it.kind).find(is_it));
        let kind = served.cloned().unwrap_or_else(|| Kind::new(group, version, resource, true));
        Compares { kind, title, how }
    })
    .into()
}

/// What is kept of one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Print {
    Object(u64),
    /// A Secret's type, and how many keys it has.
    Row(String),
}

/// One side's list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    prints: BTreeMap<String, Print>,
    is_cut: bool,
    /// Why it wasn't read.
    pub refused: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    Differs,
    OnlyHere,
    OnlyThere,
    /// Both have one of that name with as many keys. What they hold wasn't read.
    AsFar,
    Same,
}

impl Stands {
    pub fn is_other(self) -> bool {
        self < Self::AsFar
    }

    pub fn said(self) -> &'static str {
        match self {
            Self::Differs => "differs",
            Self::OnlyHere => "only here",
            Self::OnlyThere => "only there",
            Self::AsFar => "in both, not read",
            Self::Same => "the same",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub stands: Stands,
    /// `2 keys ↔ 3 keys`.
    pub detail: Option<String>,
}

/// A kind of both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub compares: Compares,
    /// What isn't the same first, by name.
    pub items: Vec<Item>,
    pub notes: Vec<String>,
}

impl Side {
    pub fn refused(why: impl Into<String>) -> Self {
        Self { refused: Some(why.into()), ..Self::default() }
    }
}

impl Compares {
    pub fn ask(&self, namespace: &str) -> Ask {
        match self.how {
            How::Object(_) => {
                let path = format!("{}?limit={MOST}", self.kind.path(Some(namespace)));
                Ask { path, accept: JSON }
            }
            How::Row => Listing::new(self.kind.clone(), Some(namespace)).first(MOST),
        }
    }

    /// Whether the two can be set beside each other line by line.
    pub fn is_read(&self) -> bool {
        matches!(self.how, How::Object(_))
    }

    pub fn read(&self, namespace: &str, answer: &[u8]) -> Side {
        let read = match self.how {
            How::Object(name) => self.objects(name, answer),
            How::Row => self.rows(namespace, answer),
        };
        read.unwrap_or_else(|| Side::refused("the answer is no list"))
    }

    fn objects(&self, name: &str, answer: &[u8]) -> Option<Side> {
        let mut list: Value = serde_json::from_slice(answer).ok()?;
        let next = list["metadata"]["continue"].as_str();
        let is_cut = next.is_some_and(|it| !it.is_empty());
        let items = match list.get_mut("items")?.take() {
            Value::Array(items) => items,
            // What a server says of an empty one.
            Value::Null => Vec::new(),
            _ => return None,
        };
        let print = |mut it: Value| {
            // One of a list doesn't say what it is.
            it.as_object_mut()?.insert("kind".into(), name.into());
            it.as_object_mut()?.remove("apiVersion");
            let it = Object::of(it).ok()?;
            let mut hash = DefaultHasher::new();
            meant(&it).to_string().hash(&mut hash);
            Some((it.name().to_owned(), Print::Object(hash.finish())))
        };
        let prints = items.into_iter().filter_map(print).collect();
        Some(Side { prints, is_cut, refused: None })
    }

    fn rows(&self, namespace: &str, answer: &[u8]) -> Option<Side> {
        let listing = Listing::new(self.kind.clone(), Some(namespace));
        let table = listing.reader().read(answer, None).ok()?;
        let (kind, data) = (table.columns.find("Type"), table.columns.find("Data"));
        let print = |row: &overterm_kube_rows::row::Row| {
            let cell = |at: Option<usize>| at.map(|at| row.cell(at).text.to_owned());
            let keys = cell(data).map(|it| format!("{it} key{}", if it == "1" { "" } else { "s" }));
            let said: Vec<_> = cell(kind).into_iter().chain(keys).collect();
            (row.name().to_owned(), Print::Row(said.join(" · ")))
        };
        let prints = table.rows.iter().map(print).collect();
        Some(Side { prints, is_cut: table.next.is_some(), refused: None })
    }

    /// `names`: what each side is called.
    pub fn part(&self, here: &Side, there: &Side, names: (&str, &str)) -> Part {
        let mut notes = Vec::new();
        for (side, name) in [(here, names.0), (there, names.1)] {
            if let Some(why) = &side.refused {
                notes.push(format!("{name}: {why}"));
            } else if side.is_cut {
                notes.push(format!(
                    "{name} has more than {MOST}: what is only on one side may be on both."
                ));
            }
        }
        let is_whole = here.refused.is_none() && there.refused.is_none();
        let all: BTreeSet<_> = here.prints.keys().chain(there.prints.keys()).collect();
        let item = |name: &String| {
            let (stands, detail) = match (here.prints.get(name), there.prints.get(name)) {
                (None, _) => (Stands::OnlyThere, None),
                (_, None) => (Stands::OnlyHere, None),
                (Some(a), Some(b)) if a == b => match a {
                    Print::Object(_) => (Stands::Same, None),
                    Print::Row(said) => (Stands::AsFar, Some(said.clone())),
                },
                (Some(Print::Row(a)), Some(Print::Row(b))) => {
                    (Stands::Differs, Some(format!("{a} ↔ {b}")))
                }
                _ => (Stands::Differs, None),
            };
            Item { name: name.clone(), stands, detail }
        };
        let mut items: Vec<_> = all.into_iter().filter(|_| is_whole).map(item).collect();
        items.sort_by_key(|it| it.stands);
        Part { compares: self.clone(), items, notes }
    }
}

/// `4 differ, 12 the same, 5 not read`.
pub fn said(parts: &[Part]) -> String {
    let count = |is_it: &dyn Fn(Stands) -> bool| {
        parts.iter().flat_map(|it| &it.items).filter(|it| is_it(it.stands)).count()
    };
    let other = match count(&Stands::is_other) {
        0 => "No difference".to_owned(),
        1 => "1 differs".to_owned(),
        many => format!("{many} differ"),
    };
    let same = count(&|it| it == Stands::Same);
    let unread = count(&|it| it == Stands::AsFar);
    let unread = if unread > 0 { format!(", {unread} by name only") } else { String::new() };
    format!("{other}, {same} the same{unread}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn of(title: &str) -> Compares {
        kinds(None).into_iter().find(|it| it.title == title).unwrap()
    }

    fn read(it: &Compares, items: Value) -> Side {
        it.read("shop", json!({ "metadata": {}, "items": items }).to_string().as_bytes())
    }

    fn service(name: &str, port: u32, own: &str) -> Value {
        json!({ "metadata": { "name": name, "namespace": own, "uid": own,
                "resourceVersion": own, "managedFields": [{ "manager": own }],
                "annotations": { "kubectl.kubernetes.io/last-applied-configuration": own } },
            "spec": { "clusterIP": own, "clusterIPs": [own],
                "ports": [{ "port": port, "nodePort": own.len() }] },
            "status": { "loadBalancer": own } })
    }

    fn stands(part: &Part) -> Vec<(&str, Stands)> {
        part.items.iter().map(|it| (&*it.name, it.stands)).collect()
    }

    #[test]
    fn what_each_cluster_gave_its_copy_is_no_difference() {
        let it = of("Services");
        assert_eq!(it.ask("shop").path, "/api/v1/namespaces/shop/services?limit=500");
        let here =
            json!([service("web", 80, "a"), service("cart", 80, "a"), service("mine", 1, "a")]);
        let there = json!([
            service("web", 80, "other"),
            service("cart", 81, "other"),
            service("theirs", 1, "o")
        ]);
        let part = it.part(&read(&it, here), &read(&it, there), ("a", "b"));
        let wanted = [
            ("cart", Stands::Differs),
            ("mine", Stands::OnlyHere),
            ("theirs", Stands::OnlyThere),
            ("web", Stands::Same),
        ];
        assert_eq!(stands(&part), wanted);
        assert_eq!(said(&[part]), "3 differ, 1 the same");
    }

    #[test]
    fn a_secret_is_a_name_and_a_number_of_keys() {
        for title in ["Secrets", "ConfigMaps"] {
            let ask = of(title).ask("shop");
            assert!(ask.path.contains("includeObject=None"), "{}", ask.path);
            assert!(!ask.accept.ends_with(",application/json"), "{}", ask.accept);
        }
        let it = of("Secrets");
        let table = |rows: &[(&str, u32)]| {
            let rows = rows.iter().map(
                |(name, keys)| json!({ "cells": [name, "Opaque", keys, "3d"], "object": null }),
            );
            let columns = ["Name", "Type", "Data", "Age"]
                .map(|it| json!({ "name": it, "type": "string", "priority": 0 }));
            let table = json!({ "kind": "Table", "apiVersion": "meta.k8s.io/v1", "metadata": {},
                "columnDefinitions": columns, "rows": rows.collect::<Vec<_>>() });
            it.read("shop", table.to_string().as_bytes())
        };
        let part = it.part(&table(&[("a", 1), ("b", 2)]), &table(&[("a", 1), ("b", 1)]), ("", ""));
        assert_eq!(stands(&part), [("b", Stands::Differs), ("a", Stands::AsFar)]);
        assert_eq!(part.items[0].detail.as_deref(), Some("Opaque · 2 keys ↔ Opaque · 1 key"));
        assert_eq!(said(&[part]), "1 differs, 0 the same, 1 by name only");
    }

    #[test]
    fn a_side_that_wasnt_read_says_nothing_of_the_other() {
        let it = of("Deployments");
        let here = read(&it, json!([{ "metadata": { "name": "web" } }]));
        let part = it.part(&here, &Side::refused("may not be listed"), ("dev/shop", "prod/shop"));
        assert_eq!((part.items.len(), &*part.notes[0]), (0, "prod/shop: may not be listed"));
        for wrong in ["", "[]", "{}", r#"{"items":7}"#] {
            assert!(it.read("shop", wrong.as_bytes()).refused.is_some(), "{wrong}");
        }
        let odd = r#"{"metadata":{"continue":"x"},"items":[1,null,{"metadata":{"name":3}}]}"#;
        let odd = it.read("shop", odd.as_bytes());
        assert!(odd.is_cut && odd.prints.is_empty());
    }
}
