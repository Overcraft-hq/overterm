//! The contexts that a person pinned, beside each other: how each does, for a card, and one
//! kind's rows of all of them in one list.
//!
//! Each list is its first page and no more, read now and then and never followed: they are
//! looked at from afar, and what is wanted of one is on its own page.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::ask::{Ask, Listing};
use crate::health::Tone;
use crate::kind::Kind;
use crate::row::RowId;
use crate::rows::{Listed, Rows};
use crate::scope::Scope;
use crate::shown::ColumnId;
use crate::table::Malformed;
use crate::time;

/// A list's first page.
pub const MOST: usize = 500;
/// So many of what is wrong are named on a card.
const NAMED: usize = 5;

/// What is known of one kind in one context.
#[derive(Debug)]
pub struct First {
    pub rows: Rows,
    /// The server has more.
    pub is_cut: bool,
}

impl First {
    pub fn new(kind: Kind) -> Self {
        Self { rows: Rows::new(kind), is_cut: false }
    }

    /// What is asked for it, and of which namespace each is.
    pub fn asks(kind: &Kind, scope: &Scope) -> Vec<(Option<String>, Ask)> {
        let of = |namespace: Option<&str>| {
            let ask = Listing::new(kind.clone(), namespace).first(MOST);
            (namespace.map(ToOwned::to_owned), ask)
        };
        scope.reads(kind).into_iter().map(of).collect()
    }

    pub fn take(
        &mut self,
        namespace: Option<&str>,
        scope: &Scope,
        answer: &[u8],
        now: i64,
    ) -> Result<(), Malformed> {
        let listing = Listing::new(self.rows.kind().clone(), namespace);
        let mut table = listing.reader().read(answer, None)?;
        self.is_cut |= table.next.is_some();
        table.rows.retain(|row| scope.includes(row.namespace()));
        self.rows.list(namespace, table, now);
        Ok(())
    }
}

/// How a context does, as far as its rows say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    /// `Pods 41`, `Deployments 12`: how many there are of each.
    pub counts: Vec<(&'static str, String)>,
    /// `pod/shop/web-1 CrashLoopBackOff`, a few of them.
    pub wrong: Vec<String>,
    /// How many there are in all.
    pub many: usize,
    /// `Nodes: forbidden`.
    pub unread: Vec<String>,
}

impl Health {
    /// What a card reads, in the order in which it says them.
    pub fn kinds() -> [(&'static str, Kind); 5] {
        [
            ("Pods", Kind::pods()),
            ("Deployments", Kind::new("apps", "v1", "deployments", true)),
            ("StatefulSets", Kind::new("apps", "v1", "statefulsets", true)),
            ("DaemonSets", Kind::new("apps", "v1", "daemonsets", true)),
            ("Nodes", Kind::new("", "v1", "nodes", false)),
        ]
    }

    pub fn take(&mut self, title: &'static str, read: Result<&First, &str>) {
        let it = match read {
            Ok(it) => it,
            Err(why) => return self.unread.push(format!("{title}: {why}")),
        };
        let more = if it.is_cut { "+" } else { "" };
        self.counts.push((title, format!("{}{more}", it.rows.len())));
        let spoken = title.trim_end_matches('s').to_lowercase();
        for row in it.rows.iter().filter(is_wrong) {
            self.many += 1;
            if self.wrong.len() < NAMED {
                let id = row.id();
                let place = id.namespace.map(|it| format!("{it}/")).unwrap_or_default();
                let status = row.status();
                self.wrong.push(format!("{spoken}/{place}{} {status}", id.name).trim_end().into());
            }
        }
    }

    pub fn is_known(&self) -> bool {
        !self.counts.is_empty()
    }

    pub fn tone(&self) -> Tone {
        match (self.many, self.unread.is_empty()) {
            (0, true) => Tone::Good,
            (0, false) => Tone::Waiting,
            _ => Tone::Failed,
        }
    }
}

/// A pod whose phase says that it failed is wrong whatever its containers say.
fn is_wrong(row: &Listed) -> bool {
    row.is_wrong() || row.pod().is_some_and(|_| matches!(&*row.status(), "Failed" | "Unknown"))
}

/// A row of one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Whose it is, by its place among the sources.
    pub source: usize,
    pub id: RowId,
    pub cells: Vec<String>,
    pub tone: Option<Tone>,
    pub is_wrong: bool,
}

/// Several lists of a kind as one. Its first column is the context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub columns: Vec<String>,
    /// The one that a row's tone is about.
    pub status: Option<usize>,
    pub lines: Vec<Line>,
}

/// How it is put together.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shows<'a> {
    /// Every word of it is somewhere in a row that shows.
    pub filter: &'a str,
    /// By which column, and whether from its end.
    pub sort: Option<(usize, bool)>,
    /// `-o wide`'s columns too.
    pub is_wide: bool,
}

impl Merged {
    /// `sources`: each context as it is called, and what was read of it. The columns are the
    /// first one's; another server's of the same name stand under them.
    pub fn of(sources: &[(&str, Option<&First>)], shows: Shows, now: i64) -> Self {
        let read =
            || sources.iter().filter_map(|it| it.1).filter(|it| !it.rows.columns().is_empty());
        let Some(first) = read().next() else { return Self::default() };
        let is_namespaced = first.rows.kind().namespaced;
        let own = first.rows.columns().iter().filter(|it| shows.is_wide || it.priority == 0);
        let mut had = HashSet::new();
        let own = own.map(|it| it.name.clone()).filter(|it| had.insert(it.to_lowercase()));
        let own: Vec<_> = own.collect();
        let mut columns = vec!["Context".to_owned()];
        columns.extend(is_namespaced.then(|| "Namespace".to_owned()));
        let before = columns.len();
        columns.extend(own.iter().cloned());
        let words = shows.filter.to_lowercase();
        let words: Vec<_> = words.split_whitespace().collect();
        let mut lines = Vec::new();
        for (source, (name, first)) in sources.iter().enumerate() {
            let Some(first) = first else { continue };
            let places: Vec<_> = own.iter().map(|it| first.rows.columns().find(it)).collect();
            for row in first.rows.iter() {
                let id = row.id();
                let mut cells = vec![(*name).to_owned()];
                cells.extend(is_namespaced.then(|| id.namespace.unwrap_or_default().to_owned()));
                let cell = |at: &Option<usize>| {
                    at.map(|at| row.text(ColumnId::Cell(at), now).into_owned()).unwrap_or_default()
                };
                cells.extend(places.iter().map(cell));
                let is_in = |word: &&str| cells.iter().any(|it| it.to_lowercase().contains(word));
                if words.iter().all(is_in) {
                    let (id, tone) = (id.to_owned(), row.tone());
                    lines.push(Line { source, id, cells, tone, is_wrong: is_wrong(&row) });
                }
            }
        }
        if let Some((at, is_down)) = shows.sort {
            lines.sort_by(|a, b| {
                let order = compared(a.cells.get(at), b.cells.get(at));
                if is_down { order.reverse() } else { order }
            });
        }
        let find = |name: &str| own.iter().position(|it| it.eq_ignore_ascii_case(name));
        let status = find("Status").or_else(|| find("Ready")).map(|at| at + before);
        Self { columns, status, lines }
    }
}

/// Numbers and ages by what they mean, the rest as words; what says nothing comes last.
fn compared(a: Option<&String>, b: Option<&String>) -> Ordering {
    let number = |it: &str| it.parse::<f64>().ok().or_else(|| Some(time::duration(it)? as f64));
    let (a, b) = (a.map_or("", |it| it), b.map_or("", |it| it));
    match (number(a), number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => a.is_empty().cmp(&b.is_empty()).then_with(|| a.to_lowercase().cmp(&b.to_lowercase())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(kind: Kind, columns: &[&str], rows: &[(&str, &[&str])], scope: &Scope) -> First {
        let columns: Vec<_> = columns
            .iter()
            .map(|it| json!({ "name": it, "type": "string", "priority": i32::from(*it == "IP") }))
            .collect();
        let rows = rows.iter().map(|(namespace, cells)| {
            json!({ "cells": cells, "object": { "kind": "PartialObjectMetadata",
                "metadata": { "name": cells[0], "namespace": namespace } } })
        });
        let table = json!({ "kind": "Table", "apiVersion": "meta.k8s.io/v1",
            "metadata": { "continue": "more" }, "columnDefinitions": columns,
            "rows": rows.collect::<Vec<_>>() });
        let mut first = First::new(kind);
        first.take(None, scope, table.to_string().as_bytes(), 0).unwrap();
        first
    }

    fn pods(rows: &[(&str, &[&str])]) -> First {
        read(Kind::pods(), &["Name", "Ready", "Status", "Age", "IP"], rows, &Scope::all())
    }

    #[test]
    fn a_card_says_how_a_context_does() {
        let mut health = Health::default();
        let read = pods(&[
            ("shop", &["web-1", "1/1", "Running", "5m", ""]),
            ("shop", &["web-2", "0/1", "CrashLoopBackOff", "5m", ""]),
            ("shop", &["web-3", "0/1", "Unknown", "5m", ""]),
        ]);
        health.take("Pods", Ok(&read));
        assert_eq!(health.counts, [("Pods", "3+".to_owned())]);
        assert_eq!(health.wrong, ["pod/shop/web-2 CrashLoopBackOff", "pod/shop/web-3 Unknown"]);
        assert_eq!((health.many, health.tone()), (2, Tone::Failed));
        let mut health = Health::default();
        health.take("Nodes", Err("forbidden"));
        assert_eq!((health.is_known(), health.tone()), (false, Tone::Waiting));
        assert_eq!(health.unread, ["Nodes: forbidden"]);
    }

    #[test]
    fn a_page_of_each_namespace_is_asked_for() {
        let paths = |scope: &Scope| -> Vec<String> {
            First::asks(&Kind::pods(), scope).into_iter().map(|it| it.1.path).collect()
        };
        let one = paths(&Scope::of(["shop"]));
        assert!(one.len() == 1 && one[0].starts_with("/api/v1/namespaces/shop/pods?limit=500"));
        assert_eq!(paths(&Scope::of(["a", "b"])).len(), 2);
        // Too many are asked for across all, and only they are kept.
        let many = Scope::of((0..20).map(|it| format!("n{it}")));
        assert!(paths(&many)[0].starts_with("/api/v1/pods?limit=500"));
        let rows: [(&str, &[&str]); 2] = [("n1", &["a"]), ("other", &["b"])];
        let read = read(Kind::pods(), &["Name"], &rows, &many);
        assert_eq!(read.rows.len(), 1);
    }

    #[test]
    fn several_lists_are_one() {
        let a = pods(&[
            ("shop", &["web", "1/1", "Running", "3d", "10.0.0.1"]),
            ("shop", &["job", "0/1", "Error", "5m", "10.0.0.2"]),
        ]);
        // Another server's columns, in another order.
        let b: [(&str, &[&str]); 1] = [("shop", &["web", "4h", "Running"])];
        let b = read(Kind::pods(), &["Name", "Age", "Status"], &b, &Scope::all());
        let sources = [("gone", None), ("dev", Some(&a)), ("prod", Some(&b))];
        let of = |shows| Merged::of(&sources, shows, 0);
        let merged = of(Shows::default());
        assert_eq!(merged.columns, ["Context", "Namespace", "Name", "Ready", "Status", "Age"]);
        assert_eq!(merged.status, Some(4));
        assert_eq!(merged.lines.len(), 3);
        assert_eq!(merged.lines[2].cells, ["prod", "shop", "web", "", "Running", "4h"]);
        assert_eq!(merged.lines[2].source, 2);
        assert!(merged.lines[0].is_wrong);
        let names = |it: Merged| -> Vec<String> {
            it.lines.iter().map(|it| format!("{} {}", it.cells[0], it.id.as_ref().name)).collect()
        };
        assert_eq!(names(of(Shows { filter: "PROD web", ..Shows::default() })), ["prod web"]);
        let by_age = Shows { sort: Some((5, false)), ..Shows::default() };
        assert_eq!(names(of(by_age)), ["dev job", "prod web", "dev web"]);
        let wide = of(Shows { is_wide: true, ..Shows::default() });
        assert_eq!(wide.columns.last().unwrap(), "IP");
        assert_eq!(Merged::of(&[("dev", None)], Shows::default(), 0), Merged::default());
    }
}
