//! The driver against a stand-in Kafka broker in the test, speaking each
//! API at its oldest version this client takes: ApiVersions, SASL (PLAIN,
//! SCRAM-SHA-512 with the proof checked, and GSSAPI with the system's
//! GSS-API acceptor against a real KDC — `gss`), Metadata, ListOffsets, Fetch
//! (record batches as Produce writes them, one compressed with gzip),
//! Produce, a group's coordinator, description and committed offsets, and
//! the admin APIs: CreateTopics, DeleteTopics, DescribeConfigs,
//! IncrementalAlterConfigs and an admin's OffsetCommit — in plain, or over
//! TLS asking for a client certificate (throwaway ones made for the tests,
//! `database-tls/tests/fixtures/mtls`). No real broker, nothing beyond
//! 127.0.0.1.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::{ClientCertificate, SslMode};
use overterm_database::console::kafka::TailStart;
use overterm_database::driver::Driver;
use overterm_database::kafka_wire::{self as wire, Api, Reader, Writer};
use overterm_database::mongo::{Mechanism, Scram};
use overterm_database::result::DatabaseError;
use overterm_database_kafka::identity::{self, ClientIdentity};
use overterm_database_kafka::oauth::OAuth;
use overterm_database_kafka::tail::{Reading, TailEvent, TopicSource};
use overterm_database_kafka::{KafkaConfig, KafkaDriver};
use overterm_logs::{FollowEvent, FollowState};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use zeroize::Zeroizing;

/// partition → (value, timestamp) at each offset.
type Log = Arc<Mutex<BTreeMap<i32, Vec<(String, i64)>>>>;
/// group → topic → partition → committed offset.
type Commits = Arc<Mutex<BTreeMap<String, BTreeMap<String, BTreeMap<i32, i64>>>>>;

#[derive(Clone)]
struct Broker {
    port: u16,
    mechanism: &'static str,
    log: Log,
    seen: Arc<Mutex<Vec<String>>>,
    /// Topic → its partitions.
    topics: Arc<Mutex<BTreeMap<String, i32>>>,
    /// The topic's own configs (orders').
    configs: Arc<Mutex<BTreeMap<String, String>>>,
    commits: Commits,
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
        (Api::CreateTopics, 2),
        (Api::DeleteTopics, 1),
        (Api::DescribeConfigs, 1),
        (Api::IncrementalAlterConfigs, 0),
        (Api::OffsetCommit, 2),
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

fn answer(
    broker: &Broker,
    asked: &Asked,
    scram: &mut Option<(String, String)>,
    gss: &mut gss::State,
) -> Vec<u8> {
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
        Some(Api::SaslAuthenticate) if broker.mechanism == "GSSAPI" => {
            let token = r.data().unwrap().unwrap_or_default();
            let (ok, back) = gss::round(broker, gss, &token);
            w.int16(if ok { 0 } else { 58 });
            w.string(if ok { None } else { Some("Authentication failed during authentication due to invalid credentials with SASL mechanism GSSAPI") });
            w.data(Some(&back));
        }
        Some(Api::SaslAuthenticate) => {
            let token = r.data().unwrap().unwrap_or_default();
            let token = String::from_utf8_lossy(&token).into_owned();
            let (ok, back) = if broker.mechanism == "OAUTHBEARER" {
                // The token server's first token is good; anything else is
                // refused with a challenge, then an error for the ^A after it.
                if token == "\u{1}" {
                    (false, String::new())
                } else if token == "n,,\u{1}auth=Bearer tok-1\u{1}\u{1}" {
                    (true, String::new())
                } else {
                    (true, r#"{"status":"invalid_token"}"#.to_string())
                }
            } else if broker.mechanism == "PLAIN" {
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
            let topics: Vec<(String, i32)> =
                broker.topics.lock().unwrap().iter().map(|(k, v)| (k.clone(), *v)).collect();
            w.array(Some(&topics), |w, (name, count)| {
                w.int16(0);
                string(w, name);
                w.bool(false);
                let indexes: Vec<i32> = (0..*count).collect();
                w.array(Some(&indexes), |w, index| {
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
                    if records.is_empty() {
                        // A broker holds a fetch while there is nothing new.
                        std::thread::sleep(std::time::Duration::from_millis(20));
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
            w.array(Some(&["billing", "idle"]), |w, id| {
                string(w, id);
                string(w, "consumer");
            });
        }
        Some(Api::DescribeGroups) => {
            let asked = r.array(|r| Ok(r.string()?.unwrap_or_default())).unwrap();
            w.array(Some(&asked), |w, id| {
                // billing has a consumer in it; idle is empty.
                let busy = id == "billing";
                w.int16(0);
                string(w, id);
                string(w, if busy { "Stable" } else { "Empty" });
                string(w, "consumer");
                string(w, if busy { "range" } else { "" });
                let members: &[&str] = if busy { &["m1"] } else { &[] };
                w.array(Some(members), |w, member| {
                    string(w, member);
                    string(w, "app");
                    string(w, "/10.0.0.1");
                    w.data(Some(&[]));
                    w.data(Some(&[]));
                });
            });
        }
        Some(Api::OffsetFetch) => {
            let group = r.string().unwrap().unwrap_or_default();
            let commits = broker.commits.lock().unwrap().get(&group).cloned().unwrap_or_default();
            let topics: Vec<(String, Vec<(i32, i64)>)> = commits
                .into_iter()
                .map(|(topic, offsets)| (topic, offsets.into_iter().collect()))
                .collect();
            w.array(Some(&topics), |w, (name, offsets)| {
                string(w, name);
                w.array(Some(offsets), |w, (index, offset)| {
                    w.int32(*index);
                    w.int64(*offset);
                    w.string(Some(""));
                    w.int16(0);
                });
            });
            w.int16(0);
        }
        Some(Api::OffsetCommit) => {
            let group = r.string().unwrap().unwrap_or_default();
            assert_eq!(r.int32().unwrap(), -1, "an admin's commit: no generation");
            assert_eq!(r.string().unwrap().as_deref(), Some(""), "no member");
            r.int64().unwrap();
            let asked = r
                .array(|r| {
                    let name = r.string()?.unwrap_or_default();
                    let parts = r.array(|r| {
                        let part = (r.int32()?, r.int64()?);
                        r.string()?;
                        Ok(part)
                    })?;
                    Ok((name, parts))
                })
                .unwrap();
            let mut commits = broker.commits.lock().unwrap();
            for (name, parts) in &asked {
                for (index, offset) in parts {
                    commits
                        .entry(group.clone())
                        .or_default()
                        .entry(name.clone())
                        .or_default()
                        .insert(*index, *offset);
                }
            }
            w.array(Some(&asked), |w, (name, parts)| {
                string(w, name);
                w.array(Some(parts), |w, (index, _)| {
                    w.int32(*index);
                    w.int16(0);
                });
            });
        }
        Some(Api::CreateTopics) => {
            let asked = r
                .array(|r| {
                    let name = r.string()?.unwrap_or_default();
                    let partitions = r.int32()?;
                    let replication = r.int16()?;
                    r.array(|r| {
                        r.int32()?;
                        r.array(|r| r.int32())
                    })?;
                    let configs = r.array(|r| Ok((r.string()?, r.string()?)))?;
                    Ok((name, partitions, replication, configs))
                })
                .unwrap();
            r.int32().unwrap();
            assert!(!r.bool().unwrap(), "not only validated");
            w.int32(0);
            w.array(Some(&asked), |w, (name, partitions, replication, _)| {
                assert_eq!((*partitions, *replication), (3, 1), "as CREATE TOPIC said");
                let mut topics = broker.topics.lock().unwrap();
                string(w, name);
                if topics.contains_key(name) {
                    w.int16(36);
                    w.string(Some(&format!("Topic '{name}' already exists.")));
                } else {
                    topics.insert(name.clone(), *partitions);
                    w.int16(0);
                    w.string(None);
                }
            });
        }
        Some(Api::DeleteTopics) => {
            let asked = r.array(|r| Ok(r.string()?.unwrap_or_default())).unwrap();
            w.int32(0);
            w.array(Some(&asked), |w, name| {
                broker.topics.lock().unwrap().remove(name);
                string(w, name);
                w.int16(0);
            });
        }
        Some(Api::DescribeConfigs) => {
            let asked = r
                .array(|r| {
                    assert_eq!(r.int8()?, wire::TOPIC_RESOURCE);
                    let name = r.string()?.unwrap_or_default();
                    assert!(r.array(|r| r.string())?.is_empty(), "every key");
                    Ok(name)
                })
                .unwrap();
            let own = broker.configs.lock().unwrap().clone();
            w.int32(0);
            w.array(Some(&asked), |w, name| {
                w.int16(0);
                w.string(None);
                w.int8(wire::TOPIC_RESOURCE);
                string(w, name);
                let mut configs: Vec<(String, Option<String>, i8, bool)> = vec![
                    ("cleanup.policy".into(), Some("delete".into()), 5, false),
                    ("sasl.jaas.config".into(), Some("secret".into()), 4, true),
                ];
                configs.extend(own.iter().map(|(k, v)| (k.clone(), Some(v.clone()), 1, false)));
                w.array(Some(&configs), |w, (key, value, source, sensitive)| {
                    string(w, key);
                    w.string(value.as_deref());
                    w.bool(false);
                    w.int8(*source);
                    w.bool(*sensitive);
                    w.array::<i32>(Some(&[]), |_, _| {});
                });
            });
        }
        Some(Api::IncrementalAlterConfigs) => {
            let asked = r
                .array(|r| {
                    r.int8()?;
                    let name = r.string()?.unwrap_or_default();
                    let changes =
                        r.array(|r| Ok((r.string()?.unwrap_or_default(), r.int8()?, r.string()?)))?;
                    Ok((name, changes))
                })
                .unwrap();
            let mut own = broker.configs.lock().unwrap();
            for (key, op, value) in &asked[0].1 {
                match op {
                    0 => own.insert(key.clone(), value.clone().unwrap_or_default()),
                    _ => own.remove(key),
                };
            }
            w.int32(0);
            w.array(Some(&asked), |w, (name, _)| {
                w.int16(0);
                w.string(None);
                w.int8(wire::TOPIC_RESOURCE);
                string(w, name);
            });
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

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(mut socket: S, broker: Broker) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut scram = None;
    let mut gss = gss::State::default();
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
            let said = answer(&broker, &Asked { api, body }, &mut scram, &mut gss);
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
        Standin::start_with(mechanism, None)
    }

    /// Over TLS when `tls` is given: the handshake first, then Kafka.
    fn start_with(mechanism: &'static str, tls: Option<Arc<rustls::ServerConfig>>) -> Standin {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        let log: BTreeMap<i32, Vec<(String, i64)>> = BTreeMap::from([
            (0, vec![("a0".into(), 1000), ("a1".into(), 2000), ("a2".into(), 3000)]),
            (1, vec![("b0".into(), 1500), ("b1".into(), 2500)]),
        ]);
        let commits = BTreeMap::from([
            (
                "billing".to_string(),
                BTreeMap::from([("orders".to_string(), BTreeMap::from([(0, 1), (1, 2)]))]),
            ),
            (
                "idle".to_string(),
                BTreeMap::from([("orders".to_string(), BTreeMap::from([(0, 1)]))]),
            ),
        ]);
        let broker = Broker {
            port,
            mechanism,
            log: Arc::new(Mutex::new(log)),
            seen: Arc::default(),
            topics: Arc::new(Mutex::new(BTreeMap::from([("orders".to_string(), 2)]))),
            configs: Arc::new(Mutex::new(BTreeMap::from([(
                "retention.ms".to_string(),
                "1000".to_string(),
            )]))),
            commits: Arc::new(Mutex::new(commits)),
        };
        let serving = broker.clone();
        runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let serving = serving.clone();
                match &tls {
                    None => drop(tokio::spawn(serve(socket, serving))),
                    Some(config) => {
                        let acceptor = tokio_rustls::TlsAcceptor::from(config.clone());
                        tokio::spawn(async move {
                            if let Ok(socket) = acceptor.accept(socket).await {
                                serve(socket, serving).await;
                            }
                        });
                    }
                }
            }
        });
        Standin { runtime, broker }
    }

    fn driver(&self, password: &str) -> KafkaDriver {
        KafkaDriver::new(self.config(password), self.runtime.handle().clone())
    }

    fn config(&self, password: &str) -> KafkaConfig {
        KafkaConfig {
            host: format!("127.0.0.1:{}", self.broker.port),
            port: None,
            user: "ot".into(),
            password: Some(Zeroizing::new(password.into())),
            mechanism: self.broker.mechanism.into(),
            kerberos_service: String::new(),
            ssl_mode: SslMode::Disable,
            ca_file: String::new(),
            server_name: None,
            read_only: false,
            one_address: false,
            oauth: None,
            client_identity: None,
            registry: None,
        }
    }
}

/// A token URL on 127.0.0.1: the client credentials grant answered with
/// `tok-<n>`, the nth fetch; how many there were, and the last request.
fn token_server(runtime: &tokio::runtime::Runtime) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = asked.clone();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                // The headers, then the body its Content-Length says.
                loop {
                    let Ok(read) = socket.read(&mut chunk).await else { return };
                    if read == 0 {
                        return;
                    }
                    request.extend_from_slice(&chunk[..read]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())?
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                let count = {
                    let mut asked = kept.lock().unwrap();
                    asked.push(String::from_utf8_lossy(&request).into_owned());
                    asked.len()
                };
                let body = format!(r#"{{"access_token":"tok-{count}","expires_in":3600}}"#);
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
            });
        }
    });
    (port, asked)
}

fn oauth_driver(standin: &Standin, token_port: u16) -> KafkaDriver {
    let net = overterm_net::Net::new().unwrap();
    let source = OAuth::new(
        &net,
        &format!("http://127.0.0.1:{token_port}/oauth2/token"),
        "my-client",
        Zeroizing::new("s3cret".into()),
        "kafka",
    )
    .unwrap();
    let config = KafkaConfig {
        mechanism: "OAUTHBEARER".into(),
        kerberos_service: String::new(),
        password: Some(Zeroizing::new("s3cret".into())),
        oauth: Some(Arc::new(source)),
        client_identity: None,
        registry: None,
        ..standin.config("s3cret")
    };
    KafkaDriver::new(config, standin.runtime.handle().clone())
}

#[test]
fn oauthbearer_signs_in_with_the_token_urls_token() {
    let standin = Standin::start("OAUTHBEARER");
    let (port, asked) = token_server(&standin.runtime);
    let driver = oauth_driver(&standin, port);
    let topics = run(&driver, "TOPICS");
    assert_eq!(topics.rows.len(), 1);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "one token, kept");
    assert!(asked[0].starts_with("POST /oauth2/token HTTP/1.1"), "{}", asked[0]);
    // my-client:s3cret
    assert!(asked[0].contains("Basic bXktY2xpZW50OnMzY3JldA=="), "{}", asked[0]);
    assert!(asked[0].ends_with("grant_type=client_credentials&scope=kafka"), "{}", asked[0]);
}

#[test]
fn oauthbearer_says_a_refused_token_and_fetches_a_new_one() {
    let standin = Standin::start("OAUTHBEARER");
    let (port, asked) = token_server(&standin.runtime);
    // The first token is spent elsewhere: this driver's is tok-2, refused.
    asked.lock().unwrap().push("taken".into());
    let driver = oauth_driver(&standin, port);
    let said = block_on(driver.connect()).unwrap_err().to_string();
    assert_eq!(
        said,
        "Authentication failed: the broker refused the token (invalid_token) — check the token URL, the client and the scope the broker wants."
    );
    // Forgotten: the next try fetches again.
    let _ = block_on(driver.connect());
    assert_eq!(asked.lock().unwrap().len(), 3);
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
        vec![
            ["billing", "Stable", "consumer", "1"].map(|it| Some(it.to_string())).to_vec(),
            ["idle", "Empty", "consumer", "0"].map(|it| Some(it.to_string())).to_vec(),
        ]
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
fn tail_checks_the_topic_and_its_partition() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let checked = run(&driver, "TAIL orders FROM BEGINNING");
    assert_eq!(
        checked.message.as_deref(),
        Some(
            "Following “orders”, all 2 partitions, from the beginning — read as no consumer group: nobody's offset moves."
        )
    );
    let said = block_on(driver.execute("TAIL orders PARTITION 5", 10)).unwrap_err().to_string();
    assert_eq!(said, "“orders” has partitions 0–1; there is no 5.");
}

/// What a follow told, as it came.
fn following(
    standin: &Standin,
    source: Arc<TopicSource>,
) -> (tokio::task::JoinHandle<()>, std::sync::mpsc::Receiver<FollowEvent>) {
    let (sender, received) = std::sync::mpsc::channel();
    let task = standin.runtime.spawn(async move {
        let mut state = FollowState::new();
        overterm_logs::follow(&*source, 0, &mut state, |event| {
            let _ = sender.send(event);
        })
        .await;
    });
    (task, received)
}

/// The messages of the lines told, until `count` came (10 s at most).
fn messages(received: &std::sync::mpsc::Receiver<FollowEvent>, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while out.len() < count {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match received.recv_timeout(left) {
            Ok(FollowEvent::Lines(lines)) => out.extend(lines.into_iter().map(|it| it.message)),
            Ok(FollowEvent::Following(_)) => {}
            Err(_) => panic!("only {out:?} came"),
        }
    }
    out
}

#[test]
fn tail_follows_new_records_and_goes_on_from_its_place() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let events: Arc<Mutex<Vec<TailEvent>>> = Arc::default();
    let heard = events.clone();
    let tell: overterm_database_kafka::tail::Tell =
        Arc::new(move |event| heard.lock().unwrap().push(event));
    let source = Arc::new(driver.tail("orders", None, TailStart::Beginning, tell));
    let (task, received) = following(&standin, source.clone());
    // From the beginning, in time order across partitions.
    assert_eq!(messages(&received, 5), ["a0", "b0", "a1", "b1", "a2"]);
    assert!(events.lock().unwrap().contains(&TailEvent::Partitions(vec![0, 1])));
    assert!(events.lock().unwrap().contains(&TailEvent::Reading(Reading::Following)));
    // A record that comes is followed.
    standin.broker.log.lock().unwrap().get_mut(&1).unwrap().push(("live".into(), 9000));
    assert_eq!(messages(&received, 1), ["live"]);
    // Stopped: the stream is dropped with the follow.
    task.abort();
    let _ = standin.runtime.block_on(task);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(source.positions(), Some(BTreeMap::from([(0, 3), (1, 3)])));
    // Followed again: from where it was, nothing twice.
    standin.broker.log.lock().unwrap().get_mut(&0).unwrap().push(("again".into(), 9500));
    let (task, received) = following(&standin, source.clone());
    assert_eq!(messages(&received, 1), ["again"]);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        !matches!(received.try_recv(), Ok(FollowEvent::Lines(_))),
        "nothing more: what was shown isn't brought again"
    );
    task.abort();
    let seen = standin.broker.seen.lock().unwrap().clone();
    assert!(
        !seen.iter().any(|it| it.contains("Commit") || it.contains("Group")),
        "no group of its own: {seen:?}"
    );
}

#[test]
fn tail_catching_up_skips_to_the_newest_and_says_so() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let events: Arc<Mutex<Vec<TailEvent>>> = Arc::default();
    let heard = events.clone();
    let tell: overterm_database_kafka::tail::Tell =
        Arc::new(move |event| heard.lock().unwrap().push(event));
    let source = Arc::new(driver.tail("orders", Some(0), TailStart::Latest, tell));
    let (task, received) = following(&standin, source.clone());
    while source.positions().is_none() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    task.abort();
    let _ = standin.runtime.block_on(task);
    drop(received);
    // Hidden while more came than the tab keeps.
    {
        let mut log = standin.broker.log.lock().unwrap();
        let partition = log.get_mut(&0).unwrap();
        // One partition keeps 5,000 (the feed's whole).
        for i in 0..5100 {
            partition.push((format!("m{i}"), 10_000 + i));
        }
    }
    source.catch_up();
    let (task, received) = following(&standin, source.clone());
    let shown = messages(&received, 5000);
    assert_eq!(shown.first().map(String::as_str), Some("m100"));
    assert_eq!(shown.last().map(String::as_str), Some("m5099"));
    task.abort();
    assert!(events.lock().unwrap().contains(&TailEvent::Note(
        "100 records came while it wasn't shown — skipped to the newest.".into()
    )));
}

#[test]
fn a_tail_of_a_topic_that_isnt_there_ends_and_says_why() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let events: Arc<Mutex<Vec<TailEvent>>> = Arc::default();
    let heard = events.clone();
    let tell: overterm_database_kafka::tail::Tell =
        Arc::new(move |event| heard.lock().unwrap().push(event));
    let source = Arc::new(driver.tail("gone", None, TailStart::Latest, tell));
    let (task, _received) = following(&standin, source.clone());
    standin.runtime.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), task).await.unwrap().unwrap();
    });
    assert_eq!(
        events.lock().unwrap().last(),
        Some(&TailEvent::Reading(Reading::Ended("No topic “gone” in this cluster.".into())))
    );
    assert_eq!(source.resumes(), 0);
}

#[test]
fn topics_are_made_configured_and_deleted() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let made = run(&driver, "CREATE TOPIC audit PARTITIONS 3 REPLICATION 1");
    assert_eq!(made.affected, Some(1));
    assert_eq!(made.message.as_deref(), Some("Created topic audit: 3 partitions, replication 1."));
    assert_eq!(column(&run(&driver, "DESCRIBE audit"), "partition").len(), 3);
    let Err(DatabaseError::Failed(said, _)) =
        block_on(driver.execute("CREATE TOPIC audit PARTITIONS 3 REPLICATION 1", 10))
    else {
        panic!("made twice")
    };
    assert_eq!(
        said,
        "The topic wasn't created: TOPIC_ALREADY_EXISTS — a topic of that name is there — Topic 'audit' already exists.."
    );

    // Its own first, a sensitive one never shown.
    let configs = run(&driver, "CONFIGS orders");
    assert_eq!(configs.columns, ["config", "value", "source", "read-only"]);
    assert_eq!(
        column(&configs, "config"),
        ["retention.ms", "cleanup.policy", "sasl.jaas.config"].map(|it| Some(it.to_string()))
    );
    assert_eq!(column(&configs, "value")[2].as_deref(), Some("(sensitive — not shown)"));
    assert_eq!(column(&configs, "source")[0].as_deref(), Some("set on the topic"));

    let changed = run(&driver, "ALTER TOPIC orders SET retention.ms=5000 RESET cleanup.policy");
    assert_eq!(changed.affected, Some(2));
    assert_eq!(
        changed.message.as_deref(),
        Some("Changed orders: retention.ms=5000, cleanup.policy reset to what it inherits.")
    );
    assert_eq!(standin.broker.configs.lock().unwrap()["retention.ms"], "5000");

    let gone = run(&driver, "DELETE TOPIC audit");
    assert_eq!(gone.message.as_deref(), Some("Deleted topic audit."));
    assert!(!standin.broker.topics.lock().unwrap().contains_key("audit"));
    let Err(DatabaseError::Failed(said, _)) = block_on(driver.execute("DELETE TOPIC audit", 10))
    else {
        panic!("deleted twice")
    };
    assert_eq!(said, "No topic “audit” in this cluster.");
}

#[test]
fn admin_statements_are_refused_on_a_read_only_connection() {
    let standin = Standin::start("PLAIN");
    let driver = KafkaDriver::new(
        KafkaConfig { read_only: true, ..standin.config("otpass") },
        standin.runtime.handle().clone(),
    );
    for statement in [
        "CREATE TOPIC x",
        "DELETE TOPIC orders",
        "ALTER TOPIC orders SET a=1",
        "RESET OFFSETS idle TO EARLIEST EXECUTE",
    ] {
        let refused = block_on(driver.execute(statement, 10)).unwrap_err();
        assert!(matches!(refused, DatabaseError::ReadOnly(_)), "{statement}: {refused}");
    }
    // Without EXECUTE a reset only reads: its plan.
    run(&driver, "RESET OFFSETS idle TO EARLIEST");
    assert!(!standin.broker.seen.lock().unwrap().iter().any(|it| it == "OffsetCommit"));
}

#[test]
fn an_empty_groups_offsets_are_reset_old_to_new_first() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    // The plan, nothing moved: each partition's old → new.
    let plan = run(&driver, "RESET OFFSETS idle TOPIC orders TO LATEST");
    assert_eq!(plan.columns, ["topic", "partition", "current", "new", "change"]);
    assert_eq!(
        plan.rows,
        vec![
            vec![
                Some("orders".to_string()),
                Some("0".into()),
                Some("1".into()),
                Some("3".into()),
                Some("+2".into())
            ],
            vec![Some("orders".to_string()), Some("1".into()), None, Some("2".into()), None],
        ]
    );
    assert_eq!(
        plan.message.as_deref(),
        Some("What would move to the latest — nothing moved yet; EXECUTE moves it.")
    );
    assert_eq!(plan.affected, None);
    assert!(!standin.broker.seen.lock().unwrap().iter().any(|it| it == "OffsetCommit"));

    let done = run(&driver, "RESET OFFSETS idle TOPIC orders TO OFFSET 1 EXECUTE");
    assert_eq!(done.affected, Some(2));
    assert_eq!(
        done.message.as_deref(),
        Some("Reset “idle”: 2 partitions moved to offset 1 (or the nearest each partition holds).")
    );
    assert_eq!(
        standin.broker.commits.lock().unwrap()["idle"]["orders"],
        BTreeMap::from([(0, 1), (1, 1)])
    );
    // Its own topics, when none is named; from the earliest.
    let back = run(&driver, "RESET OFFSETS idle TO EARLIEST EXECUTE");
    assert_eq!(column(&back, "new"), [Some("0".to_string()), Some("0".into())]);
    assert_eq!(column(&back, "change"), [Some("-1".to_string()), Some("-1".into())]);
}

#[test]
fn a_group_with_members_or_none_is_never_reset() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let Err(DatabaseError::Failed(said, _)) =
        block_on(driver.execute("RESET OFFSETS billing TO EARLIEST EXECUTE", 10))
    else {
        panic!("a group with a member reset")
    };
    assert_eq!(
        said,
        "“billing” is Stable, 1 member — its offsets are reset only while it is empty. Stop its consumers, then reset."
    );
    let Err(DatabaseError::Failed(said, _)) =
        block_on(driver.execute("RESET OFFSETS nobody TO EARLIEST", 10))
    else {
        panic!("a group nobody made")
    };
    assert_eq!(said, "No consumer group “nobody” in this cluster.");
    assert!(!standin.broker.seen.lock().unwrap().iter().any(|it| it == "OffsetCommit"));
}

// MARK: A broker that asks for a client certificate

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../database-tls/tests/fixtures/mtls")
        .join(name)
}

fn text(name: &str) -> Zeroizing<String> {
    Zeroizing::new(std::fs::read_to_string(fixture(name)).unwrap())
}

/// TLS that refuses a client without a certificate the test CA signed.
fn mtls_config() -> Arc<rustls::ServerConfig> {
    use overterm_database_tls::pki_types::pem::PemObject;
    use overterm_database_tls::pki_types::{CertificateDer, PrivateKeyDer};
    // The provider the client's TLS is built with.
    let provider = overterm_database_tls::client(&overterm_database_tls::Trust::System)
        .unwrap()
        .crypto_provider()
        .clone();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from_pem_file(fixture("ca.pem")).unwrap()).unwrap();
    let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .unwrap();
    let chain = vec![CertificateDer::from_pem_file(fixture("server.pem")).unwrap()];
    let key = PrivateKeyDer::from_pem_file(fixture("server.key")).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)
        .unwrap();
    Arc::new(config)
}

fn mtls_driver(standin: &Standin, identity: Option<ClientIdentity>) -> KafkaDriver {
    let config = KafkaConfig {
        mechanism: String::new(),
        kerberos_service: String::new(),
        ssl_mode: SslMode::VerifyFull,
        ca_file: fixture("ca.pem").display().to_string(),
        client_identity: identity,
        registry: None,
        ..standin.config("")
    };
    KafkaDriver::new(config, standin.runtime.handle().clone())
}

fn pem(key: &str, passphrase: &str) -> ClientIdentity {
    ClientIdentity {
        format: ClientCertificate::Pem,
        chain_file: fixture("client.pem"),
        stored: Some(text(key)),
        passphrase: Some(Zeroizing::new(passphrase.into())),
    }
}

fn pkcs12(bundle: &str, passphrase: &str) -> ClientIdentity {
    let bytes = std::fs::read(fixture(bundle)).unwrap();
    ClientIdentity {
        format: ClientCertificate::Pkcs12,
        chain_file: bundle.into(),
        stored: Some(identity::stored(&bytes, ClientCertificate::Pkcs12).unwrap()),
        passphrase: Some(Zeroizing::new(passphrase.into())),
    }
}

#[test]
fn a_broker_asking_for_a_certificate_hears_the_one_given() {
    let standin = Standin::start_with("", Some(mtls_config()));
    for identity in [
        pem("client.key", ""),
        pem("client-encrypted.key", "s3cret"),
        pkcs12("client.p12", "s3cret"),
        pkcs12("client-legacy.p12", "s3cret"),
    ] {
        let said = format!("{identity:?}");
        let topics = run(&mtls_driver(&standin, Some(identity)), "TOPICS");
        assert_eq!(column(&topics, "topic"), [Some("orders".to_string())], "{said}");
    }
    // Without one the broker ends the handshake, and that is what is said.
    let refused = block_on(mtls_driver(&standin, None).connect()).expect_err("refused");
    assert!(refused.to_string().contains("the broker asks for a client certificate"), "{refused}");
}

/// A server's socket whose writes are dropped from its second flight on: a
/// TLS server's alert after the client's handshake never reaches the client,
/// as on Windows, where a peer's reset drops what the socket hadn't read.
struct AlertLost<S> {
    inner: S,
    /// What it has done: 0 nothing, 1 read, 2 written after reading, 3 read
    /// again — from then on what it writes is lost.
    stage: u8,
}

impl<S: AsyncRead + Unpin> AsyncRead for AlertLost<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let polled = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > before && self.stage % 2 == 0 && self.stage < 3 {
            self.stage += 1;
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for AlertLost<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.stage {
            3 => std::task::Poll::Ready(Ok(data.len())),
            stage => {
                if stage == 1 {
                    self.stage = 2;
                }
                std::pin::Pin::new(&mut self.inner).poll_write(cx, data)
            }
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[test]
fn a_broker_whose_refusal_is_lost_is_still_said_to_want_a_certificate() {
    // Windows CI lost the broker's alert now and then, and the refusal was
    // said as a broker that doesn't speak TLS.
    let standin = Standin::start("");
    let listener = standin.runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = mtls_config();
    standin.runtime.spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let acceptor = tokio_rustls::TlsAcceptor::from(config.clone());
            tokio::spawn(async move {
                let refused = acceptor.accept(AlertLost { inner: socket, stage: 0 }).await;
                assert!(refused.is_err(), "no certificate, no handshake");
            });
        }
    });
    let config = KafkaConfig {
        host: format!("127.0.0.1:{port}"),
        mechanism: String::new(),
        kerberos_service: String::new(),
        ssl_mode: SslMode::VerifyFull,
        ca_file: fixture("ca.pem").display().to_string(),
        registry: None,
        ..standin.config("")
    };
    let driver = KafkaDriver::new(config, standin.runtime.handle().clone());
    let refused = block_on(driver.connect()).expect_err("refused");
    let said = refused.to_string();
    assert!(said.contains("the broker asks for a client certificate"), "{said}");
}

#[test]
fn a_client_certificate_that_cant_be_read_is_said_before_connecting() {
    let standin = Standin::start_with("", Some(mtls_config()));
    let said = |identity: ClientIdentity| {
        block_on(mtls_driver(&standin, Some(identity)).connect()).expect_err("refused").to_string()
    };
    let wrong = said(pem("client-encrypted.key", "nope"));
    assert!(
        wrong.starts_with("The private key couldn't be read — the passphrase may be wrong ("),
        "{wrong}"
    );
    let none = said(pem("client-encrypted.key", ""));
    assert!(
        none.starts_with(
            "The private key couldn't be read — if it is encrypted, give its passphrase ("
        ),
        "{none}"
    );
    let bundle = said(pkcs12("client.p12", ""));
    assert!(
        bundle.starts_with("The PKCS#12 bundle couldn't be opened — it may need its passphrase ("),
        "{bundle}"
    );
    let missing = ClientIdentity { stored: None, ..pem("client.key", "") };
    assert_eq!(
        said(missing),
        "The client certificate's private key isn't in the keychain — choose it again in Edit Connection…."
    );
    let damaged =
        ClientIdentity { stored: Some(Zeroizing::new("%%".into())), ..pkcs12("client.p12", "") };
    assert_eq!(said(damaged), "The keychain's PKCS#12 bundle is damaged — choose it again.");
    let gone = ClientIdentity { chain_file: fixture("missing.pem"), ..pem("client.key", "") };
    assert_eq!(
        said(gone),
        format!(
            "The client certificate {} can't be read — choose it again in Edit Connection….",
            fixture("missing.pem").display()
        )
    );
    // Over plain TCP there is nothing to present it in, and nothing is read.
    let plain = Standin::start("");
    let config = KafkaConfig {
        mechanism: String::new(),
        kerberos_service: String::new(),
        client_identity: Some(ClientIdentity { stored: None, ..pem("client.key", "") }),
        registry: None,
        ..plain.config("")
    };
    let topics = run(&KafkaDriver::new(config, plain.runtime.handle().clone()), "TOPICS");
    assert_eq!(column(&topics, "topic"), [Some("orders".to_string())]);
}

#[test]
fn what_the_keychain_keeps_for_a_file_picked() {
    let key = std::fs::read(fixture("client.key")).unwrap();
    assert_eq!(*identity::stored(&key, ClientCertificate::Pem).unwrap(), *text("client.key"));
    let not_a_key = identity::stored(b"hello", ClientCertificate::Pem).err().unwrap();
    assert_eq!(
        not_a_key.to_string(),
        "That file has no PEM private key (-----BEGIN … PRIVATE KEY-----)."
    );
    let big = vec![b'x'; (1 << 20) + 1];
    let over = identity::stored(&big, ClientCertificate::Pkcs12).err().unwrap();
    assert_eq!(over.to_string(), "That file is over 1 MB — it isn't a key or a PKCS#12 bundle.");
}

/// A registry on 127.0.0.1 that knows one schema, 3: a record of one int.
fn one_schema_registry(runtime: &tokio::runtime::Runtime) -> u16 {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                while !request.windows(4).any(|it| it == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => request.extend_from_slice(&chunk[..read]),
                    }
                }
                let (status, body) = if request.starts_with(b"GET /schemas/ids/3 ") {
                    (200, r#"{"schema":"{\"type\":\"record\",\"name\":\"R\",\"fields\":[{\"name\":\"n\",\"type\":\"int\"}]}"}"#)
                } else {
                    (404, r#"{"error_code":40403,"message":"Schema not found"}"#)
                };
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    port
}

#[test]
fn peek_reads_a_framed_value_through_the_registry() {
    let standin = Standin::start("PLAIN");
    // Magic 0, schema 3, then Avro's 21 — bytes that happen to be UTF-8.
    standin.broker.log.lock().unwrap().get_mut(&0).unwrap().push(("\0\0\0\0\u{3}*".into(), 4000));
    let port = one_schema_registry(&standin.runtime);
    let net = overterm_net::Net::new().unwrap();
    let registry = overterm_database_kafka::schema::Registry::new(
        &net,
        &format!("http://127.0.0.1:{port}"),
        "",
        None,
    )
    .map(Arc::new);
    let config = KafkaConfig { registry, ..standin.config("otpass") };
    let driver = KafkaDriver::new(config, standin.runtime.handle().clone());
    // Newest first.
    let peeked = run(&driver, "PEEK orders 2 PARTITION 0");
    assert_eq!(column(&peeked, "value"), [Some(r#"{"n":21}"#.to_string()), Some("a2".into())]);
    assert_eq!(column(&peeked, "schema"), [Some("Avro #3".to_string()), None]);
    assert_eq!(peeked.message, None);
}

#[test]
fn the_clusters_page_is_its_overview() {
    let standin = Standin::start("PLAIN");
    let driver = standin.driver("otpass");
    let page = driver.monitoring().expect("Kafka has a page");
    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<(String, String, Option<String>)> = overview
        .facts
        .iter()
        .map(|it| (it.title.clone(), it.value.clone(), it.detail.clone()))
        .collect();
    let fact = |title: &str, value: &str, detail: Option<&str>| {
        (title.to_string(), value.to_string(), detail.map(str::to_owned))
    };
    assert_eq!(
        facts,
        [
            fact("Cluster", "—", Some("its id")),
            fact("Brokers", "1", Some("controller 1")),
            fact("Topics", "1", None),
            fact("Partitions", "2", None),
            fact("Under-replicated", "0", Some("every replica in sync")),
            fact("Offline", "0", Some("every partition led")),
            fact("Consumer groups", "2", None),
        ]
    );
    assert_eq!(overview.notes, [format!("Broker 1: 127.0.0.1:{}", standin.broker.port)]);
}

/// GSSAPI's broker side, as Kafka's SaslServer speaks RFC 4752: the
/// client's tokens accepted with the service's keytab, then the wrapped
/// offer of "no security layer", then the client's wrapped answer checked.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod gss {
    use overterm_gssapi::Acceptor;

    use super::Broker;

    #[derive(Default)]
    pub struct State {
        acceptor: Option<Acceptor>,
        established: bool,
        offered: bool,
    }

    /// Whether the round is accepted, and the token back.
    pub fn round(broker: &Broker, state: &mut State, token: &[u8]) -> (bool, Vec<u8>) {
        let seen = |said: String| broker.seen.lock().unwrap().push(said);
        if !state.established {
            let acceptor = state.acceptor.get_or_insert_with(|| Acceptor::new().unwrap());
            return match acceptor.step(token) {
                Ok(step) => {
                    state.established = step.done;
                    if step.done {
                        seen(format!("GSSAPI {}", acceptor.peer().unwrap_or("?")));
                        if step.token.is_empty() {
                            state.offered = true;
                            return (true, acceptor.wrap(&[1, 0, 0x10, 0]).unwrap());
                        }
                    }
                    (true, step.token)
                }
                Err(error) => {
                    seen(format!("GSSAPI refused: {error}"));
                    (false, Vec::new())
                }
            };
        }
        let acceptor = state.acceptor.as_mut().unwrap();
        if !state.offered {
            // The client's empty message after the context: the offer.
            state.offered = true;
            return (true, acceptor.wrap(&[1, 0, 0x10, 0]).unwrap());
        }
        match acceptor.unwrap(token) {
            Ok(reply) if reply.first() == Some(&1) => (true, Vec::new()),
            _ => (false, Vec::new()),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod gss {
    use super::Broker;

    /// Nothing to keep: no GSS-API here.
    #[derive(Default)]
    pub struct State {
        _none: (),
    }

    pub fn round(_: &Broker, _: &mut State, _: &[u8]) -> (bool, Vec<u8>) {
        (false, Vec::new())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "../../gssapi/tests/realm/mod.rs"]
mod realm;

/// GSSAPI against a real KDC (`realm`): kinit's ticket signs in to the
/// stand-in, whose acceptor checks it with the service's keytab — the
/// principal the connection names, or the default ticket's; an empty cache
/// says to run kinit; a service the realm hasn't is GSS's own words.
/// Skipped, said, without MIT Kerberos's KDC tools.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn gssapi_signs_in_with_a_real_kdcs_ticket() {
    const NAME: &str = "gssapi_signs_in_with_a_real_kdcs_ticket";
    if std::env::var_os(realm::INNER).is_some() {
        return gssapi_inside();
    }
    let Some(realm) = realm::Realm::start("ot", &["kafka/localhost", "kafka/127.0.0.1"]) else {
        return;
    };
    realm.kinit("ticket");
    realm.run_inner(NAME, "ticket", "ticket");
    realm.run_inner(NAME, "none", "none");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn gssapi_inside() {
    let standin = Standin::start("GSSAPI");
    let config = |user: &str, service: &str| KafkaConfig {
        host: format!("localhost:{}", standin.broker.port),
        user: user.into(),
        password: None,
        kerberos_service: service.into(),
        ..standin.config("")
    };
    let driver = |config| KafkaDriver::new(config, standin.runtime.handle().clone());
    if std::env::var("OVERTERM_KDC_MODE").as_deref() == Ok("none") {
        let said = block_on(driver(config("", "")).connect()).expect_err("no ticket").to_string();
        assert!(said.contains("Kerberos: no valid ticket on "), "{said}");
        assert!(said.contains("run kinit in a terminal"), "{said}");
        return;
    }
    for user in ["", "ot@OVERTERM.TEST"] {
        let signed_in = driver(config(user, ""));
        block_on(signed_in.connect()).expect("signed in with the ticket");
        assert_eq!(run(&signed_in, "TOPICS").rows.len(), 1);
        // The leader, advertised as 127.0.0.1: a link of its own, signed
        // in to kafka@127.0.0.1.
        assert_eq!(run(&signed_in, "PEEK orders 3").rows.len(), 3);
    }
    let seen = standin.broker.seen.lock().unwrap().clone();
    assert!(seen.iter().filter(|it| *it == "GSSAPI ot@OVERTERM.TEST").count() >= 4, "{seen:?}");

    let elsewhere = driver(config("", "kfk"));
    let said = block_on(elsewhere.connect()).expect_err("no such service").to_string();
    assert!(said.starts_with("Kerberos couldn't get a ticket for kfk@localhost"), "{said}");
}
