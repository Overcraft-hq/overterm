use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

fn read(code: u16, body: Value) -> Result<Answer, Failure> {
    Answer::read(code, None, body.to_string().as_bytes())
}

fn success(data: Value) -> Value {
    json!({ "status": "success", "data": data })
}

fn failed(code: u16, body: Value) -> (Failed, String) {
    let Failure { kind, why } = read(code, body).unwrap_err();
    (kind, why)
}

#[test]
fn a_line_is_its_labels_and_its_numbers() {
    let answer = read(
        200,
        success(json!({ "resultType": "matrix", "result": [
        {
            "metric": { "pod": "api-1", "odd": 7, "é": "ü\"\\" },
            "values": [
                [1_800_000_000, "0.25"], [1_800_000_030.123, "1e3"], [1, "NaN"], [2, "+Inf"],
                [true, "1"], ["3", "1"], [4, 1], [5], "6", [1e300, "1"],
            ],
        },
        { "metric": {}, "values": [] },
        { "metric": { "pod": "h" }, "histograms": [[1, {}]] },
        { "metric": { "pod": "both" }, "values": [[1, "1"]], "histograms": [[1, {}]] },
        7,
    ] })),
    )
    .unwrap();
    let points = [(1_800_000_000_000, 0.25), (1_800_000_030_123, 1_000.0)];
    assert_eq!(answer.series.len(), 3);
    assert_eq!(answer.series[0].points, points);
    let labels: Vec<_> =
        answer.series[0].labels.iter().map(|(name, it)| (&**name, &**it)).collect();
    assert_eq!(labels, [("pod", "api-1"), ("é", "ü\"\\")]);
    assert_eq!((answer.series[0].last(), answer.series[0].label("none")), (Some(1_000.0), ""));
    assert_eq!(answer.notes, ["1 native histograms left out: only numbers are drawn."]);
}

#[test]
fn a_number_is_a_number_however_it_comes() {
    let vector =
        json!({ "result": [{ "metric": {}, "value": [1, "42"] }], "resultType": "vector" });
    assert_eq!(read(200, success(vector)).unwrap().number(), Some(42.0));
    let scalar = json!({ "resultType": "scalar", "result": [1, "7.5"] });
    assert_eq!(read(200, success(scalar)).unwrap().number(), Some(7.5));
    let nan = json!({ "resultType": "scalar", "result": [1, "NaN"] });
    assert_eq!(read(200, success(nan)).unwrap().number(), None);
    let text = json!({ "resultType": "string", "result": [1, "up"] });
    assert_eq!(read(200, success(text)).unwrap(), Answer::default());
    let nothing = json!({ "resultType": "vector", "result": [] });
    assert_eq!(read(200, success(nothing)).unwrap().number(), None);
}

#[test]
fn the_parts_of_a_union_are_told_apart() {
    let one =
        |part: &str, value: &str| json!({ "metric": { "overterm_s": part }, "value": [1, value] });
    let all = json!({ "resultType": "vector", "result": [one("used", "1"), one("size", "2")] });
    let answer = read(200, success(all)).unwrap();
    let of = |part| answer.part(part).map(|series| series.last().unwrap()).collect::<Vec<_>>();
    assert_eq!((of("used"), of("size"), of("odd")), (vec![1.0], vec![2.0], vec![]));
}

#[test]
fn what_stands_beside_an_answer_is_said() {
    let mut body = success(json!({ "resultType": "vector", "result": [] }));
    body["warnings"] = json!(["no store for password=hunter22", 7]);
    body["infos"] = json!(["a", "b", "c"]);
    let notes = read(200, body).unwrap().notes;
    assert_eq!(
        notes,
        [
            "Partial answer: no store for password=••••••",
            "Prometheus notes: a",
            "Prometheus notes: b",
        ]
    );
}

#[test]
fn an_answer_has_an_end() {
    let points: Vec<_> = (0..5_000).map(|at| json!([at, "1"])).collect();
    let one = json!({ "metric": {}, "values": points });
    let result: Vec<_> = (0..3).map(|_| one.clone()).collect();
    let answer = read(200, success(json!({ "resultType": "matrix", "result": result }))).unwrap();
    let points = &answer.series[0].points;
    assert_eq!((points.len(), points[0].0, points[1_999].0), (2_000, 3_000_000, 4_999_000));
    let many: Vec<_> = (0..2_500).map(|_| json!({ "metric": {}, "value": [1, "1"] })).collect();
    let answer = read(200, success(json!({ "resultType": "vector", "result": many }))).unwrap();
    assert_eq!(answer.series.len(), SERIES);
    assert_eq!(answer.notes, ["Prometheus answered 2500 series; the first 2000 are read."]);
    let long = vec![b' '; (8 << 20) + 1];
    let failure = Answer::read(200, None, &long).unwrap_err();
    assert_eq!(failure.why, "Prometheus' answer is too long: 8 MB, and 8 are read.");
}

#[test]
fn each_failure_is_said_for_what_it_is() {
    let error =
        |kind: &str, error: &str| json!({ "status": "error", "errorType": kind, "error": error });
    let slow = "Prometheus took longer than 20 s. Pick a shorter range.";
    assert_eq!(failed(503, error("timeout", "query timed out")), (Failed::Slow, slow.into()));
    assert_eq!(
        failed(400, error("bad_data", "parse error: password=hunter22")),
        (Failed::Refused, "Prometheus refused the query: parse error: password=••••••.".into())
    );
    let agent = error("unavailable", "unavailable with Prometheus Agent");
    let why = "Prometheus: unavailable with Prometheus Agent";
    assert_eq!(failed(422, agent), (Failed::Agent, why.into()));
    let why = "Prometheus: execution: too many samples";
    let many = error("execution", "too many samples");
    assert_eq!(failed(422, many), (Failed::Unworkable, why.into()));
    assert_eq!(failed(500, json!({})), (Failed::Other, "Prometheus: HTTP 500".into()));

    let status = |message: &str| json!({ "kind": "Status", "message": message });
    assert_eq!(
        failed(404, status("services \"prometheus\" not found")),
        (
            Failed::NoService,
            "The API server answered 404 for the Service: services \"prometheus\" not found".into()
        )
    );
    assert_eq!(failed(403, status("no")).0, Failed::Forbidden);
    // Whoever says so, it isn't asked again before somebody presses.
    let why = "The API server answered 401 for the Service: Unauthorized";
    assert_eq!(failed(401, status("Unauthorized")), (Failed::Forbidden, why.into()));
    let why = "This Prometheus wants a sign-in of its own (401), and Overterm has none for it.";
    assert_eq!(failed(401, json!({ "error": "hunter22" })), (Failed::Forbidden, why.into()));
    assert_eq!(failed(503, status("no endpoints")).0, Failed::Other);

    let plain = |code, retry, body: &[u8]| Answer::read(code, retry, body).unwrap_err();
    assert_eq!(plain(403, None, b"Forbidden\n").kind, Failed::Filtered);
    assert_eq!(plain(404, None, b"<html>").kind, Failed::NotThere);
    assert_eq!(plain(401, None, b"Unauthorized").why, why);
    assert_eq!(plain(404, None, b"").why, "Prometheus answered 404.");
    assert_eq!(plain(200, None, b"nope").why, "Prometheus' answer isn't JSON.");
    assert_eq!(plain(200, None, b"[1]").why, "Prometheus' answer isn't JSON.");
    let busy = plain(503, Some(" 7 "), b"");
    assert_eq!(
        (busy.kind, &*busy.why),
        (Failed::Busy(Some(7)), "Prometheus is busy (HTTP 503); asked again in 7 s.")
    );
    assert_eq!(plain(429, Some("1e300"), b"").kind, Failed::Busy(None));
    assert_eq!(plain(429, Some("-1"), b"").kind, Failed::Busy(None));
    assert_eq!(plain(503, Some("Fri, 15 Jan 2027 08:00:00 GMT"), b"down").kind, Failed::Other);
    let nothing = read(200, json!({ "status": "success" })).unwrap_err();
    assert_eq!(nothing.why, "Prometheus' answer has no result.");
}

/// Whoever writes a metric puts what they like into it, an address with its password too.
#[test]
fn no_secret_comes_with_an_answer() {
    let address = "https://deploy:hunter22@git.acme.example/shop";
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let texts = [
        address.to_owned(),
        format!("password=hunter22 {address}"),
        format!("Authorization: Bearer {token}"),
    ];
    for text in texts {
        let series = json!([{ "metric": { "pod": "cart-0", "url": text }, "value": [1, "2"] }]);
        let body = json!({
            "status": "success", "data": { "resultType": "vector", "result": series },
            "warnings": [text], "infos": [text],
        });
        let answer = read(200, body).unwrap();
        assert_eq!(answer.series[0].labels["pod"], "cart-0");
        let mut said = vec![format!("{answer:?}")];
        for (code, body) in [
            (400, json!({ "status": "error", "errorType": "bad_data", "error": text })),
            (422, json!({ "status": "error", "errorType": "execution", "error": text })),
            (404, json!({ "kind": "Status", "message": text })),
            (500, json!({ "kind": "Status", "message": text })),
        ] {
            said.push(failed(code, body).1);
        }
        let plain = Answer::read(502, None, text.as_bytes()).unwrap_err();
        said.push(format!("{plain:?}"));
        for said in said {
            assert!(!said.contains("hunter22") && !said.contains(&token), "{said}");
        }
    }
}

proptest! {
    /// Whatever comes is read or said to be none.
    #[test]
    fn anything_is_read(
        body in "(\\{\"status\":\"success\",\"data\":)?[\\{\\}\\[\\]\",:a-z0-9.eE+-]{0,60}",
        code in prop::sample::select(vec![200_u16, 400, 403, 404, 422, 429, 503]),
    ) {
        let _ = Answer::read(code, None, body.as_bytes());
    }
}
