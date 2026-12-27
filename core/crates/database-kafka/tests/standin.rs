//! The driver against a stand-in Kafka broker in the test, speaking each
//! API at its oldest version this client takes: ApiVersions, SASL (PLAIN,
//! and SCRAM-SHA-512 with the proof checked), Metadata, ListOffsets, Fetch
//! (record batches as Produce writes them, one compressed with gzip),
//! Produce, and a group's coordinator, description and committed offsets.
//! No real broker, nothing beyond 127.0.0.1.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database::kafka_wire::{self as wire, Api, Reader, Writer};
use overterm_database::mongo::{Mechanism, Scram};
use overterm_database::result::DatabaseError;
use overterm_database_kafka::{KafkaConfig, KafkaDriver};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

/// partition → (value, timestamp) at each offset.
type Log = Arc<Mutex<BTreeMap<i32, Vec<(String, i64)>>>>;

#[derive(Clone)]
struct Broker {
    port: u16,
    mechanism: &'static str,
    log: Log,
    seen: Arc<Mutex<Vec<String>>>,
}

fn versions() -> Vec<(Api, i16)> {
    vec![
        (Api::Produce, 3),
        (Api::Fetch, 4),
        (Api::ListOffsets, 1),
        (Api::Metadata, 1),
        (Api::OffsetFetch, 2),
        (Api::FindCoordinator, 0),
        (Api::DescribeGroups, 0),
        (Api::ListGroups, 0),
        (Api::SaslHandshake, 1),
        (Api::ApiVersions, 0),
        (Api::SaslAuthenticate, 0),
    ]
}

fn string(w: &mut Writer, text: &str) {
    w.string(Some(text));
}

/// A batch of one message at `offset`, gzip'd when asked.
fn batch(offset: i64, value: &str, timestamp: i64, gzip: bool) -> Vec<u8> {
    let mut made = wire::batch(Some(b"k"), Some(value.as_bytes()), &[], timestamp);
    made[..8].copy_from_slice(&offset.to_be_bytes());
    if !gzip {
        return made;
    }
    // The records after the batch's header, compressed; attributes say gzip.
    let records = made[61..].to_vec();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&records).unwrap();
    let mut checked = made[21..61].to_vec();
    checked[1] = 1; // attributes: gzip
    checked.extend(encoder.finish().unwrap());
    let mut out = Vec::new();
    out.extend_from_slice(&offset.to_be_bytes());
    out.extend_from_slice(&((4 + 1 + 4 + checked.len()) as i32).to_be_bytes());
    out.extend_from_slice(&(-1i32).to_be_bytes());
    out.push(2);
    out.extend_from_slice(&wire::crc32c(&checked).to_be_bytes());
    out.extend_from_slice(&checked);
    out
}

struct Asked {
    api: i16,
    body: Vec<u8>,
}

fn answer(broker: &Broker, asked: &Asked, scram: &mut Option<(String, String)>) -> Vec<u8> {
    let mut w = Writer::new(false);
    let mut r = Reader::new(&asked.body, false);
    let api = versions().into_iter().find(|it| it.0.key() == asked.api).map(|it| it.0);
    broker.seen.lock().unwrap().push(api.map_or("?", Api::name).to_string());
    let log = broker.log.lock().unwrap().clone();
    match api {
        Some(Api::ApiVersions) => {
            w.int16(0);
            w.array(Some(&versions()), |w, (api, version)| {
                w.int16(api.key());
                w.int16(*version);
                w.int16(*version);
            });
        }
        Some(Api::SaslHandshake) => {
            let wanted = r.string().unwrap().unwrap_or_default();
            w.int16(if wanted == broker.mechanism { 0 } else { 33 });
            w.array(Some(&[broker.mechanism]), |w, it| string(w, it));
        }
        Some(Api::SaslAuthenticate) => {
            let token = r.data().unwrap().unwrap_or_default();
            let token = String::from_utf8_lossy(&token).into_owned();
            let (ok, back) = if broker.mechanism == "PLAIN" {
                (token == "\0ot\0otpass", String::new())
            } else if let Some((nonce, server_first)) = scram.take() {
                let expected = Scram::raw(Mechanism::Sha512, "ot", "otpass", &nonce)
                    .client_final(&server_first)
                    .unwrap();
                (token == expected.0, format!("v={}", base64(&expected.1)))
            } else {
                let nonce = token.split("r=").nth(1).unwrap_or_default().to_string();
                let first = format!("r={nonce}broker,s={},i=4096", base64(b"salty"));
                *scram = Some((nonce, first.clone()));
                (true, first)
            };
            w.int16(if ok { 0 } else { 58 });
            w.string(if ok { None } else { Some("Authentication failed during authentication due to invalid credentials with SASL mechanism SCRAM-SHA-512") });
            w.data(Some(back.as_bytes()));
        }
        Some(Api::Metadata) => {
            w.array(Some(&[1]), |w, id| {
                w.int32(*id);
                string(w, "127.0.0.1");
                w.int32(i32::from(broker.port));
                w.string(None);
            });
            w.int32(1);
            w.array(Some(&["orders"]), |w, name| {
                w.int16(0);
                string(w, name);
                w.bool(false);
                w.array(Some(&[0, 1]), |w, index| {
                    w.int16(0);
                    w.int32(*index);
                    w.int32(1);
                    w.array(Some(&[1]), |w, it| w.int32(*it));
                    w.array(Some(&[1]), |w, it| w.int32(*it));
                });
            });
        }
        Some(Api::ListOffsets) => {
            r.int32().unwrap();
            let asks = r
                .array(|r| {
                    let name = r.string()?.unwrap_or_default();
                    let parts = r.array(|r| Ok((r.int32()?, r.int64()?)))?;
                    Ok((name, parts))
                })
                .unwrap();
            w.array(Some(&asks), |w, (name, parts)| {
                string(w, name);
                w.array(Some(parts), |w, (index, at)| {
                    let count = log.get(index).map_or(0, Vec::len) as i64;
                    w.int32(*index);
                    w.int16(0);
                    w.int64(-1);
                    w.int64(if *at == wire::EARLIEST { 0 } else { count });
                });
            });
        }
        Some(Api::Fetch) => {
            for _ in 0..4 {
                r.int32().unwrap();
            }
            r.int8().unwrap();
            let asks = r
                .array(|r| {
                    let name = r.string()?.unwrap_or_default();
                    let parts = r.array(|r| {
                        let ask = (r.int32()?, r.int64()?);
                        r.int32()?;
                        Ok(ask)
                    })?;
                    Ok((name, parts))
                })
                .unwrap();
            w.int32(0);
            w.array(Some(&asks), |w, (name, parts)| {
                string(w, name);
                w.array(Some(parts), |w, (index, from)| {
                    let messages = log.get(index).cloned().unwrap_or_default();
                    let mut records = Vec::new();
                    for (offset, (value, at)) in messages.iter().enumerate() {
                        if offset as i64 >= *from {
                            records.extend(batch(offset as i64, value, *at, *index == 1));
                        }
                    }
                    w.int32(*index);
                    w.int16(0);
                    w.int64(messages.len() as i64);
                    w.int64(messages.len() as i64);
                    w.array::<i64>(Some(&[]), |_, _| {});
                    w.data(Some(&records));
                });
            });
        }
        Some(Api::Produce) => {
            r.string().unwrap();
            r.int16().unwrap();
            r.int32().unwrap();
            let asks = r
                .array(|r| {
                    let name = r.string()?.unwrap_or_default();
                    let parts = r.array(|r| Ok((r.int32()?, r.data()?.unwrap_or_default())))?;
                    Ok((name, parts))
                })
                .unwrap();
            let (name, parts) = &asks[0];
            let (index, records) = &parts[0];
            let mut read = |codec, bytes: &[u8]| {
                assert_eq!(codec, wire::Codec::None);
                Ok(bytes.to_vec())
            };
            let (messages, _) = wire::messages(records, 0, 10, &mut read).unwrap();
            let value = String::from_utf8_lossy(messages[0].value.as_deref().unwrap()).into_owned();
            let mut kept = broker.log.lock().unwrap();
            let partition = kept.entry(*index).or_default();
            partition.push((value, 9000));
            let offset = partition.len() as i64 - 1;
            w.array(Some(std::slice::from_ref(name)), |w, name| {
                string(w, name);
                w.array(Some(&[*index]), |w, index| {
                    w.int32(*index);
                    w.int16(0);
                    w.int64(offset);
                    w.int64(-1);
                });
            });
            w.int32(0);
        }
        Some(Api::FindCoordinator) => {
            w.int16(0);
            w.int32(1);
            string(&mut w, "127.0.0.1");
            w.int32(i32::from(broker.port));
        }
        Some(Api::ListGroups) => {
            w.int16(0);
            w.array(Some(&["billing"]), |w, id| {
                string(w, id);
                string(w, "consumer");
            });
        }
        Some(Api::DescribeGroups) => {
            w.array(Some(&["billing"]), |w, id| {
                w.int16(0);
                string(w, id);
                string(w, "Stable");
                string(w, "consumer");
                string(w, "range");
                w.array(Some(&["m1"]), |w, member| {
                    string(w, member);
                    string(w, "app");
                    string(w, "/10.0.0.1");
                    w.data(Some(&[]));
                    w.data(Some(&[]));
                });
            });
        }
        Some(Api::OffsetFetch) => {
            w.array(Some(&["orders"]), |w, name| {
                string(w, name);
                w.array(Some(&[(0, 1i64), (1, 2)]), |w, (index, offset)| {
                    w.int32(*index);
                    w.int64(*offset);
                    w.string(Some(""));
                    w.int16(0);
                });
            });
            w.int16(0);
        }
        _ => panic!("an API the stand-in doesn't answer: {}", asked.api),
    }
    w.bytes
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

async fn serve(mut socket: TcpStream, broker: Broker) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut scram = None;
    let mut chunk = [0u8; 8192];
    loop {
        while buffer.len() >= 4 {
            let size = i32::from_be_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
            if buffer.len() < 4 + size {
                break;
            }
            let frame: Vec<u8> = buffer.drain(..4 + size).skip(4).collect();
            let mut r = Reader::new(&frame, false);
            let api = r.int16().unwrap();
            let _version = r.int16().unwrap();
            let correlation = r.int32().unwrap();
            let _client = r.string().unwrap();
            let body = frame[frame.len() - r.remaining()..].to_vec();
            let said = answer(&broker, &Asked { api, body }, &mut scram);
            let mut out = ((said.len() + 4) as i32).to_be_bytes().to_vec();
            out.extend_from_slice(&correlation.to_be_bytes());
            out.extend(said);
            if socket.write_all(&out).await.is_err() {
                return;
            }
        }
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
}

struct Standin {
    runtime: tokio::runtime::Runtime,
    broker: Broker,
}

impl Standin {
    fn start(mechanism: &'static str) -> Standin {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        let log: BTreeMap<i32, Vec<(String, i64)>> = BTreeMap::from([
            (0, vec![("a0".into(), 1000), ("a1".into(), 2000), ("a2".into(), 3000)]),
            (1, vec![("b0".into(), 1500), ("b1".into(), 2500)]),
        ]);
        let broker =
            Broker { port, mechanism, log: Arc::new(Mutex::new(log)), seen: Arc::default() };
        let serving = broker.clone();
        runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, serving.clone()));
            }
        });
        Standin { runtime, broker }
    }

    fn driver(&self, password: &str) -> KafkaDriver {
        let config = KafkaConfig {
            host: format!("127.0.0.1:{}", self.broker.port),
            port: None,
            user: "ot".into(),
            password: Some(Zeroizing::new(password.into())),
            mechanism: self.broker.mechanism.into(),
            ssl_mode: SslMode::Disable,
            ca_file: String::new(),
            server_name: None,
            read_only: false,
            one_address: false,
        };
        KafkaDriver::new(config, self.runtime.handle().clone())
    }
}

fn run(driver: &KafkaDriver, statement: &str) -> overterm_database::result::QueryResult {
    block_on(driver.execute(statement, 100)).unwrap_or_else(|error| panic!("{statement}: {error}"))
}

fn column(result: &overterm_database::result::QueryResult, name: &str) -> Vec<Option<String>> {
    let at = result.columns.iter().position(|it| it == name).expect(name);
    result.rows.iter().map(|row| row[at].clone()).collect()
}

#[test]
fn topics_and_their_partitions_with_offsets() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let topics = run(&driver, "TOPICS");
    assert_eq!(topics.columns, ["topic", "partitions", "replication", "messages", "internal"]);
    assert_eq!(
        topics.rows,
        vec![["orders", "2", "1", "5", "false"].map(|it| Some(it.to_string())).to_vec()]
    );
    let described = run(&driver, "DESCRIBE orders");
    assert_eq!(column(&described, "latest"), [Some("3".to_string()), Some("2".into())]);
    assert_eq!(column(&described, "messages"), [Some("3".to_string()), Some("2".into())]);
    let seen = standin.broker.seen.lock().unwrap().clone();
    assert_eq!(&seen[..3], ["ApiVersions", "SaslHandshake", "SaslAuthenticate"]);
}

#[test]
fn peek_reads_by_offset_the_newest_first_and_opens_gzip() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let newest = run(&driver, "PEEK orders 3");
    assert_eq!(newest.columns, ["partition", "offset", "timestamp", "key", "value", "headers"]);
    assert_eq!(
        column(&newest, "value"),
        [Some("a2".to_string()), Some("b1".into()), Some("a1".into())]
    );
    let all = run(&driver, "PEEK orders 10 FROM BEGINNING");
    assert_eq!(
        column(&all, "value"),
        ["a0", "a1", "a2", "b0", "b1"].map(|it| Some(it.to_string()))
    );
    let one = run(&driver, "PEEK orders 10 PARTITION 1 FROM 1");
    assert_eq!(column(&one, "value"), [Some("b1".to_string())]);
    assert_eq!(column(&one, "key"), [Some("k".to_string())]);
    let Err(DatabaseError::Failed(said, _)) =
        block_on(driver.execute("PEEK orders 1 PARTITION 7", 10))
    else {
        panic!("refused")
    };
    assert_eq!(said, "“orders” has partitions 0–1; there is no 7.");
    assert!(
        !standin.broker.seen.lock().unwrap().iter().any(|it| it.contains("Commit")),
        "no group of its own"
    );
}

#[test]
fn publish_writes_one_record_to_the_leader() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let published = run(&driver, "PUBLISH orders PARTITION 0 hello");
    assert_eq!(published.affected, Some(1));
    assert_eq!(published.message.as_deref(), Some("Published to orders, partition 0, offset 3."));
    assert_eq!(standin.broker.log.lock().unwrap()[&0][3].0, "hello");
}

#[test]
fn groups_and_their_lag() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let groups = run(&driver, "GROUPS");
    assert_eq!(
        groups.rows,
        vec![["billing", "Stable", "consumer", "1"].map(|it| Some(it.to_string())).to_vec()]
    );
    let lag = run(&driver, "LAG billing");
    assert_eq!(column(&lag, "lag"), [Some("2".to_string()), Some("0".into())]);
    let Err(DatabaseError::Failed(said, _)) = block_on(driver.execute("LAG nobody", 10)) else {
        panic!("refused")
    };
    assert_eq!(said, "No consumer group “nobody” in this cluster.");
}

#[test]
fn the_catalog_is_topics_and_groups() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    assert_eq!(block_on(driver.schemas()).unwrap(), ["topics", "groups"]);
    let tables = block_on(driver.tables("topics")).unwrap();
    assert_eq!(tables[0].detail.as_deref(), Some("2 partitions"));
    let columns = block_on(driver.columns("topics")).unwrap();
    assert_eq!(columns[0].name, "partition 0");
    assert_eq!(columns[0].kind, "0–3 · leader 1");
    let lag = block_on(driver.columns("groups")).unwrap();
    assert_eq!((lag[0].name.as_str(), lag[0].kind.as_str()), ("orders/0", "lag 2"));
}

#[test]
fn scram_signs_in_and_a_wrong_password_is_said() {
    let standin = Standin::start("SCRAM-SHA-512");
    block_on(standin.driver("otpass").connect()).expect("signed in");
    let said = block_on(standin.driver("nope").connect()).expect_err("refused").to_string();
    assert!(said.starts_with("Authentication failed"), "{said}");
    assert!(said.ends_with("— the user or the password is wrong."), "{said}");
}

#[test]
fn what_isnt_here_yet_is_said() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let said = block_on(driver.execute("CONFIGS orders", 10)).unwrap_err().to_string();
    assert_eq!(said, "CONFIGS isn't in this version of Overterm yet.");
}
