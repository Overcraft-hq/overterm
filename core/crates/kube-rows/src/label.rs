//! A row in words, for a screen reader.

use std::borrow::Cow;

use crate::health;
use crate::rows::Listed;
use crate::shown::ColumnId;

/// `web-1, Pod, in namespace shop, failing: CrashLoopBackOff, 0 of 1 ready, 7
/// restarts, last 2m ago, age 60m`. What the row doesn't say is left out. `kind`
/// is one object's name (`Pod`).
///
/// A cell is the cluster's text, and any controller writes into its own: before
/// it is spoken it goes through the program's masking of secrets, as all text
/// of a cluster does that leaves the list.
pub fn said(row: Listed<'_>, kind: &str, now: i64) -> String {
    let columns = row.list().columns();
    let text =
        |at: Option<usize>| at.map_or(Cow::Borrowed(""), |at| row.text(ColumnId::Cell(at), now));
    let pod = row.pod();
    let namespace = row.id().namespace.map(|namespace| format!("in namespace {namespace}"));
    let status = match pod.and_then(|pod| pod.failure()) {
        Some(failure) => format!("failing: {failure}"),
        None if columns.status.is_none() => row.text(ColumnId::Status, now).into_owned(),
        None => text(columns.status).into_owned(),
    };
    let ready =
        health::of(&text(columns.ready)).map(|(ready, all)| format!("{ready} of {all} ready"));
    let restarts = pod.and_then(|pod| {
        let count = pod.restarts.filter(|count| *count > 0)?;
        let last = pod.last_restart.map_or(String::new(), |last| format!(", last {last}"));
        Some(format!("{count} restart{}{last}", if count == 1 { "" } else { "s" }))
    });
    let age = text(columns.age);
    let age = Some(age.trim()).filter(|age| !age.is_empty()).map(|age| format!("age {age}"));
    let words = [
        Some(row.id().name.into()),
        Some(kind.into()),
        namespace,
        Some(status),
        ready,
        restarts,
        age,
    ];
    let words: Vec<String> = words
        .into_iter()
        .flatten()
        .map(|word| word.trim().to_owned())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(", ")
}
