//! What a TLS Secret's certificate says, as Swift reads it (`Tests/Answers/kubernetes`,
//! `KubernetesCertificateAnswerTests`).

use overterm_kube_detail::certificate::{Certificate, Validity};
use serde_json::{Value, json};

fn said(validity: Validity) -> Value {
    match validity {
        Validity::Valid => json!("valid"),
        Validity::Soon(days) => json!({ "expiring-soon": days }),
        Validity::Expired => json!("expired"),
        Validity::NotYet => json!("not-yet-valid"),
    }
}

fn read(input: &Value) -> Value {
    let times: Vec<i64> =
        input["at"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    let pem = input["pem"].as_str().unwrap_or_default();
    let all = Certificate::all(pem).into_iter().map(|it| {
        json!({
            "subject": it.subject,
            "common-name": it.common_name,
            "issuer": it.issuer,
            "alternative-names": it.names,
            "not-before": it.not_before,
            "not-after": it.not_after,
            "ca": it.is_ca,
            "self-signed": it.is_self_signed(),
            "validity": times.iter().map(|at| said(it.validity(*at))).collect::<Vec<_>>(),
        })
    });
    Value::Array(all.collect())
}

#[test]
fn certificates_are_read_as_swift_reads_them() {
    let answers = overterm_answers::load("kubernetes", "certificate");
    answers.check(read);
    answers.survives("pem", 64, Certificate::all);
}
