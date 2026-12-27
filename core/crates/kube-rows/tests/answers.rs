//! What a list says of its rows, as Swift says it (`Tests/Answers/kubernetes`,
//! `KubernetesAnswerTests`).

mod common;

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::rows::Rows;
use serde_json::{Value, json};

use common::{definitions, read, table};

/// The one row of a case, in a list of its kind.
fn listed(input: &Value) -> Rows {
    let text = |name: &str| input[name].as_str().expect("a text");
    let kind = Kind::new(text("group"), "v1", text("resource"), true);
    let columns = input["columns"].as_array().expect("its columns");
    let columns: Vec<_> = columns.iter().filter_map(Value::as_str).collect();
    let answer = table(definitions(&columns), std::slice::from_ref(&input["cells"]));
    let mut rows = Rows::new(kind.clone());
    rows.list(Some("acme"), read(&kind, Some("acme"), &answer), 0);
    rows
}

#[test]
fn rows_are_said_to_be_as_swift_says() {
    overterm_answers::load("kubernetes", "row-status").check(|input| {
        let rows = listed(input);
        let row = rows.iter().next().expect("the row");
        let tone = row.tone().map(|tone| format!("{tone:?}").to_lowercase());
        let mut said = json!({"tone": tone, "status": row.status(), "wrong": row.is_wrong()});
        if let Some(pod) = row.pod() {
            said["pod"] = json!({
                "why": pod.failure().map(|failure| failure.to_string()),
                "ready": pod.is_ready(),
                "completed": pod.is_completed(),
                "containers": pod.ready.map(|(ready, all)| [ready, all]),
                "restarts": pod.restarts,
                "last-restart": pod.last_restart,
            });
        }
        said
    });
}
