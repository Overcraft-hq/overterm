//! Confluent-framed values read through a Schema Registry (Swift's
//! `KafkaSchemaTests`): Avro's binary encoding and Protobuf's wire format
//! against the registry's schema text, bounded since a topic's bytes are
//! anybody's; the registry's REST API against a stand-in registry on
//! 127.0.0.1; PEEK's rows with a `schema` column. The expected texts are
//! Swift's own tests'. Nothing beyond 127.0.0.1.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use futures::executor::block_on;
use overterm_database::kafka_wire::Message;
use overterm_database_kafka::schema::{self, Schema, avro, protobuf};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zeroize::Zeroizing;

// MARK: Writing values by hand, as the serializers do

fn avro_long(n: i64) -> Vec<u8> {
    varint(((n << 1) ^ (n >> 63)).cast_unsigned())
}

fn avro_string(s: &str) -> Vec<u8> {
    let mut out = avro_long(s.len() as i64);
    out.extend_from_slice(s.as_bytes());
    out
}

fn varint(n: u64) -> Vec<u8> {
    let mut v = n;
    let mut out = Vec::new();
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            return out;
        }
    }
}

fn tag(number: u64, wire: u64) -> Vec<u8> {
    varint(number << 3 | wire)
}

fn length_delimited(number: u64, bytes: &[u8]) -> Vec<u8> {
    [tag(number, 2), varint(bytes.len() as u64), bytes.to_vec()].concat()
}

fn framed(id: i32, payload: &[u8]) -> Vec<u8> {
    [vec![0], id.to_be_bytes().to_vec(), payload.to_vec()].concat()
}

// MARK: Avro

const ORDER: &str = r#"{"type": "record", "name": "Order", "namespace": "shop", "fields": [
  {"name": "id", "type": "long"},
  {"name": "customer", "type": "string"},
  {"name": "tags", "type": {"type": "array", "items": "string"}},
  {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID", "SHIPPED"]}},
  {"name": "note", "type": ["null", "string"], "default": null},
  {"name": "price", "type": {"type": "bytes", "logicalType": "decimal", "precision": 10, "scale": 2}},
  {"name": "placed", "type": {"type": "long", "logicalType": "timestamp-millis"}},
  {"name": "counts", "type": {"type": "map", "values": "int"}},
  {"name": "paid", "type": "boolean"},
  {"name": "weight", "type": "double"},
  {"name": "address", "type": {"type": "record", "name": "Address", "fields": [{"name": "city", "type": "string"}]}},
  {"name": "previous", "type": ["null", "Address"]}
]}"#;

#[test]
fn an_avro_record() {
    let schema = avro::parse(ORDER, &[]).unwrap();
    let mut bytes = [avro_long(42), avro_string("ada")].concat();
    bytes.extend([avro_long(2), avro_string("a"), avro_string("b"), avro_long(0)].concat()); // tags
    bytes.extend(avro_long(1)); // PAID
    bytes.extend([avro_long(1), avro_string("leave at door")].concat()); // note: the string branch
    bytes.extend([avro_long(2), vec![0x04, 0xD2]].concat()); // 1234 → 12.34
    bytes.extend(avro_long(1_700_000_000_000));
    // A block with its size.
    bytes.extend(
        [avro_long(-1), avro_long(4), avro_string("x"), avro_long(7), avro_long(0)].concat(),
    );
    bytes.push(1);
    bytes.extend(2.5f64.to_bits().to_le_bytes());
    bytes.extend(avro_string("Paris"));
    bytes.extend(avro_long(0)); // previous: null
    assert_eq!(
        avro::decode(&bytes, &schema).unwrap().text(),
        r#"{"id":42,"customer":"ada","tags":["a","b"],"status":"PAID","note":"leave at door","price":12.34,"placed":"2023-11-14T22:13:20.000Z","counts":{"x":7},"paid":true,"weight":2.5,"address":{"city":"Paris"},"previous":null}"#
    );
    // A negative decimal, and one under its scale.
    assert_eq!(avro::decimal(&[0xFF, 0x85], 2), "-1.23");
    assert_eq!(avro::decimal(&[0x05], 3), "0.005");
}

#[test]
fn avro_refuses_what_isnt_its_writers() {
    let schema = avro::parse(
        r#"{"type": "record", "name": "R", "fields": [{"name": "n", "type": "int"}]}"#,
        &[],
    )
    .unwrap();
    let left = avro::decode(&[avro_long(1), vec![9]].concat(), &schema).unwrap_err();
    assert!(left.0.contains("left after"), "{left}");
    assert!(avro::decode(&[0x80], &schema).is_err(), "a varint cut short");
    assert!(
        avro::decode(&avro_long(i64::from(i32::MAX) + 1), &schema).is_err(),
        "an int out of range"
    );
    // A block claiming a billion nulls: refused before any is made.
    let nulls = avro::parse(r#"{"type": "array", "items": "null"}"#, &[]).unwrap();
    assert!(avro::decode(&[avro_long(1_000_000_000), avro_long(0)].concat(), &nulls).is_err());
    // Blocks of nulls that add up past the cap.
    let mut many: Vec<u8> = (0..20).flat_map(|_| avro_long(10_000)).collect();
    many.extend(avro_long(0));
    assert!(avro::decode(&many, &nulls).is_err());
    // A recursive list as deep as its bytes allow: stopped at the depth bound, never the stack.
    let list = avro::parse(
        r#"{"type": "record", "name": "Node", "fields": [{"name": "next", "type": ["null", "Node"]}]}"#,
        &[],
    )
    .unwrap();
    let mut deep = vec![2u8; 5000];
    deep.push(0);
    let said = avro::decode(&deep, &list).unwrap_err();
    assert!(said.0.contains("deep"), "{said}");
    assert!(avro::decode(&[2, 2, 0], &list).is_ok());
    // A schema naming a type it doesn't define, or not JSON.
    assert!(
        avro::parse(
            r#"{"type": "record", "name": "R", "fields": [{"name": "x", "type": "Missing"}]}"#,
            &[]
        )
        .is_err()
    );
    assert!(avro::parse("syntax = \"proto3\";", &[]).is_err());
}

#[test]
fn avro_references() {
    let address = r#"{"type": "record", "name": "Address", "namespace": "shop", "fields": [{"name": "city", "type": "string"}]}"#;
    let customer = r#"{"type": "record", "name": "Customer", "namespace": "shop", "fields": [{"name": "home", "type": "shop.Address"}]}"#;
    let schema = avro::parse(customer, &[address.to_string()]).unwrap();
    assert_eq!(
        avro::decode(&avro_string("Oslo"), &schema).unwrap().text(),
        r#"{"home":{"city":"Oslo"}}"#
    );
}

// MARK: Protobuf

const PROTO: &str = r#"syntax = "proto3";
package shop.v1;
import "google/protobuf/timestamp.proto";
option java_package = "com.example.shop";

// An order, as the checkout writes it.
message Order {
  int64 id = 1;
  string customer = 2 [deprecated = true];
  repeated int32 quantities = 3;
  Status status = 4;
  map<string, int32> counts = 5;
  Line line = 6;
  oneof payment {
    string card = 7;
    bytes token = 8;
  }
  sint32 delta = 9;
  double weight = 10;
  reserved 11, 12;
  message Line { string sku = 1; repeated string notes = 2; }
  enum Status { NEW = 0; PAID = 1; }
}
message Refund { int64 order = 1; }
service Shop { rpc Place (Order) returns (Order); }
"#;

#[test]
fn a_protobuf_message() {
    let pool = protobuf::parse(PROTO, &[]).unwrap();
    assert_eq!(pool.top_level, [".shop.v1.Order", ".shop.v1.Refund"]);
    let mut bytes = [tag(1, 0), varint(42)].concat();
    bytes.extend(length_delimited(2, b"ada"));
    bytes.extend(length_delimited(3, &[varint(1), varint(2), varint(300)].concat())); // packed
    bytes.extend([tag(4, 0), varint(1)].concat());
    bytes.extend(length_delimited(5, &[length_delimited(1, b"x"), tag(2, 0), varint(7)].concat()));
    bytes.extend(length_delimited(
        6,
        &[length_delimited(1, b"SKU-1"), length_delimited(2, b"gift")].concat(),
    ));
    bytes.extend(length_delimited(7, b"visa"));
    bytes.extend([tag(9, 0), varint(3)].concat()); // sint32 -2
    bytes.extend([tag(10, 1), 1.5f64.to_bits().to_le_bytes().to_vec()].concat());
    bytes.extend([tag(99, 0), varint(5)].concat()); // a field this schema doesn't know
    // Message indexes: a lone 0 is the first message.
    let with_index = [vec![0], bytes].concat();
    let (name, start) = protobuf::message_name(&with_index, &pool).unwrap();
    assert_eq!(name, ".shop.v1.Order");
    assert_eq!(
        protobuf::decode(&with_index[start..], &name, &pool).unwrap().text(),
        r#"{"id":42,"customer":"ada","quantities":[1,2,300],"status":"PAID","counts":{"x":7},"line":{"sku":"SKU-1","notes":["gift"]},"card":"visa","delta":-2,"weight":1.5,"99":5}"#
    );
    // [1] (count 1, index 1 — zigzag 2 and 2): the second top-level message.
    let refund = [vec![2, 2], tag(1, 0), varint(7)].concat();
    assert_eq!(protobuf::message_name(&refund, &pool).unwrap().0, ".shop.v1.Refund");
    // [0, 0]: Order's first nested message, Line.
    assert_eq!(protobuf::message_name(&[4, 0, 0], &pool).unwrap().0, ".shop.v1.Order.Line");
    assert!(protobuf::message_name(&[2, 10], &pool).is_err(), "no message 5");
}

#[test]
fn protobuf_by_field_numbers() {
    let nested = [length_delimited(1, b"inner"), tag(2, 0), varint(9)].concat();
    let bytes = [
        tag(1, 0),
        varint(150),
        length_delimited(2, b"hello"),
        length_delimited(3, &nested),
        tag(4, 0),
        varint(1),
        tag(4, 0),
        varint(2),
    ]
    .concat();
    let by_number = r#"{"1":150,"2":"hello","3":{"1":"inner","2":9},"4":[1,2]}"#;
    assert_eq!(protobuf::decode_by_numbers(&bytes).unwrap().text(), by_number);
    // A schema that can't be read: the value by number, said so.
    let unread =
        Schema::Unread { schema_type: "PROTOBUF".into(), why: "the .proto ends early".into() };
    let decoded = schema::decode(&[vec![0], bytes].concat(), 9, &unread);
    assert_eq!(decoded.json.as_deref(), Some(by_number));
    assert_eq!(decoded.said, "Protobuf #9 by field number");
    assert!(decoded.problem.unwrap().contains("by field number"));
    // Bytes that aren't protobuf at all: shown as they are.
    let junk = schema::decode(
        &[0, 0x07, 0x01],
        9,
        &Schema::Unread { schema_type: "PROTOBUF".into(), why: "x".into() },
    );
    assert_eq!(junk.json, None);
    assert!(junk.said.contains("not decoded"), "{}", junk.said);
}

#[test]
fn protobuf_bounds() {
    // A message nested in itself as deep as the bytes go.
    let pool = protobuf::parse("message N { N next = 1; }", &[]).unwrap();
    let mut bytes: Vec<u8> = Vec::new();
    for _ in 0..200 {
        bytes = length_delimited(1, &bytes);
    }
    let said = protobuf::decode(&bytes, ".N", &pool).unwrap_err();
    assert!(said.0.contains("deep"), "{said}");
    // By number: nested as far as the bound, the rest shown as bytes — never the stack.
    let started = Instant::now();
    assert!(protobuf::decode_by_numbers(&bytes).is_ok());
    assert!(started.elapsed().as_secs() < 1);
    // A length past the end, a wire type that isn't one.
    assert!(protobuf::decode_by_numbers(&[tag(1, 2), varint(100)].concat()).is_err());
    assert!(protobuf::decode_by_numbers(&tag(1, 7)).is_err());
    // A .proto that isn't one.
    assert!(protobuf::parse("message { = ; }", &[]).is_err());
}

// MARK: The frame and the registry's address

#[test]
fn the_frame() {
    assert_eq!(schema::frame(Some(b"{\"id\": 1}")), None, "text isn't framed");
    assert_eq!(schema::frame(Some(&[0, 0, 0, 0])), None, "too short");
    assert_eq!(schema::frame(Some(&[0, 0, 0, 0, 0, 1])), None, "id 0 isn't a schema");
    let bytes = framed(258, &[7, 8]);
    assert_eq!(schema::frame(Some(&bytes)), Some((258, &[7u8, 8][..])));
}

#[test]
fn the_registrys_address() {
    assert_eq!(schema::url(""), None);
    let url = schema::url("https://registry.example.com:8081/").unwrap();
    assert_eq!(url.shown(), "https://registry.example.com:8081");
    assert_eq!((url.tls, url.port, url.path.as_str()), (true, 8081, ""));
    let under = schema::url("http://127.0.0.1/registry/").unwrap();
    assert_eq!((under.port, under.path.as_str()), (80, "/registry"));
    assert_eq!(schema::url("registry:8081"), None);
    assert_eq!(schema::url("https://key:secret@registry.example.com"), None);
    assert_eq!(schema::problem(""), None);
    assert!(
        schema::problem("https://key:secret@registry.example.com").unwrap().contains("own fields")
    );
    assert!(schema::problem("ftp://registry").unwrap().contains("http:// or https://"));
    assert!(schema::problem("https://registry.example.com/?a=1").is_some(), "no query");
    assert_eq!(schema::problem("http://127.0.0.1:8081"), None);
}

// MARK: A registry on 127.0.0.1

/// A Confluent Schema Registry's two GETs (Swift's `FakeSchemaRegistry`):
/// `/schemas/ids/<id>` and `/subjects/<subject>/versions/<version>`, and
/// `/subjects`; Basic auth when a user is set. Every path asked, kept.
struct StandinRegistry {
    runtime: tokio::runtime::Runtime,
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

/// One schema as the registry keeps it: (schemaType, text, references).
type Entry = (Option<&'static str>, String, Vec<(&'static str, &'static str, i64)>);

impl StandinRegistry {
    fn start(
        schemas: BTreeMap<i32, Entry>,
        subjects: BTreeMap<(String, i64), i32>,
        login: Option<(&'static str, &'static str)>,
    ) -> StandinRegistry {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = seen.clone();
        let (schemas, subjects) = (Arc::new(schemas), Arc::new(subjects));
        runtime.spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (kept, schemas, subjects) = (kept.clone(), schemas.clone(), subjects.clone());
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !request.windows(4).any(|it| it == b"\r\n\r\n") {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => request.extend_from_slice(&chunk[..read]),
                        }
                    }
                    let text = String::from_utf8_lossy(&request).into_owned();
                    let path = text.split(' ').nth(1).unwrap_or_default().to_string();
                    kept.lock().unwrap().push(path.clone());
                    let authorized = login.is_none_or(|(user, password)| {
                        use base64::Engine as _;
                        let token = base64::engine::general_purpose::STANDARD
                            .encode(format!("{user}:{password}"));
                        text.lines().any(|line| {
                            line.eq_ignore_ascii_case(&format!("authorization: Basic {token}"))
                        })
                    });
                    let (status, body) = if !authorized {
                        (401, json!({"error_code": 40101, "message": "Unauthorized"}))
                    } else {
                        answer(&path, &schemas, &subjects)
                    };
                    let body = body.to_string();
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/vnd.schemaregistry.v1+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        StandinRegistry { runtime, port, seen }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn registry(&self, user: &str, password: &str) -> schema::Registry {
        let net = overterm_net::Net::new().unwrap();
        let password = (!password.is_empty()).then(|| Zeroizing::new(password.to_string()));
        schema::Registry::new(&net, &self.url(), user, password).expect("an address")
    }
}

fn entry_json(entry: &Entry) -> serde_json::Value {
    let mut out = json!({"schema": entry.1});
    if let Some(kind) = entry.0 {
        out["schemaType"] = json!(kind);
    }
    if !entry.2.is_empty() {
        out["references"] = entry
            .2
            .iter()
            .map(|(name, subject, version)| json!({"name": name, "subject": subject, "version": version}))
            .collect();
    }
    out
}

fn answer(
    path: &str,
    schemas: &BTreeMap<i32, Entry>,
    subjects: &BTreeMap<(String, i64), i32>,
) -> (u16, serde_json::Value) {
    let missing = (404, json!({"error_code": 40403, "message": "Schema not found"}));
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match parts.as_slice() {
        ["subjects"] => {
            let names: std::collections::BTreeSet<&String> =
                subjects.keys().map(|it| &it.0).collect();
            (200, json!(names))
        }
        ["schemas", "ids", id] => match id.parse().ok().and_then(|id: i32| schemas.get(&id)) {
            Some(entry) => (200, entry_json(entry)),
            None => missing,
        },
        ["subjects", subject, "versions", version] => {
            let found = version
                .parse::<i64>()
                .ok()
                .and_then(|v| subjects.get(&((*subject).to_string(), v)))
                .and_then(|id| schemas.get(id).map(|entry| (id, entry)));
            match found {
                Some((id, entry)) => {
                    let mut out = entry_json(entry);
                    out["id"] = json!(id);
                    out["subject"] = json!(subject);
                    (200, out)
                }
                None => missing,
            }
        }
        _ => missing,
    }
}

const ADDRESS: &str = r#"{"type": "record", "name": "Address", "namespace": "shop", "fields": [{"name": "city", "type": "string"}]}"#;

#[test]
fn the_registry_fetches_by_id_and_keeps() {
    let schemas = BTreeMap::from([
        (10, (None, ADDRESS.to_string(), vec![])),
        (
            11,
            (
                None,
                r#"{"type": "record", "name": "Customer", "namespace": "shop", "fields": [{"name": "home", "type": "shop.Address"}]}"#.to_string(),
                vec![("shop.Address", "shop.Address", 1)],
            ),
        ),
        (12, (Some("PROTOBUF"), PROTO.to_string(), vec![])),
        (13, (Some("JSON"), r#"{"type": "object"}"#.to_string(), vec![])),
    ]);
    let subjects = BTreeMap::from([(("shop.Address".to_string(), 1), 10)]);
    let standin = StandinRegistry::start(schemas, subjects, Some(("key", "secret")));

    let refused = standin.registry("key", "wrong");
    let said = standin.runtime.block_on(refused.schema(11)).unwrap_err();
    assert!(said.0.contains("refused"), "{said}");

    let client = standin.registry("key", "secret");
    let Schema::Avro(customer) = standin.runtime.block_on(client.schema(11)).unwrap() else {
        panic!("schema 11 is Avro")
    };
    assert_eq!(
        avro::decode(&avro_string("Oslo"), &customer).unwrap().text(),
        r#"{"home":{"city":"Oslo"}}"#
    );
    let asked = standin.seen.lock().unwrap().len();
    standin.runtime.block_on(client.schema(11)).unwrap();
    assert_eq!(
        standin.seen.lock().unwrap().len(),
        asked,
        "kept for the connection, not fetched again"
    );
    assert!(
        standin.seen.lock().unwrap().iter().any(|it| it == "/subjects/shop.Address/versions/1"),
        "{:?}",
        standin.seen.lock().unwrap()
    );
    let Schema::Protobuf(pool) = standin.runtime.block_on(client.schema(12)).unwrap() else {
        panic!("schema 12 is Protobuf")
    };
    let order =
        schema::decode(&[vec![0], tag(1, 0), varint(5)].concat(), 12, &Schema::Protobuf(pool));
    assert_eq!(order.json.as_deref(), Some(r#"{"id":5}"#));
    assert_eq!(order.said, "Protobuf #12 shop.v1.Order");
    let json_schema = standin.runtime.block_on(client.schema(13)).unwrap();
    assert_eq!(schema::decode(br#"{"a":1}"#, 13, &json_schema).json.as_deref(), Some(r#"{"a":1}"#));
    assert_eq!(standin.runtime.block_on(client.subjects()).unwrap(), 1);
    let none = standin.runtime.block_on(client.schema(99)).unwrap_err();
    assert!(none.0.contains("no such schema"), "{none}");
    // A failure is remembered a minute: not asked again at once.
    let before = standin.seen.lock().unwrap().len();
    let _ = standin.runtime.block_on(client.schema(99));
    assert_eq!(standin.seen.lock().unwrap().len(), before);
}

#[test]
fn peek_shows_decoded_values_with_a_schema_column() {
    // The rows from framed values, without a broker: the path PEEK takes
    // after its fetch (the broker's own test is in `standin.rs`).
    let schemas = BTreeMap::from([(
        3,
        (
            None,
            r#"{"type": "record", "name": "R", "fields": [{"name": "n", "type": "int"}]}"#
                .to_string(),
            vec![],
        ),
    )]);
    let standin = StandinRegistry::start(schemas, BTreeMap::new(), None);
    let registry = standin.registry("", "");
    let message = |offset, key: Option<&[u8]>, value: Vec<u8>| Message {
        partition: 0,
        offset,
        timestamp: 0,
        key: key.map(<[u8]>::to_vec),
        value_size: value.len(),
        value: Some(value),
        headers: vec![],
    };
    let messages = [
        message(0, Some(b"k"), framed(3, &avro_long(21))),
        message(1, None, b"plain".to_vec()),
        message(2, None, framed(4, &[1])),
    ];
    let result =
        standin.runtime.block_on(overterm_database_kafka::rows(&messages, Some(&registry)));
    assert_eq!(result.columns.last().map(String::as_str), Some("schema"));
    assert_eq!(result.rows[0][4].as_deref(), Some(r#"{"n":21}"#));
    assert_eq!(result.rows[0][6].as_deref(), Some("Avro #3"));
    assert_eq!(result.rows[1][4].as_deref(), Some("plain"));
    assert_eq!(result.rows[1][6], None);
    let undecoded = result.rows[2][4].clone().unwrap();
    assert!(
        undecoded.starts_with("0x0000000004"),
        "undecodable: the bytes as before — {undecoded}"
    );
    assert!(result.rows[2][6].as_deref().unwrap().contains("not decoded"));
    assert!(result.message.as_deref().unwrap().contains("Schema 4"), "{:?}", result.message);
    // Without a registry: the columns as before.
    let plain = block_on(overterm_database_kafka::rows(&messages, None));
    assert_eq!(plain.columns, ["partition", "offset", "timestamp", "key", "value", "headers"]);
}
