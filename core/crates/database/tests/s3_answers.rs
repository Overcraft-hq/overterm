//! `overterm_database::s3` against what Swift's `S3Signer` answered
//! (`Tests/Answers/database`, `DatabaseS3AnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::text;
use overterm_database::s3::{self, Signer, Url};
use serde_json::json;

#[test]
fn a_requests_headers() {
    let date: jiff::Timestamp = "2013-05-24T00:00:00Z".parse().expect("a time");
    overterm_answers::load("database", "s3-sign").check(|input| {
        let url = Url::parse(text(input, "url")).expect("a URL");
        let mut signer = Signer::new(
            "AKIAIOSFODNN7EXAMPLE",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "eu-west-1",
        );
        signer.session_token = input["token"].as_str().map(String::from);
        let twice = input["twice"].as_bool().unwrap_or(false);
        signer.path_encoded_twice = twice;
        let headers = BTreeMap::from([
            ("Content-Type".to_string(), " text/plain ".to_string()),
            ("x-amz-meta-Note".to_string(), "a  b".to_string()),
        ]);
        json!({
            "headers": signer.sign("PUT", &url, &headers, &s3::sha256(b"body"), date),
            "presigned": signer.presign(&url, 900.0, date).text(),
            "path": s3::canonical_path(&url, twice),
            "query": s3::canonical_query(&url),
            "host": s3::host_header(&url),
        })
    });
}

#[test]
fn an_encoded_text() {
    overterm_answers::load("database", "s3-encode")
        .check(|input| json!(s3::encode(text(input, "text"))));
}
