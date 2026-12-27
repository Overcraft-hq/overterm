//! How objects are by Argo CD's rules, as Swift says it (`Tests/Answers/kubernetes`,
//! `KubernetesAnswerTests`).

use overterm_kube_fake::table::{definitions, table};
use overterm_kube_gitops::health::{Finding, Kind};
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::kind;
use overterm_kube_rows::table::{Reader, Table};
use serde_json::{Value, json};

/// The one row of a case.
fn list(input: &Value) -> Table {
    let columns = input["columns"].as_array().expect("its columns");
    let columns: Vec<_> = columns.iter().filter_map(Value::as_str).collect();
    let answer = table(definitions(&columns), std::slice::from_ref(&input["cells"]));
    // Which kind it is, is of no matter to its cells.
    let kind = kind::Kind::new("shop.example", "v1", "tills", true);
    let reader = Reader::new(&kind, Some("acme"));
    reader.read(answer.to_string().as_bytes(), None).expect("a list")
}

fn kind_of(input: &Value) -> Kind {
    let text = |name: &str| input[name].as_str().expect("a text");
    Kind::of(text("group"), text("kind"))
}

fn said(finding: &Finding) -> Value {
    json!({
        "health": finding.health.map(|health| health.to_string()),
        "why": finding.why,
        "from-row": finding.is_from_row,
        // Without a word for it, its object is to be read.
        "unread": finding.health.is_none(),
        "scaled-to-zero": finding.is_scaled_to_zero,
        "since": finding.since.map(|since| since.at / 1_000),
        "since-what": finding.since.map(|since| since.by.to_string()),
        "detail": finding.detail,
    })
}

/// Of a row that doesn't say how its object is Swift says just that, and Rust
/// nothing: whoever shows it has words of his own.
fn or_nothing(answer: Value) -> Value {
    let is_nothing = answer["why"] == "its row doesn't say how it is" && answer["unread"] == true;
    if is_nothing { Value::Null } else { answer }
}

#[test]
fn an_object_is_by_its_row_as_swift_says() {
    let finding = |input: &Value| {
        let table = list(input);
        let is_deleting = input.get("deleting").is_some();
        let finding = Finding::of_row(&kind_of(input), &table.rows[0], &table.columns, is_deleting);
        json!(finding.as_ref().map(said))
    };
    overterm_answers::load("kubernetes", "health-row").check_normalized(or_nothing, finding);
}

#[test]
fn a_pod_is_by_its_row_as_swift_says() {
    overterm_answers::load("kubernetes", "health-pod").check(|input| {
        let table = list(input);
        said(&Finding::of_pod(&table.rows[0], &table.columns))
    });
}

#[test]
fn a_replica_set_is_by_its_row_as_swift_says() {
    let finding = |input: &Value| {
        let table = list(input);
        json!(Finding::of_replica_set(&table.rows[0], &table.columns).as_ref().map(said))
    };
    overterm_answers::load("kubernetes", "health-replica-set")
        .check_normalized(or_nothing, finding);
}

#[test]
fn an_object_is_as_swift_says() {
    let answers = overterm_answers::load("kubernetes", "health-object");
    answers.check(|input| {
        let read = Workload::read(input.to_string().as_bytes()).expect("JSON");
        json!(read.and_then(|workload| workload.finding).as_ref().map(said))
    });
}
