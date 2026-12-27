//! `overterm_database::kafka_wire` against what Swift's KafkaWire answered
//! (`Tests/Answers/database`, `DatabaseKafkaWireAnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::text;
use overterm_database::kafka_wire::{self as wire, Api, Codec, Failure, Header};
use serde_json::{Value, json};

const TOPIC_ID: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|at| u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).unwrap_or(0))
        .collect()
}

fn failure(error: &Failure) -> Value {
    json!({"error": error.message, "code": error.code})
}

fn api(name: &str) -> Api {
    Api::ALL.into_iter().find(|it| it.name() == name).expect("an API")
}

fn version(input: &Value) -> i16 {
    input["version"].as_i64().unwrap_or(0) as i16
}

#[test]
fn versions() {
    overterm_answers::load("database", "kafka-wire-versions").check(|input| {
        let broker: BTreeMap<i16, (i16, i16)> = input["broker"]
            .as_array()
            .map(|it| {
                it.iter()
                    .map(|row| {
                        let n = |at: usize| row[at].as_i64().unwrap_or(0) as i16;
                        (n(0), (n(1), n(2)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let up_to = input["upTo"].as_i64().map(|it| it as i16);
        match wire::version(api(text(input, "api")), &broker, up_to) {
            Ok(version) => json!({"version": version}),
            Err(error) => failure(&error),
        }
    });
    overterm_answers::load("database", "kafka-wire-apis").check(|input| {
        let api = api(text(input, "api"));
        json!({"key": api.key(), "low": api.range().0, "high": api.range().1, "flexible": api.flexible_from()})
    });
}

#[test]
fn requests() {
    let batch = wire::batch(
        Some(b"k"),
        Some(b"v"),
        &[
            Header { key: "h".into(), value: Some(b"x".to_vec()) },
            Header { key: "n".into(), value: None },
        ],
        1_700_000_000_000,
    );
    overterm_answers::load("database", "kafka-wire-requests").check(|input| {
        let v = version(input);
        let call = text(input, "call");
        let bytes = match call {
            "metadata-all" => wire::metadata_request(v, None, false),
            "metadata-named" => wire::metadata_request(v, Some(&["a".into(), "b".into()]), true),
            "listOffsets" => {
                let asks: BTreeMap<String, Vec<(i32, i64)>> = [
                    ("b".to_string(), vec![(0, -1), (1, -2)]),
                    ("a".to_string(), vec![(2, 1_700_000_000_000)]),
                ]
                .into_iter()
                .collect();
                wire::list_offsets_request(v, &asks)
            }
            "fetch" => wire::fetch_request(
                v,
                "orders",
                Some(&TOPIC_ID),
                &[(0, 5), (3, -1)],
                1_048_576,
                500,
            ),
            "produce" => wire::produce_request(v, "t", Some(&TOPIC_ID), 2, &batch),
            "findCoordinator" => wire::find_coordinator_request(v, "g"),
            "listGroups" => wire::list_groups_request(v),
            "describeGroups" => wire::describe_groups_request(v, &["g1".into(), "g2".into()]),
            "offsetFetch" => wire::offset_fetch_request(v, "g"),
            "saslHandshake" => wire::sasl_handshake_request("PLAIN"),
            "saslAuthenticate" => wire::sasl_authenticate_request(&[0, 117, 0, 112], v),
            "batch" => batch.clone(),
            "batch-null" => wire::batch(None, None, &[], -1),
            frame => wire::request(api(frame.trim_start_matches("frame-")), v, 77, &[1, 2, 3]),
        };
        json!(hex(&bytes))
    });
}

fn parsed(call: &str, v: i16, bytes: &[u8]) -> Value {
    let answer: Result<Value, Failure> = (|| {
        Ok(match call {
            "apiVersions" => {
                json!({"versions": wire::api_versions(bytes)?.iter().map(|(k, (low, high))| json!([k, low, high])).collect::<Vec<_>>()})
            }
            "metadata" => {
                let m = wire::metadata(bytes, v)?;
                json!({
                    "brokers": m.brokers.iter().map(|b| json!({"id": b.id, "host": b.host, "port": b.port, "rack": b.rack})).collect::<Vec<_>>(),
                    "cluster": m.cluster_id, "controller": m.controller,
                    "topics": m.topics.iter().map(|t| json!({
                        "name": t.name, "error": t.error, "internal": t.is_internal, "id": t.id.as_deref().map(hex),
                        "partitions": t.partitions.iter().map(|p| json!({
                            "index": p.index, "error": p.error, "leader": p.leader, "replicas": p.replicas, "isr": p.in_sync, "offline": p.offline,
                        })).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                })
            }
            "listOffsets" => {
                let found = wire::list_offsets(bytes, v)?;
                Value::Object(
                    found
                        .iter()
                        .map(|(topic, partitions)| {
                            let inner = partitions
                                .iter()
                                .map(|(index, value)| {
                                    (
                                        index.to_string(),
                                        match value {
                                            Ok(offset) => json!({"offset": offset.to_string()}),
                                            Err(error) => json!({"error": error.message}),
                                        },
                                    )
                                })
                                .collect();
                            (topic.clone(), Value::Object(inner))
                        })
                        .collect(),
                )
            }
            "fetch" => json!(
                wire::fetch(bytes, v)?
                    .iter()
                    .map(|p| json!({"partition": p.partition, "error": p.error, "high": p.high_watermark.to_string(), "records": hex(&p.records)}))
                    .collect::<Vec<_>>()
            ),
            "produce" => json!({"offset": wire::produce(bytes, v)?.to_string()}),
            "findCoordinator" => {
                let b = wire::find_coordinator(bytes, v)?;
                json!({"id": b.id, "host": b.host, "port": b.port})
            }
            "listGroups" => json!(
                wire::list_groups(bytes, v)?
                    .iter()
                    .map(|g| json!({"id": g.id, "protocol": g.protocol_type, "state": g.state, "type": g.kind}))
                    .collect::<Vec<_>>()
            ),
            "describeGroups" => json!(
                wire::describe_groups(bytes, v)?
                    .iter()
                    .map(|g| json!({
                        "id": g.id, "error": g.error, "state": g.state, "protocol": g.protocol_type, "assignor": g.assignor,
                        "members": g.members.iter().map(|m| json!([m.id, m.client, m.host])).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>()
            ),
            "offsetFetch" => Value::Object(
                wire::offset_fetch(bytes, v)?
                    .iter()
                    .map(|(topic, partitions)| {
                        (topic.clone(), Value::Object(partitions.iter().map(|(k, o)| (k.to_string(), json!(o.to_string()))).collect()))
                    })
                    .collect(),
            ),
            "saslHandshake" => {
                let (code, mechanisms) = wire::sasl_handshake(bytes)?;
                json!({"code": code, "mechanisms": mechanisms})
            }
            "saslSession" => {
                let (token, lifetime) = wire::sasl_session(bytes, v)?;
                json!({"token": hex(&token), "lifetime": lifetime.to_string()})
            }
            _ => Value::Null,
        })
    })();
    answer.unwrap_or_else(|error| failure(&error))
}

#[test]
fn answers() {
    overterm_answers::load("database", "kafka-wire-answers")
        .check(|input| parsed(text(input, "call"), version(input), &unhex(text(input, "bytes"))));
}

#[test]
fn garbled_answers_never_panic() {
    let calls = [
        "apiVersions",
        "metadata",
        "listOffsets",
        "fetch",
        "produce",
        "findCoordinator",
        "listGroups",
        "describeGroups",
        "offsetFetch",
        "saslHandshake",
        "saslSession",
    ];
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for round in 0..3000u64 {
        let length = (round % 64) as usize;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            bytes.push((state >> 33) as u8);
        }
        for (at, call) in calls.iter().enumerate() {
            let _ = parsed(call, ((round as usize + at) % 19) as i16, &bytes);
        }
        let _ = wire::messages(&bytes, 0, usize::MAX, &mut |_, it| Ok(it.to_vec()));
        let _ = wire::answer(&bytes);
    }
}

#[test]
fn messages() {
    overterm_answers::load("database", "kafka-wire-messages").check(|input| {
        let records = unhex(text(input, "records"));
        let from: i64 = text(input, "from").parse().unwrap_or(0);
        let wanted = match input["wanted"].as_i64() {
            Some(n) if n >= 0 => n as usize,
            _ => usize::MAX,
        };
        let mut inflate = |codec: Codec, payload: &[u8]| -> Result<Vec<u8>, Failure> {
            if codec == Codec::Zstd {
                return Ok(payload.iter().rev().copied().collect());
            }
            Err(Failure::new(format!("No {} here ({} bytes).", codec.name(), payload.len())))
        };
        match wire::messages(&records, from, wanted, &mut inflate) {
            Ok((messages, next)) => json!({
                "next": next.map(|it| it.to_string()),
                "messages": messages.iter().map(|m| json!({
                    "offset": m.offset.to_string(), "timestamp": m.timestamp.to_string(), "key": m.key.as_deref().map(hex),
                    "value": m.value.as_ref().map(|it| format!("{}/{}", hex(&it[..it.len().min(8)]), it.len())), "size": m.value_size,
                    "headers": m.headers.iter().map(|h| json!([h.key, h.value.as_deref().map(hex)])).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }),
            Err(error) => failure(&error),
        }
    });
}

#[test]
fn frames_errors_and_hashes() {
    overterm_answers::load("database", "kafka-wire-frames").check(|input| {
        match wire::answer(&unhex(text(input, "bytes"))) {
            Ok(Some((correlation, body, length))) => {
                json!({"correlation": correlation, "body": hex(&body), "length": length})
            }
            Ok(None) => Value::Null,
            Err(error) => failure(&error),
        }
    });
    overterm_answers::load("database", "kafka-wire-bodies").check(|input| {
        match wire::body(&unhex(text(input, "bytes")), api(text(input, "api")), version(input)) {
            Ok(body) => json!(hex(&body)),
            Err(error) => failure(&error),
        }
    });
    overterm_answers::load("database", "kafka-wire-errors")
        .check(|input| json!(wire::error(input["code"].as_i64().unwrap_or(0) as i16)));
    overterm_answers::load("database", "kafka-wire-hashes").check(|input| {
        let key = unhex(text(input, "key"));
        json!({"crc32c": wire::crc32c(&key).to_string(), "murmur2": wire::murmur2(&key), "of6": wire::partition(&key, 6), "of0": wire::partition(&key, 0)})
    });
}
