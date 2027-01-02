//! Tables as a server writes them.

use serde_json::{Value, json};

/// Columns of these names. The first that is called `Name` is one that names.
pub fn definitions(names: &[&str]) -> Value {
    let one = |name: &&str| json!({"name": name, "type": "string", "format": if *name == "Name" { "name" } else { "" }, "priority": 0});
    names.iter().map(one).collect()
}

/// A Table with one row for each of `rows`, their cells.
pub fn table(columns: Value, rows: &[Value]) -> Value {
    let rows: Value = rows.iter().map(|cells| json!({"cells": cells})).collect();
    json!({"kind": "Table", "metadata": {"resourceVersion": "42"}, "columnDefinitions": columns, "rows": rows})
}
