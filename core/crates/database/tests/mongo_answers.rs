//! `overterm_database::mongo` against what Swift answered
//! (`Tests/Answers/database`, `DatabaseMongoAuthAnswerTests`).

use overterm_answers::text;
use overterm_database::console::search::base64_encode;
use overterm_database::mongo::{self, Mechanism, MongoUrl, Scram};
use serde_json::{Value, json};

fn bytes(input: &Value) -> Vec<u8> {
    input["rdata"]
        .as_array()
        .map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect())
        .unwrap_or_default()
}

#[test]
fn urls() {
    let answers = overterm_answers::load("database", "mongo-urls");
    answers.check(|input| match MongoUrl::parse(text(input, "text")) {
        Some(url) => json!({
            "srv": url.srv, "hosts": url.hosts, "user": url.user, "password": url.password, "database": url.database, "options": url.options,
            "tls": url.tls(), "insecure": url.insecure(), "authSource": url.auth_source(), "caFile": url.ca_file(),
        }),
        None => Value::Null,
    });
    answers.survives("text", 64, MongoUrl::parse);
    overterm_answers::load("database", "mongo-host-ports").check(|input| {
        let (host, port) = mongo::split(text(input, "text"));
        json!({"host": host, "port": port})
    });
}

#[test]
fn scram() {
    overterm_answers::load("database", "mongo-scram").check(|input| {
        let mechanism = match text(input, "mechanism") {
            "SCRAM-SHA-1" => Mechanism::Sha1,
            "SCRAM-SHA-512" => Mechanism::Sha512,
            _ => Mechanism::Sha256,
        };
        let (user, password, nonce) =
            (text(input, "user"), text(input, "password"), text(input, "nonce"));
        let scram = if input["raw"].as_bool() == Some(true) {
            Scram::raw(mechanism, user, password, nonce)
        } else {
            Scram::new(mechanism, user, password, Some(nonce)).expect("a nonce given")
        };
        assert_eq!(mechanism.name(), text(input, "mechanism"));
        let mut answer = json!({"first": scram.client_first(), "secret": scram.secret});
        match scram.client_final(text(input, "serverFirst")) {
            Ok((message, signature)) => {
                answer["final"] = json!(message);
                answer["signature"] = json!(base64_encode(&signature));
            }
            Err(error) => answer["error"] = json!(error),
        }
        answer
    });
    overterm_answers::load("database", "mongo-scram-verify").check(|input| {
        json!(
            mongo::verify(text(input, "serverFinal"), b"signature")
                .err()
                .unwrap_or_else(|| "ok".into())
        )
    });
    overterm_answers::load("database", "mongo-saslprep")
        .check(|input| json!(mongo::sasl_prep(text(input, "password"))));
}

#[test]
fn a_nonce_of_its_own() {
    let one = Scram::new(Mechanism::Sha256, "u", "p", None).expect("random bytes");
    let two = Scram::new(Mechanism::Sha256, "u", "p", None).expect("random bytes");
    assert_eq!(one.client_nonce.len(), 32);
    assert_ne!(one.client_nonce, two.client_nonce);
}

#[test]
fn srv() {
    overterm_answers::load("database", "mongo-srv-domains")
        .check(|input| json!(mongo::shares_domain(text(input, "host"), text(input, "name"))));
    overterm_answers::load("database", "mongo-srv-targets").check(|input| {
        json!(mongo::target(&bytes(input)).map(|(host, port)| json!({"host": host, "port": port})))
    });
    overterm_answers::load("database", "mongo-srv-strings")
        .check(|input| json!(mongo::strings(&bytes(input))));
}

/// What Foundation's `Data(base64Encoded:)` answered for each, by hand.
#[test]
fn base64_as_foundation_reads_it() {
    let cases: [(&str, Option<&[u8]>); 16] = [
        ("YQ==", Some(b"a")),
        ("YQ=", None),
        ("YQ", None),
        ("YQ===", Some(b"a")),
        ("YQ==YQ==", None),
        ("YWJj=", Some(b"abc")),
        ("YWI=", Some(b"ab")),
        ("YR==", Some(b"a")),
        ("Y===", None),
        ("=", None),
        ("===", None),
        ("====", Some(&[0])),
        ("", Some(b"")),
        ("YQ==\n", None),
        ("YW Jj", None),
        ("YWJjZA=====", Some(b"abcd")),
    ];
    for (text, bytes) in cases {
        assert_eq!(mongo::base64_decode(text).as_deref(), bytes, "{text:?}");
    }
}
