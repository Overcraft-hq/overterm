//! What the tests share: lists made up, and chance that is the same each time.
#![allow(dead_code, reason = "each test file uses some of it")]

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::table::{Reader, Table};
use serde_json::{Value, json};

/// Chance from a seed (splitmix64): a test that fails, fails again.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    pub fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

pub fn git_repositories() -> Kind {
    Kind::new("source.toolkit.fluxcd.io", "v1", "gitrepositories", true)
}

pub fn deployments() -> Kind {
    Kind::new("apps", "v1", "deployments", true)
}

pub fn read(kind: &Kind, namespace: Option<&str>, answer: &Value) -> Table {
    Reader::new(kind, namespace).read(answer.to_string().as_bytes(), None).expect("a list")
}

pub fn definitions(names: &[&str]) -> Value {
    let one = |name: &&str| json!({"name": name, "type": "string", "format": if *name == "Name" { "name" } else { "" }, "priority": 0});
    names.iter().map(one).collect()
}

pub const POD_COLUMNS: [&str; 7] = ["Name", "Ready", "Status", "Restarts", "Age", "IP", "Node"];

pub fn pod_definitions() -> Value {
    let mut columns = definitions(&POD_COLUMNS);
    columns[5]["priority"] = json!(1);
    columns[6]["priority"] = json!(1);
    columns
}

/// A Table with one row for each of `rows`, their cells.
pub fn table(columns: Value, rows: &[Value]) -> Value {
    let rows: Value = rows.iter().map(|cells| json!({"cells": cells})).collect();
    json!({"kind": "Table", "metadata": {"resourceVersion": "42"}, "columnDefinitions": columns, "rows": rows})
}

pub fn ids(table: &Table) -> Vec<String> {
    table.rows.iter().map(|row| row.id().to_string()).collect()
}
