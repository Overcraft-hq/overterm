//! MongoDB's sign-in, as pure parts: a `mongodb://` or `mongodb+srv://`
//! string read, SCRAM's messages (RFC 5802, RFC 7677), and what an srv
//! lookup's records say. Swift's `MongoURL`, `MongoSCRAM` and `MongoSRV`'s
//! readers; the lookup itself is the system resolver's, asked by a driver.

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use icu_normalizer::ComposingNormalizerBorrowed;
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use crate::console::search::base64_encode;
use crate::s3::decode as unescape;
use crate::units;

/// Swift's `split(separator:maxSplits:)`, empty parts left out and not
/// counted.
fn split_once_nonempty(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if c == separator {
            if at > start {
                out.push(&text[start..at]);
            }
            start = at + c.len_utf8();
            if out.len() == 1 {
                break;
            }
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

fn decoded(text: &str) -> String {
    unescape(text).unwrap_or_else(|| text.to_string())
}

/// A connection string as pasted into the form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MongoUrl {
    pub srv: bool,
    /// `host` or `host:port`, IPv6 in brackets.
    pub hosts: Vec<String>,
    pub user: String,
    pub password: Option<String>,
    pub database: String,
    /// Lowercased names, as the spec compares them.
    pub options: BTreeMap<String, String>,
}

impl MongoUrl {
    pub fn parse(text: &str) -> Option<MongoUrl> {
        let text = units::trim_space(text);
        let mut url = MongoUrl::default();
        let starts =
            |prefix: &str| text.get(..prefix.len()).is_some_and(|it| it.to_lowercase() == prefix);
        let rest = if starts("mongodb+srv://") {
            url.srv = true;
            &text["mongodb+srv://".len()..]
        } else if starts("mongodb://") {
            &text["mongodb://".len()..]
        } else {
            return None;
        };
        // Userinfo ends at the last @ before the path.
        let path_start = rest.find(['/', '?']).unwrap_or(rest.len());
        let mut authority = &rest[..path_start];
        if let Some(at) = authority.rfind('@') {
            let info = &authority[..at];
            authority = &authority[at + 1..];
            if let Some((user, secret)) = info.split_once(':') {
                url.user = decoded(user);
                url.password = Some(decoded(secret));
            } else {
                url.user = decoded(info);
            }
        }
        url.hosts = authority
            .split(',')
            .map(|it| it.trim_matches(is_blank).to_string())
            .filter(|it| !it.is_empty())
            .collect();
        if url.hosts.is_empty() {
            return None;
        }
        // An srv URL names one host and no port.
        if url.srv && (url.hosts.len() != 1 || split(&url.hosts[0]).1.is_some()) {
            return None;
        }
        let mut tail = &rest[path_start..];
        if let Some(after) = tail.strip_prefix('/') {
            let end = after.find('?').unwrap_or(after.len());
            url.database = decoded(&after[..end]);
            tail = &after[end..];
        }
        if let Some(query) = tail.strip_prefix('?') {
            for pair in query.split(['&', ';']).filter(|it| !it.is_empty()) {
                let parts = split_once_nonempty(pair, '=');
                let Some(name) = parts.first().map(|it| it.to_lowercase()) else { continue };
                let value = parts.get(1).copied().unwrap_or_default();
                url.options.insert(name, decoded(value));
            }
        }
        Some(url)
    }

    /// TLS as the string says it: `tls` or `ssl`; on for srv unless said off.
    pub fn tls(&self) -> bool {
        match self.options.get("tls").or_else(|| self.options.get("ssl")) {
            Some(value) => value.to_lowercase() == "true",
            None => self.srv,
        }
    }

    /// Asked not to check the certificate.
    pub fn insecure(&self) -> bool {
        [
            "tlsinsecure",
            "tlsallowinvalidcertificates",
            "sslallowinvalidcertificates",
            "tlsallowinvalidhostnames",
        ]
        .iter()
        .any(|it| self.options.get(*it).is_some_and(|value| value.to_lowercase() == "true"))
    }

    /// authSource, else the path's database.
    pub fn auth_source(&self) -> String {
        self.options.get("authsource").cloned().unwrap_or_else(|| self.database.clone())
    }

    pub fn ca_file(&self) -> String {
        self.options
            .get("tlscafile")
            .or_else(|| self.options.get("sslca"))
            .cloned()
            .unwrap_or_default()
    }
}

/// Swift's `Int(text)`: an optional sign, then decimal digits.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `host`, `host:port`, `[::1]:port` → its parts.
pub fn split(host_port: &str) -> (String, Option<i64>) {
    if host_port.starts_with('[')
        && let Some(close) = host_port.find(']')
    {
        let after = &host_port[close + 1..];
        return (host_port[1..close].to_string(), after.strip_prefix(':').and_then(swift_int));
    }
    let parts: Vec<&str> = host_port.split(':').collect();
    if parts.len() == 2
        && let Some(port) = swift_int(parts[1])
    {
        return (parts[0].to_string(), Some(port));
    }
    (host_port.to_string(), None)
}

// MARK: SCRAM

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mechanism {
    Sha1,
    Sha256,
    Sha512,
}

impl Mechanism {
    pub fn name(self) -> &'static str {
        match self {
            Mechanism::Sha1 => "SCRAM-SHA-1",
            Mechanism::Sha256 => "SCRAM-SHA-256",
            Mechanism::Sha512 => "SCRAM-SHA-512",
        }
    }
}

/// SCRAM as MongoDB signs in with it; SHA-512 is Kafka's.
#[derive(Clone, Debug)]
pub struct Scram {
    pub mechanism: Mechanism,
    pub user: String,
    /// What PBKDF2 is given: MongoDB's digest (SHA-1) or the prepared password.
    pub secret: String,
    pub client_nonce: String,
}

/// The system gave no random bytes for a nonce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoNonce;

impl Scram {
    /// With a nonce of the system's randomness unless one is given.
    pub fn new(
        mechanism: Mechanism,
        user: &str,
        password: &str,
        nonce: Option<&str>,
    ) -> Result<Scram, NoNonce> {
        let secret = match mechanism {
            Mechanism::Sha1 => Md5::digest(format!("{user}:mongo:{password}").as_bytes())
                .iter()
                .map(|it| format!("{it:02x}"))
                .collect(),
            Mechanism::Sha256 | Mechanism::Sha512 => sasl_prep(password),
        };
        let client_nonce = match nonce {
            Some(nonce) => nonce.to_string(),
            None => {
                let mut raw = [0u8; 24];
                getrandom::fill(&mut raw).map_err(|_| NoNonce)?;
                base64_encode(&raw)
            }
        };
        Ok(Scram { mechanism, user: user.into(), secret, client_nonce })
    }

    /// For the RFCs' examples: the password as given, no MongoDB digest.
    pub fn raw(mechanism: Mechanism, user: &str, secret: &str, nonce: &str) -> Scram {
        Scram { mechanism, user: user.into(), secret: secret.into(), client_nonce: nonce.into() }
    }

    fn escaped_user(&self) -> String {
        self.user.replace('=', "=3D").replace(',', "=2C")
    }

    pub fn client_first_bare(&self) -> String {
        format!("n={},r={}", self.escaped_user(), self.client_nonce)
    }

    pub fn client_first(&self) -> String {
        format!("n,,{}", self.client_first_bare())
    }

    /// The proof for the server's challenge, and the signature the server
    /// must answer with.
    pub fn client_final(&self, server_first: &str) -> Result<(String, Vec<u8>), String> {
        let mut fields: BTreeMap<char, String> = BTreeMap::new();
        for part in server_first.split(',').filter(|it| !it.is_empty()) {
            let mut chars = part.chars();
            let (Some(first), Some('=')) = (chars.next(), chars.next()) else { continue };
            fields.insert(first, chars.as_str().to_string());
        }
        let unread = || format!("The server's SCRAM challenge didn't read: {server_first}");
        let nonce =
            fields.get(&'r').filter(|it| it.starts_with(&self.client_nonce)).ok_or_else(unread)?;
        let salt = fields.get(&'s').and_then(|it| base64_decode(it)).ok_or_else(unread)?;
        let iterations = fields
            .get(&'i')
            .and_then(|it| swift_int(it))
            .filter(|it| *it > 0)
            .ok_or_else(unread)?;
        // A server asking for too few rounds is a downgrade.
        if iterations < 4096 {
            return Err(format!(
                "The server asked for {iterations} SCRAM iterations — fewer than 4096 is refused."
            ));
        }
        let rounds = u32::try_from(iterations).map_err(|_| unread())?;
        let salted = self.pbkdf2(self.secret.as_bytes(), &salt, rounds);
        let client_key = self.hmac(&salted, b"Client Key");
        let stored_key = self.hash(&client_key);
        let without_proof = format!("c=biws,r={nonce}");
        let auth_message = format!("{},{server_first},{without_proof}", self.client_first_bare());
        let signature = self.hmac(&stored_key, auth_message.as_bytes());
        let proof: Vec<u8> = client_key.iter().zip(&signature).map(|(a, b)| a ^ b).collect();
        let server_key = self.hmac(&salted, b"Server Key");
        Ok((
            format!("{without_proof},p={}", base64_encode(&proof)),
            self.hmac(&server_key, auth_message.as_bytes()),
        ))
    }

    fn hmac(&self, key: &[u8], data: &[u8]) -> Vec<u8> {
        fn code<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
            let mut mac =
                <M as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        }
        match self.mechanism {
            Mechanism::Sha1 => code::<Hmac<Sha1>>(key, data),
            Mechanism::Sha256 => code::<Hmac<Sha256>>(key, data),
            Mechanism::Sha512 => code::<Hmac<Sha512>>(key, data),
        }
    }

    fn hash(&self, data: &[u8]) -> Vec<u8> {
        match self.mechanism {
            Mechanism::Sha1 => Sha1::digest(data).to_vec(),
            Mechanism::Sha256 => Sha256::digest(data).to_vec(),
            Mechanism::Sha512 => Sha512::digest(data).to_vec(),
        }
    }

    fn pbkdf2(&self, password: &[u8], salt: &[u8], rounds: u32) -> Vec<u8> {
        match self.mechanism {
            Mechanism::Sha1 => {
                let mut out = vec![0u8; 20];
                pbkdf2::pbkdf2_hmac::<Sha1>(password, salt, rounds, &mut out);
                out
            }
            Mechanism::Sha256 => {
                let mut out = vec![0u8; 32];
                pbkdf2::pbkdf2_hmac::<Sha256>(password, salt, rounds, &mut out);
                out
            }
            Mechanism::Sha512 => {
                let mut out = vec![0u8; 64];
                pbkdf2::pbkdf2_hmac::<Sha512>(password, salt, rounds, &mut out);
                out
            }
        }
    }
}

/// The server's last word: its signature, or why it refused.
pub fn verify(server_final: &str, expected: &[u8]) -> Result<(), String> {
    if let Some(said) = server_final.strip_prefix("e=") {
        return Err(format!("The server refused: {said}"));
    }
    let signature = server_final
        .strip_prefix("v=")
        .and_then(|it| base64_decode(it.split(',').next().unwrap_or_default()));
    if signature.as_deref() != Some(expected) {
        return Err(
            "The server's SCRAM signature is wrong — it isn't the server it says it is.".into()
        );
    }
    Ok(())
}

/// Foundation's `Data(base64Encoded:)`: nothing outside the alphabet, the
/// padding a short group needs and any more after it.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let data = text.trim_end_matches('=');
    let pad = text.len() - data.len();
    let values: Vec<u32> = data.bytes().map(value).collect::<Option<_>>()?;
    let needed = match values.len() % 4 {
        0 if values.is_empty() => {
            // Foundation's own: padding alone, four or more, is one zero byte.
            return match pad {
                0 => Some(Vec::new()),
                1..=3 => None,
                _ => Some(vec![0]),
            };
        }
        0 => 0,
        2 => 2,
        3 => 1,
        _ => return None,
    };
    if pad < needed {
        return None;
    }
    let mut out = Vec::new();
    for chunk in values.chunks(4) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (at, it)| n | it << (18 - 6 * at));
        let three = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&three[..chunk.len() - 1]);
    }
    Some(out)
}

/// SASLprep (RFC 4013), as far as a password needs it: non-ASCII spaces as
/// a space, what maps to nothing dropped, then NFKC.
pub fn sasl_prep(password: &str) -> String {
    if password.is_ascii() {
        return password.into();
    }
    let mapped: String = password
        .chars()
        .filter(|c| {
            !matches!(
                *c as u32,
                0x00AD
                    | 0x034F
                    | 0x1806
                    | 0x180B
                    | 0x180C
                    | 0x180D
                    | 0x200B
                    | 0x200C
                    | 0x200D
                    | 0x2060
                    | 0xFEFF
                    | 0xFE00..=0xFE0F
            )
        })
        .map(|c| {
            if matches!(
                c,
                '\u{A0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
            ) {
                ' '
            } else {
                c
            }
        })
        .collect();
    ComposingNormalizerBorrowed::new_nfkc().normalize(&mapped).into_owned()
}

// MARK: srv

/// A host the record names must be in the srv name's parent domain.
pub fn shares_domain(host: &str, name: &str) -> bool {
    let parent = name
        .split('.')
        .filter(|it| !it.is_empty())
        .skip(1)
        .collect::<Vec<_>>()
        .join(".")
        .to_lowercase();
    host.to_lowercase().ends_with(&format!(".{parent}"))
}

/// SRV's rdata: priority, weight, port, then the target as DNS labels.
pub fn target(rdata: &[u8]) -> Option<(String, u16)> {
    if rdata.len() <= 7 {
        return None;
    }
    let port = u16::from(rdata[4]) << 8 | u16::from(rdata[5]);
    let mut labels = Vec::new();
    let mut at = 6;
    while at < rdata.len() {
        let length = usize::from(rdata[at]);
        if length == 0 {
            break;
        }
        if length >= 64 || at + 1 + length > rdata.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&rdata[at + 1..at + 1 + length]).into_owned());
        at += 1 + length;
    }
    if labels.is_empty() {
        return None;
    }
    Some((labels.join("."), port))
}

/// TXT's rdata: strings, each its length first.
pub fn strings(rdata: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < rdata.len() {
        let length = usize::from(rdata[at]);
        if at + 1 + length > rdata.len() {
            break;
        }
        out.push(String::from_utf8_lossy(&rdata[at + 1..at + 1 + length]).into_owned());
        at += 1 + length;
    }
    out
}
