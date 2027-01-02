//! Everything that was read of a cluster, and the section it makes.

use std::collections::HashSet;

use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::Marks;
use overterm_kube_gitops::filter::{Filter, View};
use overterm_kube_gitops::object::{Key, Object, Role};
use overterm_kube_gitops::section::{Read, Row, Section};
use overterm_kube_gitops::summary::judged;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::rows::Rows;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::table::Reader;
use serde_json::json;

use super::NOW;

pub struct Page {
    pub objects: Vec<Object>,
    pub lists: Vec<(Role, Rows)>,
    pub refused: HashSet<Key>,
    pub apps: Apps,
    pub marks: Marks,
    pub scope: Scope,
}

impl Page {
    pub fn of(objects: Vec<Object>) -> Self {
        Self {
            objects,
            lists: Vec::new(),
            refused: HashSet::new(),
            apps: Apps::default(),
            marks: Marks::Nothing,
            scope: Scope::all(),
        }
    }

    /// Every made-up object there is.
    pub fn whole() -> Self {
        Self::of(super::all())
    }

    pub fn marked(apps: Apps, marks: Marks) -> Self {
        Self { apps, marks, ..Self::of(Vec::new()) }
    }

    pub fn section(&self) -> Section {
        let judged = judged(&self.objects, NOW, &[]);
        let lists: Vec<(Role, &Rows)> =
            self.lists.iter().map(|(role, rows)| (*role, rows)).collect();
        Section::of(&Read {
            objects: &judged,
            lists: &lists,
            refused: &self.refused,
            apps: &self.apps,
            marks: &self.marks,
            scope: &self.scope,
            now: NOW,
        })
    }
}

pub const ARGO: &[&str] = &["Sync Status", "Health Status", "Revision"];
pub const FLUX: &[&str] = &["Ready", "Status"];

/// A kind's list: `namespace/name` and the cells of each.
pub fn rows(role: Role, columns: &[&str], rows: &[(&str, &[&str])]) -> Rows {
    let names = ["Name"].iter().chain(columns);
    let row = |(id, cells): &(&str, &[&str])| {
        let (namespace, name) = id.split_once('/').unwrap();
        let cells: Vec<_> = [&name].into_iter().chain(*cells).collect();
        json!({ "cells": cells, "object": { "metadata": {
            "name": name, "namespace": namespace, "creationTimestamp": super::ago(600),
        } } })
    };
    let table = json!({
        "kind": "Table", "metadata": { "resourceVersion": "10" },
        "columnDefinitions": names.map(|name| json!({ "name": name })).collect::<Vec<_>>(),
        "rows": rows.iter().map(row).collect::<Vec<_>>(),
    });
    let kind = Kind::new(role.group(), "v1", role.resource(), true);
    let table = Reader::new(&kind, None).read(table.to_string().as_bytes(), None).unwrap();
    let mut rows = Rows::new(kind);
    rows.list(None, table, NOW);
    rows
}

/// `Kustomization acme-apps`; an app that only marks tell of by its name alone.
pub fn named(row: &Row) -> String {
    match row.of.object() {
        Some(key) => format!("{} {}", key.role.kind(), key.name),
        None => row.of.name().into(),
    }
}

pub fn names<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Vec<String> {
    rows.into_iter().map(named).collect()
}

#[track_caller]
pub fn row<'a>(section: &'a Section, name: &str) -> &'a Row {
    let mut rows = section.rows.iter().chain(&section.unplaced);
    rows.find(|row| named(row) == name).unwrap_or_else(|| panic!("no {name}"))
}

pub fn typed(section: &Section, text: &str) -> Vec<String> {
    let view = View { hides_ready: Some(false), filter: Filter::new(text), ..View::default() };
    names(view.of(section))
}
