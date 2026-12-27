//! `mongodb+srv://`'s DNS (Swift's `MongoSRV.resolve`): the SRV records of
//! `_mongodb._tcp.<name>` are the hosts, its TXT records may add
//! `authSource`, `replicaSet` and `loadBalanced`, and a host outside the
//! name's own domain is refused, as every driver refuses it.
//!
//! A [`Resolver`] answers, the app's from [`system`]: on macOS [`Dnssd`],
//! the system resolver as Swift asks it (dnssd, through `overterm-dnssd`),
//! which follows a VPN's split DNS and the other scoped resolvers; elsewhere
//! [`SystemDns`], the query over UDP to the servers `/etc/resolv.conf`
//! names. A test gives its own.

use std::collections::BTreeMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::time::Duration;

use overterm_database::mongo::{shares_domain, strings, target};
use tokio::net::UdpSocket;

pub const SRV: u16 = 33;
pub const TXT: u16 = 16;

/// A resolver's answer to come.
pub type Records<'a> = Pin<Box<dyn Future<Output = Result<Vec<Vec<u8>>, String>> + Send + 'a>>;

/// What answers a DNS question: each record's rdata, names in it whole.
pub trait Resolver: Send + Sync {
    fn records<'a>(&'a self, name: &'a str, kind: u16) -> Records<'a>;
}

/// The hosts an srv name stands for, and the options DNS may set (lowercased keys).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub hosts: Vec<(String, u16)>,
    pub options: BTreeMap<String, String>,
}

pub async fn resolve(resolver: &dyn Resolver, name: &str) -> Result<Found, String> {
    let name = name.trim_matches(|c| c == '.' || c == ' ');
    if name.split('.').filter(|it| !it.is_empty()).count() < 3 {
        return Err(format!(
            "An srv name has at least three parts — cluster0.example.mongodb.net; “{name}” hasn't."
        ));
    }
    let service = format!("_mongodb._tcp.{name}");
    let (records, error) = match resolver.records(&service, SRV).await {
        Ok(records) => (records, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    if records.is_empty() {
        let said = error.map(|it| format!(" ({it})")).unwrap_or_default();
        return Err(format!("No SRV record for {service}{said} — is the name right?"));
    }
    let mut options = BTreeMap::new();
    for record in resolver.records(name, TXT).await.unwrap_or_default() {
        for text in strings(&record) {
            for pair in text.split('&') {
                let Some((key, value)) = pair.split_once('=') else { continue };
                let key = key.to_lowercase();
                // Only these may come from DNS.
                if ["authsource", "replicaset", "loadbalanced"].contains(&key.as_str()) {
                    options.insert(key, value.to_string());
                }
            }
        }
    }
    let mut hosts = Vec::new();
    for found in records.iter().filter_map(|it| target(it)) {
        if !shares_domain(&found.0, name) {
            return Err(format!(
                "{name}'s SRV record names {}, outside its own domain — refused, as every driver refuses it.",
                found.0
            ));
        }
        hosts.push(found);
    }
    hosts.sort();
    Ok(Found { hosts, options })
}

/// The app's resolver: the system's own where there is a binding to it
/// (macOS's dnssd), else `/etc/resolv.conf`'s servers over UDP.
#[cfg(target_os = "macos")]
pub fn system() -> std::sync::Arc<dyn Resolver> {
    std::sync::Arc::new(Dnssd)
}

/// The app's resolver: `/etc/resolv.conf`'s servers over UDP.
#[cfg(not(target_os = "macos"))]
pub fn system() -> std::sync::Arc<dyn Resolver> {
    std::sync::Arc::new(SystemDns)
}

/// macOS's system resolver (Swift's `MongoSRV.query`): dnssd asked on a
/// thread of its own, up to five seconds a question.
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, Default)]
pub struct Dnssd;

#[cfg(target_os = "macos")]
impl Resolver for Dnssd {
    fn records<'a>(&'a self, name: &'a str, kind: u16) -> Records<'a> {
        let name = name.to_owned();
        Box::pin(async move {
            let (send, answer) = tokio::sync::oneshot::channel();
            // dnssd's wait blocks: never on the runtime's own threads.
            std::thread::Builder::new()
                .name("dnssd".into())
                .spawn(move || {
                    let _ = send.send(overterm_dnssd::query(&name, kind, Duration::from_secs(5)));
                })
                .map_err(|error| format!("Couldn't ask DNS: {error}"))?;
            let answer = answer.await.map_err(|_| "DNS gave no answer".to_string())??;
            match answer.error {
                Some(error) if answer.records.is_empty() => Err(error),
                _ => Ok(answer.records),
            }
        })
    }
}

/// The servers `/etc/resolv.conf` names, asked over UDP in turn.
#[derive(Clone, Debug, Default)]
pub struct SystemDns;

/// `nameserver` lines' addresses.
pub fn nameservers(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some("nameserver")).then(|| words.next()).flatten()
        })
        .filter_map(|it| it.split('%').next().and_then(|it| it.parse().ok()))
        .collect()
}

impl Resolver for SystemDns {
    fn records<'a>(&'a self, name: &'a str, kind: u16) -> Records<'a> {
        Box::pin(async move {
            let servers =
                nameservers(&std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default());
            if servers.is_empty() {
                return Err("no DNS server is set up here".into());
            }
            let mut last = String::new();
            for server in servers {
                match ask(SocketAddr::new(server, 53), name, kind).await {
                    Ok(records) => return Ok(records),
                    Err(error) => last = error,
                }
            }
            Err(last)
        })
    }
}

/// A question for `name`'s records of `kind`, with `id`.
pub fn question(id: u16, name: &str, kind: u16) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(32 + name.len());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]); // recursion desired, one question
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!("“{name}” isn't a DNS name"));
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // IN
    Ok(out)
}

/// A name at `at` in `message`, compression followed: its labels, and where
/// what follows it starts.
fn name_at(message: &[u8], mut at: usize) -> Option<(Vec<Vec<u8>>, usize)> {
    let mut labels = Vec::new();
    let mut end = None;
    for _ in 0..128 {
        let length = *message.get(at)?;
        match length {
            0 => return Some((labels, end.unwrap_or(at + 1))),
            0xC0..=0xFF => {
                let pointer = usize::from(length & 0x3F) << 8 | usize::from(*message.get(at + 1)?);
                end.get_or_insert(at + 2);
                at = pointer;
            }
            1..=63 => {
                labels.push(message.get(at + 1..at + 1 + usize::from(length))?.to_vec());
                at += 1 + usize::from(length);
            }
            _ => return None,
        }
    }
    None
}

fn u16_at(message: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*message.get(at)?, *message.get(at + 1)?]))
}

/// An answer's records of `kind`, an SRV target's name written out whole;
/// `Err` for a refusal the server said.
pub fn answers(message: &[u8], id: u16, kind: u16) -> Result<Vec<Vec<u8>>, String> {
    let malformed = || "the DNS answer couldn't be read".to_string();
    if u16_at(message, 0) != Some(id) {
        return Err(malformed());
    }
    let flags = u16_at(message, 2).ok_or_else(malformed)?;
    match flags & 0x000F {
        0 => {}
        3 => return Ok(Vec::new()), // no such name
        code => return Err(format!("the DNS server refused ({code})")),
    }
    let questions = u16_at(message, 4).ok_or_else(malformed)?;
    let count = u16_at(message, 6).ok_or_else(malformed)?;
    let mut at = 12;
    for _ in 0..questions {
        at = name_at(message, at).ok_or_else(malformed)?.1 + 4;
    }
    let mut records = Vec::new();
    for _ in 0..count {
        at = name_at(message, at).ok_or_else(malformed)?.1;
        let found = u16_at(message, at).ok_or_else(malformed)?;
        let length = usize::from(u16_at(message, at + 8).ok_or_else(malformed)?);
        let start = at + 10;
        let rdata = message.get(start..start + length).ok_or_else(malformed)?;
        at = start + length;
        if found != kind {
            continue;
        }
        if kind == SRV && rdata.len() > 6 {
            let (labels, _) = name_at(message, start + 6).ok_or_else(malformed)?;
            let mut whole = rdata[..6].to_vec();
            for label in labels {
                whole.push(label.len() as u8);
                whole.extend_from_slice(&label);
            }
            whole.push(0);
            records.push(whole);
        } else {
            records.push(rdata.to_vec());
        }
    }
    Ok(records)
}

async fn ask(server: SocketAddr, name: &str, kind: u16) -> Result<Vec<Vec<u8>>, String> {
    let mut id = [0u8; 2];
    getrandom::fill(&mut id).map_err(|_| "no random bytes for a DNS query".to_string())?;
    let id = u16::from_be_bytes(id);
    let local: SocketAddr =
        if server.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
    let socket = UdpSocket::bind(local).await.map_err(|it| it.to_string())?;
    socket.connect(server).await.map_err(|it| it.to_string())?;
    socket.send(&question(id, name, kind)?).await.map_err(|it| it.to_string())?;
    let mut buffer = vec![0u8; 4096];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let read = tokio::time::timeout_at(deadline, socket.recv(&mut buffer))
            .await
            .map_err(|_| format!("{server} didn't answer"))?
            .map_err(|it| it.to_string())?;
        // Another id is someone else's late answer.
        if u16_at(&buffer[..read], 0) == Some(id) {
            return answers(&buffer[..read], id, kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system resolver answers `localhost` on this Mac (mDNSResponder
    /// reads /etc/hosts): nothing goes on the network. `srv`'s own names
    /// are a stand-in's in the driver's tests.
    #[cfg(target_os = "macos")]
    #[test]
    fn dnssd_answers_from_the_system_resolver() {
        let resolver = system();
        let records = futures::executor::block_on(resolver.records("localhost", 1)).unwrap();
        assert!(records.contains(&vec![127, 0, 0, 1]), "{records:?}");
        let refused = futures::executor::block_on(Dnssd.records("a\0b", SRV)).unwrap_err();
        assert!(refused.contains("NUL"), "{refused}");
    }

    #[test]
    fn nameservers_are_read_from_resolv_conf() {
        let text = "# a comment\nnameserver 10.0.0.1\nsearch lan\nnameserver fe80::1%en0\nnameserver nope\n";
        assert_eq!(
            nameservers(text),
            ["10.0.0.1".parse::<IpAddr>().unwrap(), "fe80::1".parse().unwrap()]
        );
    }

    #[test]
    fn an_srv_answer_with_a_compressed_target_is_written_out_whole() {
        let mut message = question(0x1234, "_mongodb._tcp.c0.example.net", SRV).unwrap();
        message[2] = 0x81;
        message[3] = 0x80;
        message[7] = 1; // one answer
        message.extend_from_slice(&[0xC0, 12]); // the question's name
        message.extend_from_slice(&SRV.to_be_bytes());
        message.extend_from_slice(&1u16.to_be_bytes());
        message.extend_from_slice(&60u32.to_be_bytes());
        let mut rdata = vec![0, 0, 0, 0, 0x69, 0x89]; // port 27017
        rdata.extend_from_slice(b"\x05shard");
        rdata.extend_from_slice(&[0xC0, 12 + 1 + 8 + 1 + 4]); // c0.example.net
        message.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        message.extend_from_slice(&rdata);
        let records = answers(&message, 0x1234, SRV).unwrap();
        assert_eq!(target(&records[0]), Some(("shard.c0.example.net".to_string(), 27017)));
        assert!(answers(&message, 0x9999, SRV).is_err());
    }

    struct Fixed;

    impl Resolver for Fixed {
        fn records<'a>(&'a self, name: &'a str, kind: u16) -> Records<'a> {
            let srv = |host: &str| {
                let mut out = vec![0, 0, 0, 0, 0x69, 0x89];
                for label in host.split('.') {
                    out.push(label.len() as u8);
                    out.extend_from_slice(label.as_bytes());
                }
                out.push(0);
                out
            };
            let answer = match (name, kind) {
                ("_mongodb._tcp.c0.example.net", SRV) => {
                    vec![srv("b.c0.example.net"), srv("a.c0.example.net")]
                }
                ("_mongodb._tcp.bad.example.net", SRV) => vec![srv("evil.other.org")],
                ("c0.example.net", TXT) => {
                    vec![b"\x25authSource=admin&replicaSet=rs0&ssl=x".to_vec()]
                }
                _ => vec![],
            };
            Box::pin(async move { Ok(answer) })
        }
    }

    #[test]
    fn srv_gives_hosts_sorted_and_the_options_dns_may_set() {
        let found = futures_lite(resolve(&Fixed, "c0.example.net.")).unwrap();
        assert_eq!(
            found.hosts,
            [("a.c0.example.net".to_string(), 27017), ("b.c0.example.net".to_string(), 27017)]
        );
        assert_eq!(
            found.options.into_iter().collect::<Vec<_>>(),
            [("authsource".to_string(), "admin".to_string()), ("replicaset".into(), "rs0".into())]
        );
        let refused = futures_lite(resolve(&Fixed, "bad.example.net")).unwrap_err();
        assert!(refused.contains("outside its own domain"), "{refused}");
        let short = futures_lite(resolve(&Fixed, "example.net")).unwrap_err();
        assert!(short.starts_with("An srv name has at least three parts"), "{short}");
        let none = futures_lite(resolve(&Fixed, "none.example.net")).unwrap_err();
        assert_eq!(none, "No SRV record for _mongodb._tcp.none.example.net — is the name right?");
    }

    fn futures_lite<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(future)
    }
}
