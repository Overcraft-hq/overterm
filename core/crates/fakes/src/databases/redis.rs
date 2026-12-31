//! Redis, made up: RESP2 on 127.0.0.1, db0's keys in memory — strings, hashes,
//! lists, sets and sorted sets —, the commands the page's console, key browser
//! and Server page send, Pub/Sub — SUBSCRIBE and PSUBSCRIBE on a connection,
//! PUBLISH on another —, and a password when it is started with one. Any
//! other command is refused as a server refuses one it doesn't know.

use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::sync::{Arc, Mutex, PoisonError};

use crate::place::{self, Connection};
use crate::serve::{Log, Server};

/// What a key holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Text(String),
    Hash(Vec<(String, String)>),
    List(Vec<String>),
    Set(Vec<String>),
    Sorted(Vec<(String, f64)>),
}

impl Data {
    fn kind(&self) -> &'static str {
        match self {
            Data::Text(_) => "string",
            Data::Hash(_) => "hash",
            Data::List(_) => "list",
            Data::Set(_) => "set",
            Data::Sorted(_) => "zset",
        }
    }
}

/// db0's keys, by name.
pub type Keys = BTreeMap<String, Data>;

/// A reply, as RESP2 writes it.
#[derive(Clone, Debug, PartialEq)]
enum Reply {
    Simple(String),
    Error(String),
    Integer(i64),
    Bulk(Option<String>),
    Array(Vec<Reply>),
    /// Several replies to one command, one after another: SUBSCRIBE's.
    Many(Vec<Reply>),
}

impl Reply {
    fn ok() -> Reply {
        Reply::Simple("OK".into())
    }

    fn bulk(text: impl Into<String>) -> Reply {
        Reply::Bulk(Some(text.into()))
    }

    fn bulks<'a>(items: impl IntoIterator<Item = &'a String>) -> Reply {
        Reply::Array(items.into_iter().map(|it| Reply::bulk(it.clone())).collect())
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Reply::Simple(text) => out.extend(format!("+{text}\r\n").bytes()),
            Reply::Error(text) => out.extend(format!("-{text}\r\n").bytes()),
            Reply::Integer(n) => out.extend(format!(":{n}\r\n").bytes()),
            Reply::Bulk(None) => out.extend(b"$-1\r\n"),
            Reply::Bulk(Some(text)) => {
                out.extend(format!("${}\r\n", text.len()).bytes());
                out.extend(text.bytes());
                out.extend(b"\r\n");
            }
            Reply::Array(items) => {
                out.extend(format!("*{}\r\n", items.len()).bytes());
                for item in items {
                    item.write(out);
                }
            }
            Reply::Many(replies) => {
                for reply in replies {
                    reply.write(out);
                }
            }
        }
    }
}

/// A connection that listens: its channels and patterns, and where what is
/// published to them is written.
struct Subscriber {
    channels: Vec<String>,
    patterns: Vec<String>,
    out: Connection,
}

type Subscribers = Arc<Mutex<Vec<Subscriber>>>;

/// The made-up server. Dropped, it stops.
pub struct FakeRedis {
    server: Server,
    keys: Arc<Mutex<Keys>>,
    asked: Log<Vec<String>>,
}

impl FakeRedis {
    /// With [`seeded`] keys, wanting `password` (any user) when one is given.
    pub fn start(password: Option<&str>) -> io::Result<FakeRedis> {
        FakeRedis::with(seeded(), password)
    }

    pub fn with(keys: Keys, password: Option<&str>) -> io::Result<FakeRedis> {
        let keys = Arc::new(Mutex::new(keys));
        let asked = Log::new();
        let (held, log) = (keys.clone(), asked.clone());
        let password = password.map(str::to_owned);
        let subscribers = Subscribers::default();
        let server = Server::start(place::on_loopback()?, move |connection| {
            serve(connection, &held, &log, password.as_deref(), &subscribers);
        });
        Ok(FakeRedis { server, keys, asked })
    }

    pub fn port(&self) -> u16 {
        self.server.place().port().unwrap_or_default()
    }

    /// Every command it was sent, in order; AUTH's password as `••••`.
    pub fn asked(&self) -> Vec<Vec<String>> {
        self.asked.all()
    }

    /// What a key holds now.
    pub fn key(&self, name: &str) -> Option<Data> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner).get(name).cloned()
    }
}

/// A shop's keys: two users as hashes, a greeting, a queue, tags and scores.
pub fn seeded() -> Keys {
    let pairs = |items: &[(&str, &str)]| {
        items.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    };
    let words = |items: &[&str]| items.iter().map(|it| (*it).to_owned()).collect();
    let mut keys = Keys::new();
    keys.insert("user:1".into(), Data::Hash(pairs(&[("name", "Ada"), ("plan", "pro")])));
    keys.insert("user:2".into(), Data::Hash(pairs(&[("name", "Linus"), ("plan", "free")])));
    keys.insert("greeting".into(), Data::Text("hello from the fake".into()));
    keys.insert("queue:jobs".into(), Data::List(words(&["resize", "email"])));
    keys.insert("tags".into(), Data::Set(words(&["new", "sale"])));
    keys.insert("scores".into(), Data::Sorted(vec![("ada".into(), 10.0), ("linus".into(), 7.5)]));
    keys
}

/// One RESP array of bulk strings — what a client sends —, or an inline line.
fn command(reader: &mut BufReader<Connection>) -> Option<Vec<String>> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let line = line.trim_end();
    let Some(count) = line.strip_prefix('*') else {
        return Some(line.split_whitespace().map(str::to_owned).collect());
    };
    let count: usize = count.parse().ok()?;
    let mut words = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let mut head = String::new();
        reader.read_line(&mut head).ok()?;
        let length: usize = head.trim_end().strip_prefix('$')?.parse().ok()?;
        let mut data = vec![0; length + 2];
        reader.read_exact(&mut data).ok()?;
        data.truncate(length);
        words.push(String::from_utf8_lossy(&data).into_owned());
    }
    Some(words)
}

/// SUBSCRIBE or PSUBSCRIBE: the connection listens on them from now, each
/// confirmed as Redis does.
fn subscribe(verb: &str, names: &[String], out: &Connection, subscribers: &Subscribers) -> Reply {
    let Ok(writer) = out.try_clone() else {
        return Reply::Error("ERR the fake couldn't listen".into());
    };
    let mut all = subscribers.lock().unwrap_or_else(PoisonError::into_inner);
    let is_pattern = verb == "PSUBSCRIBE";
    let mut listening = Subscriber { channels: Vec::new(), patterns: Vec::new(), out: writer };
    let mut confirmed = Vec::new();
    for (at, name) in names.iter().enumerate() {
        if is_pattern {
            listening.patterns.push(name.clone());
        } else {
            listening.channels.push(name.clone());
        }
        confirmed.push(Reply::Array(vec![
            Reply::bulk(verb.to_ascii_lowercase()),
            Reply::bulk(name.clone()),
            count(at + 1),
        ]));
    }
    all.push(listening);
    // Each confirmation is a reply of its own: written one after another.
    match confirmed.len() {
        1 => confirmed.remove(0),
        _ => Reply::Many(confirmed),
    }
}

/// PUBLISH: written to each connection listening on the channel or a
/// pattern it matches; how many heard it.
fn publish(channel: &str, message: &str, subscribers: &Subscribers) -> Reply {
    let mut all = subscribers.lock().unwrap_or_else(PoisonError::into_inner);
    let mut heard = 0;
    all.retain_mut(|listening| {
        let mut bytes = Vec::new();
        if listening.channels.iter().any(|it| it == channel) {
            let said = [Reply::bulk("message"), Reply::bulk(channel), Reply::bulk(message)];
            Reply::Array(said.to_vec()).write(&mut bytes);
        }
        for pattern in listening.patterns.iter().filter(|it| matches(it, channel)) {
            let said = [
                Reply::bulk("pmessage"),
                Reply::bulk(pattern.clone()),
                Reply::bulk(channel),
                Reply::bulk(message),
            ];
            Reply::Array(said.to_vec()).write(&mut bytes);
        }
        if bytes.is_empty() {
            return true;
        }
        let written = listening.out.write_all(&bytes).is_ok();
        heard += usize::from(written);
        written
    });
    count(heard)
}

fn serve(
    connection: Connection,
    keys: &Mutex<Keys>,
    log: &Log<Vec<String>>,
    password: Option<&str>,
    subscribers: &Subscribers,
) {
    let Ok(mut out) = connection.try_clone() else { return };
    let mut reader = BufReader::new(connection);
    let mut signed_in = password.is_none();
    while let Some(words) = command(&mut reader) {
        if words.is_empty() {
            continue;
        }
        let verb = words[0].to_ascii_uppercase();
        let reply = if verb == "AUTH" {
            log.push(vec!["AUTH".into(), "••••".into()]);
            let given = words.last().map(String::as_str);
            if words.len() < 2 {
                Reply::Error("ERR wrong number of arguments for 'auth' command".into())
            } else if password.is_none() || given == password {
                signed_in = true;
                Reply::ok()
            } else {
                Reply::Error("WRONGPASS invalid username-password pair or user is disabled.".into())
            }
        } else {
            log.push(words.clone());
            if !signed_in {
                Reply::Error("NOAUTH Authentication required.".into())
            } else if verb == "SUBSCRIBE" || verb == "PSUBSCRIBE" {
                subscribe(&verb, &words[1..], &out, subscribers)
            } else if verb == "PUBLISH" && words.len() == 3 {
                publish(&words[1], &words[2], subscribers)
            } else {
                let mut keys = keys.lock().unwrap_or_else(PoisonError::into_inner);
                answer(&verb, &words[1..], &mut keys)
            }
        };
        let mut bytes = Vec::new();
        reply.write(&mut bytes);
        if out.write_all(&bytes).is_err() {
            return;
        }
    }
}

/// `*` and `?` as Redis's MATCH reads them (no classes).
fn matches(pattern: &str, text: &str) -> bool {
    fn go(p: &[char], t: &[char]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some(('*', rest)) => (0..=t.len()).any(|at| go(rest, &t[at..])),
            Some(('?', rest)) => !t.is_empty() && go(rest, &t[1..]),
            Some((c, rest)) => t.first() == Some(c) && go(rest, &t[1..]),
        }
    }
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    go(&p, &t)
}

/// An option's value after its name: `MATCH x`, `COUNT 10`, `TYPE hash`.
fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|it| it.eq_ignore_ascii_case(name))?;
    args.get(at + 1).map(String::as_str)
}

/// A range's places, Redis's way: negatives from the end, inclusive.
fn range(start: &str, end: &str, length: usize) -> std::ops::Range<usize> {
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let place = |text: &str| {
        let n: i64 = text.parse().unwrap_or(0);
        if n < 0 { (length + n).max(0) } else { n.min(length) }
    };
    let (from, to) = (place(start), (place(end) + 1).min(length));
    let from = usize::try_from(from).unwrap_or(0);
    let to = usize::try_from(to).unwrap_or(0);
    from..to.max(from)
}

fn score(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.0}") } else { n.to_string() }
}

fn wrong() -> Reply {
    Reply::Error("WRONGTYPE Operation against a key holding the wrong kind of value".into())
}

fn count(n: usize) -> Reply {
    Reply::Integer(i64::try_from(n).unwrap_or(i64::MAX))
}

/// A SCAN-like answer: everything in one round, cursor 0.
fn scanned(items: Vec<String>) -> Reply {
    Reply::Array(vec![Reply::bulk("0"), Reply::bulks(&items)])
}

fn answer(verb: &str, args: &[String], keys: &mut Keys) -> Reply {
    let key = args.first().map_or("", String::as_str);
    let arg = |at: usize| args.get(at).map_or("", String::as_str);
    match verb {
        "PING" => Reply::Simple("PONG".into()),
        "ECHO" => Reply::bulk(arg(0)),
        "SELECT" => match key.parse::<u8>() {
            Ok(n) if n < 16 => Reply::ok(),
            _ => Reply::Error("ERR DB index is out of range".into()),
        },
        "INFO" => Reply::bulk(format!(
            "# Server\r\nredis_version:7.2.4\r\nuptime_in_seconds:75\r\nconnected_clients:1\r\nused_memory_human:1M\r\nmaxmemory:0\r\n# Keyspace\r\ndb0:keys={},expires=0\r\n",
            keys.len()
        )),
        "DBSIZE" => count(keys.len()),
        "SCAN" => {
            let pattern = option(args, "MATCH").unwrap_or("*");
            let kind = option(args, "TYPE");
            let found = keys
                .iter()
                .filter(|(name, data)| {
                    matches(pattern, name) && kind.is_none_or(|it| it == data.kind())
                })
                .map(|it| it.0.clone())
                .collect();
            scanned(found)
        }
        "KEYS" => Reply::bulks(keys.keys().filter(|it| matches(key, it))),
        "TYPE" => Reply::Simple(keys.get(key).map_or("none", Data::kind).into()),
        "TTL" | "PTTL" => Reply::Integer(if keys.contains_key(key) { -1 } else { -2 }),
        "EXISTS" => count(args.iter().filter(|it| keys.contains_key(*it)).count()),
        "DEL" | "UNLINK" => count(args.iter().filter(|it| keys.remove(*it).is_some()).count()),
        "PERSIST" | "EXPIRE" => Reply::Integer(i64::from(keys.contains_key(key))),
        "GET" => match keys.get(key) {
            None => Reply::Bulk(None),
            Some(Data::Text(text)) => Reply::bulk(text.clone()),
            Some(_) => wrong(),
        },
        "GETRANGE" => match keys.get(key) {
            Some(Data::Text(text)) => {
                let chars: Vec<char> = text.chars().collect();
                Reply::bulk(chars[range(arg(1), arg(2), chars.len())].iter().collect::<String>())
            }
            None => Reply::bulk(""),
            Some(_) => wrong(),
        },
        "STRLEN" => match keys.get(key) {
            Some(Data::Text(text)) => count(text.len()),
            None => Reply::Integer(0),
            Some(_) => wrong(),
        },
        "SET" => {
            keys.insert(key.to_owned(), Data::Text(arg(1).to_owned()));
            Reply::ok()
        }
        "HLEN" | "HGETALL" | "HSCAN" | "HGET" => match keys.get(key) {
            Some(Data::Hash(fields)) => match verb {
                "HLEN" => count(fields.len()),
                "HGET" => {
                    Reply::Bulk(fields.iter().find(|it| it.0 == arg(1)).map(|it| it.1.clone()))
                }
                "HGETALL" => Reply::bulks(fields.iter().flat_map(|(a, b)| [a, b])),
                _ => {
                    let pattern = option(args, "MATCH").unwrap_or("*");
                    scanned(
                        fields
                            .iter()
                            .filter(|it| matches(pattern, &it.0))
                            .flat_map(|(a, b)| [a.clone(), b.clone()])
                            .collect(),
                    )
                }
            },
            None if verb == "HSCAN" => scanned(Vec::new()),
            None if verb == "HGETALL" => Reply::Array(Vec::new()),
            None if verb == "HGET" => Reply::Bulk(None),
            None => Reply::Integer(0),
            Some(_) => wrong(),
        },
        "HSET" => {
            let entry = keys.entry(key.to_owned()).or_insert_with(|| Data::Hash(Vec::new()));
            let Data::Hash(fields) = entry else { return wrong() };
            let mut added = 0;
            for pair in args[1..].chunks(2) {
                let (name, value) = (pair[0].clone(), pair.get(1).cloned().unwrap_or_default());
                match fields.iter_mut().find(|it| it.0 == name) {
                    Some(field) => field.1 = value,
                    None => {
                        fields.push((name, value));
                        added += 1;
                    }
                }
            }
            Reply::Integer(added)
        }
        "LLEN" | "LRANGE" => match keys.get(key) {
            Some(Data::List(items)) if verb == "LLEN" => count(items.len()),
            Some(Data::List(items)) => Reply::bulks(&items[range(arg(1), arg(2), items.len())]),
            None if verb == "LLEN" => Reply::Integer(0),
            None => Reply::Array(Vec::new()),
            Some(_) => wrong(),
        },
        "SCARD" | "SMEMBERS" | "SSCAN" => match keys.get(key) {
            Some(Data::Set(items)) => match verb {
                "SCARD" => count(items.len()),
                "SMEMBERS" => Reply::bulks(items),
                _ => {
                    let pattern = option(args, "MATCH").unwrap_or("*");
                    scanned(items.iter().filter(|it| matches(pattern, it)).cloned().collect())
                }
            },
            None if verb == "SCARD" => Reply::Integer(0),
            None if verb == "SSCAN" => scanned(Vec::new()),
            None => Reply::Array(Vec::new()),
            Some(_) => wrong(),
        },
        "ZCARD" | "ZRANGE" | "ZSCAN" => match keys.get(key) {
            Some(Data::Sorted(items)) => {
                let mut items = items.clone();
                items.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
                match verb {
                    "ZCARD" => count(items.len()),
                    "ZRANGE" => {
                        let scores = args.iter().any(|it| it.eq_ignore_ascii_case("WITHSCORES"));
                        let picked = &items[range(arg(1), arg(2), items.len())];
                        let words: Vec<String> = picked
                            .iter()
                            .flat_map(|(member, n)| {
                                let mut out = vec![member.clone()];
                                if scores {
                                    out.push(score(*n));
                                }
                                out
                            })
                            .collect();
                        Reply::bulks(&words)
                    }
                    _ => scanned(
                        items.iter().flat_map(|(member, n)| [member.clone(), score(*n)]).collect(),
                    ),
                }
            }
            None if verb == "ZCARD" => Reply::Integer(0),
            None if verb == "ZSCAN" => scanned(Vec::new()),
            None => Reply::Array(Vec::new()),
            Some(_) => wrong(),
        },
        "CLIENT" => match arg(0).to_ascii_uppercase().as_str() {
            "ID" => Reply::Integer(1),
            "LIST" => Reply::bulk(
                "id=1 addr=127.0.0.1:5000 name= idle=0 flags=N db=0 cmd=client|list user=default\n",
            ),
            _ => Reply::ok(),
        },
        "CONFIG" => {
            Reply::Array(vec![Reply::bulk(arg(1).to_ascii_lowercase()), Reply::bulk("10000")])
        }
        "SLOWLOG" => Reply::Array(Vec::new()),
        _ => Reply::Error(format!(
            "ERR unknown command '{verb}', with args beginning with: {}",
            args.iter().take(3).map(|it| format!("'{it}' ")).collect::<String>()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(stream: &mut std::net::TcpStream, words: &[&str]) -> String {
        let mut out = format!("*{}\r\n", words.len());
        for word in words {
            out.push_str(&format!("${}\r\n{word}\r\n", word.len()));
        }
        stream.write_all(out.as_bytes()).unwrap();
        let mut buffer = [0; 4096];
        let read = stream.read(&mut buffer).unwrap();
        String::from_utf8_lossy(&buffer[..read]).into_owned()
    }

    #[test]
    fn it_wants_its_password_then_answers_from_its_keys() {
        let redis = FakeRedis::start(Some("made-up")).unwrap();
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", redis.port())).unwrap();
        assert!(send(&mut stream, &["GET", "greeting"]).starts_with("-NOAUTH"));
        assert!(send(&mut stream, &["AUTH", "wrong"]).starts_with("-WRONGPASS"));
        assert_eq!(send(&mut stream, &["AUTH", "made-up"]), "+OK\r\n");
        assert_eq!(send(&mut stream, &["TYPE", "user:1"]), "+hash\r\n");
        assert_eq!(send(&mut stream, &["GET", "greeting"]), "$19\r\nhello from the fake\r\n");
        let scan = send(&mut stream, &["SCAN", "0", "MATCH", "user:*", "COUNT", "100"]);
        assert_eq!(scan, "*2\r\n$1\r\n0\r\n*2\r\n$6\r\nuser:1\r\n$6\r\nuser:2\r\n");
        assert_eq!(send(&mut stream, &["HSET", "user:1", "plan", "team"]), ":0\r\n");
        assert_eq!(
            redis.key("user:1"),
            Some(Data::Hash(vec![("name".into(), "Ada".into()), ("plan".into(), "team".into())]))
        );
        assert!(send(&mut stream, &["FLUSHALL"]).starts_with("-ERR unknown command"));
        let asked = redis.asked();
        assert_eq!(asked[1], ["AUTH", "••••"], "a password is never kept");
        assert!(!asked.iter().flatten().any(|it| it.contains("made-up")));
    }

    #[test]
    fn what_is_published_is_heard_where_it_is_listened_for() {
        let redis = FakeRedis::start(None).unwrap();
        let mut listener = std::net::TcpStream::connect(("127.0.0.1", redis.port())).unwrap();
        let said = send(&mut listener, &["PSUBSCRIBE", "orders.*"]);
        assert_eq!(said, "*3\r\n$10\r\npsubscribe\r\n$8\r\norders.*\r\n:1\r\n");
        let mut publisher = std::net::TcpStream::connect(("127.0.0.1", redis.port())).unwrap();
        assert_eq!(send(&mut publisher, &["PUBLISH", "orders.new", "7"]), ":1\r\n");
        assert_eq!(send(&mut publisher, &["PUBLISH", "news", "x"]), ":0\r\n");
        let mut buffer = [0; 4096];
        let read = listener.read(&mut buffer).unwrap();
        let heard = String::from_utf8_lossy(&buffer[..read]).into_owned();
        assert_eq!(
            heard,
            "*4\r\n$8\r\npmessage\r\n$8\r\norders.*\r\n$10\r\norders.new\r\n$1\r\n7\r\n"
        );
    }

    #[test]
    fn ranges_and_patterns_read_as_redis_reads_them() {
        assert_eq!(range("0", "-1", 3), 0..3);
        assert_eq!(range("1", "1", 3), 1..2);
        assert_eq!(range("5", "9", 3), 3..3);
        assert!(matches("user:*", "user:1") && matches("?ags", "tags") && !matches("u*2", "u1"));
        assert_eq!(score(10.0), "10");
        assert_eq!(score(7.5), "7.5");
    }
}
