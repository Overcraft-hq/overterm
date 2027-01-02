//! AWS Signature Version 4, as S3 and everything that speaks it checks a
//! request: a canonical request, the string to sign, a key derived from the
//! secret by date, region and service. The request in, its headers (or,
//! presigned, its URL) out. Swift's `S3Signer`.

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use jiff::Timestamp;
use sha2::{Digest, Sha256};

/// The payload's hash when the body isn't hashed up front (a file streamed).
pub const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";

/// Who signs, where.
#[derive(Clone)]
pub struct Signer {
    pub access_key: String,
    pub secret_key: String,
    pub session_token: Option<String>,
    pub region: String,
    pub service: String,
    /// The path's segments encoded twice, as AWS signs for every service but
    /// S3 — the API client's; the storage and database clients sign once.
    pub path_encoded_twice: bool,
}

impl std::fmt::Debug for Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signer")
            .field("region", &self.region)
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

/// A URL's parts as Foundation's `URLComponents` has them, escapes as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
}

impl Url {
    /// `scheme://[user@]host[:port][/path][?query][#fragment]`; `None` for
    /// anything else.
    pub fn parse(text: &str) -> Option<Url> {
        let (scheme, rest) = text.split_once("://")?;
        let rest = rest.split('#').next().unwrap_or_default();
        let (before, query) = match rest.split_once('?') {
            Some((before, query)) => (before, Some(query.to_string())),
            None => (rest, None),
        };
        let (authority, path) = match before.find('/') {
            Some(at) => (&before[..at], before[at..].to_string()),
            None => (before, String::new()),
        };
        let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
            let (host, after) = inner.split_once(']')?;
            (host.to_string(), after.strip_prefix(':').map(|it| it.parse().ok()).unwrap_or(None))
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) => (host.to_string(), Some(port.parse().ok()?)),
                None => (authority.to_string(), None),
            }
        };
        Some(Url { scheme: scheme.to_lowercase(), host, port, path, query })
    }

    pub fn text(&self) -> String {
        let port = self.port.map(|it| format!(":{it}")).unwrap_or_default();
        let host =
            if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let query = self.query.as_ref().map(|it| format!("?{it}")).unwrap_or_default();
        format!("{}://{host}{port}{}{query}", self.scheme, self.path)
    }
}

type HmacSha256 = Hmac<Sha256>;

fn hmac(key: &[u8], text: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(text.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// Bytes as lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

/// SHA-256 of the bytes, in hexadecimal.
pub fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// The time as SigV4 stamps it, and its day.
pub fn stamps(date: Timestamp) -> (String, String) {
    let stamp = date.strftime("%Y%m%dT%H%M%SZ").to_string();
    let day = stamp[..8].to_string();
    (stamp, day)
}

/// The Host header: the port only where it isn't the scheme's own.
pub fn host_header(url: &Url) -> String {
    match url.port {
        Some(port)
            if !((url.scheme == "https" && port == 443)
                || (url.scheme == "http" && port == 80)) =>
        {
            format!("{}:{port}", url.host)
        }
        _ => url.host.clone(),
    }
}

/// RFC 3986's unreserved characters, everything else %XX.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Foundation's `removingPercentEncoding`: `None` where an escape is broken or
/// what it makes isn't UTF-8.
pub fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = (*bytes.get(i + 1)? as char).to_digit(16)?;
            let low = (*bytes.get(i + 2)? as char).to_digit(16)?;
            out.push(u8::try_from(high * 16 + low).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The path as sent, each segment encoded once (S3 doesn't double-encode) —
/// or, for every other service, that encoded once more.
pub fn canonical_path(url: &Url, encoded_twice: bool) -> String {
    if url.path.is_empty() {
        return "/".into();
    }
    url.path
        .split('/')
        .map(|segment| {
            let once = encode(&decode(segment).unwrap_or_else(|| segment.to_string()));
            if encoded_twice { encode(&once) } else { once }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The query's pairs, each part encoded, sorted by name then value.
pub fn canonical_query(url: &Url) -> String {
    let Some(query) = url.query.as_deref().filter(|it| !it.is_empty()) else {
        return String::new();
    };
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|it| !it.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (
                encode(&decode(name).unwrap_or_else(|| name.into())),
                encode(&decode(value).unwrap_or_else(|| value.into())),
            )
        })
        .collect();
    pairs.sort();
    pairs.into_iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("&")
}

/// Foundation's whitespace trimming of a header's value: spaces and tabs.
fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(
            c,
            '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

impl Signer {
    pub fn new(
        access_key: impl Into<String>,
        secret_key: impl Into<String>,
        region: impl Into<String>,
    ) -> Signer {
        Signer {
            access_key: access_key.into(),
            secret_key: secret_key.into(),
            session_token: None,
            region: region.into(),
            service: "s3".into(),
            path_encoded_twice: false,
        }
    }

    fn signing_key(&self, day: &str) -> Vec<u8> {
        let mut key = format!("AWS4{}", self.secret_key).into_bytes();
        for part in [day, self.region.as_str(), self.service.as_str(), "aws4_request"] {
            key = hmac(&key, part);
        }
        key
    }

    fn signature(&self, canonical: &str, stamp: &str, day: &str, scope: &str) -> String {
        let to_sign = ["AWS4-HMAC-SHA256", stamp, scope, &sha256(canonical.as_bytes())].join("\n");
        hex(&hmac(&self.signing_key(day), &to_sign))
    }

    /// The headers that sign the request — Authorization, x-amz-date,
    /// x-amz-content-sha256, and the token when there is one — with those
    /// given, Host left out.
    pub fn sign(
        &self,
        method: &str,
        url: &Url,
        headers: &BTreeMap<String, String>,
        payload_hash: &str,
        date: Timestamp,
    ) -> BTreeMap<String, String> {
        let (stamp, day) = stamps(date);
        let mut headers = headers.clone();
        headers.insert("host".into(), host_header(url));
        headers.insert("x-amz-date".into(), stamp.clone());
        headers.insert("x-amz-content-sha256".into(), payload_hash.into());
        if let Some(token) = &self.session_token {
            headers.insert("x-amz-security-token".into(), token.clone());
        }
        let lowered: BTreeMap<String, String> = headers
            .iter()
            .map(|(name, value)| (name.to_lowercase(), trim_blanks(value).to_string()))
            .collect();
        let names: Vec<&String> = lowered.keys().collect();
        let signed_names = names.iter().map(|it| it.as_str()).collect::<Vec<_>>().join(";");
        let canonical = [
            method.to_string(),
            canonical_path(url, self.path_encoded_twice),
            canonical_query(url),
            names.iter().map(|name| format!("{name}:{}\n", lowered[*name])).collect::<String>(),
            signed_names.clone(),
            payload_hash.to_string(),
        ]
        .join("\n");
        let scope = format!("{day}/{}/{}/aws4_request", self.region, self.service);
        let signature = self.signature(&canonical, &stamp, &day, &scope);
        headers.insert(
            "Authorization".into(),
            format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_names}, Signature={signature}", self.access_key),
        );
        headers.remove("host");
        headers
    }

    /// A URL anyone can GET until it expires (at most a week).
    pub fn presign(&self, url: &Url, expires: f64, date: Timestamp) -> Url {
        let (stamp, day) = stamps(date);
        let scope = format!("{day}/{}/{}/aws4_request", self.region, self.service);
        let mut items: Vec<(String, String)> = url
            .query
            .as_deref()
            .filter(|it| !it.is_empty())
            .map(|query| {
                query
                    .split('&')
                    .map(|pair| {
                        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                        (
                            decode(name).unwrap_or_else(|| name.into()),
                            decode(value).unwrap_or_else(|| value.into()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let seconds = expires.clamp(1.0, 604_800.0) as i64;
        items.extend([
            ("X-Amz-Algorithm".to_string(), "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential".into(), format!("{}/{scope}", self.access_key)),
            ("X-Amz-Date".into(), stamp.clone()),
            ("X-Amz-Expires".into(), seconds.to_string()),
            ("X-Amz-SignedHeaders".into(), "host".into()),
        ]);
        if let Some(token) = &self.session_token {
            items.push(("X-Amz-Security-Token".into(), token.clone()));
        }
        let mut unsigned = url.clone();
        unsigned.query = Some(
            items
                .iter()
                .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
                .collect::<Vec<_>>()
                .join("&"),
        );
        let canonical = [
            "GET".to_string(),
            canonical_path(&unsigned, false),
            canonical_query(&unsigned),
            format!("host:{}\n", host_header(&unsigned)),
            "host".into(),
            UNSIGNED_PAYLOAD.into(),
        ]
        .join("\n");
        let signature = self.signature(&canonical, &stamp, &day, &scope);
        let mut signed = unsigned;
        signed.query = signed.query.map(|it| format!("{it}&X-Amz-Signature={signature}"));
        signed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signer() -> Signer {
        Signer::new("AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "us-east-1")
    }

    fn date() -> Timestamp {
        "2013-05-24T00:00:00Z".parse().expect("a time")
    }

    /// AWS's own examples, as Swift's `S3SignerTests` check them.
    #[test]
    fn get_object_with_a_range() {
        let url = Url::parse("https://examplebucket.s3.amazonaws.com/test.txt").expect("a URL");
        let headers = signer().sign(
            "GET",
            &url,
            &BTreeMap::from([("Range".to_string(), "bytes=0-9".to_string())]),
            &sha256(b""),
            date(),
        );
        assert_eq!(
            headers["Authorization"],
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
        assert_eq!(headers["x-amz-date"], "20130524T000000Z");
        assert!(!headers.contains_key("host"));
    }

    #[test]
    fn a_presigned_url() {
        let url = Url::parse("https://examplebucket.s3.amazonaws.com/test.txt").expect("a URL");
        let signed = signer().presign(&url, 86400.0, date()).text();
        assert!(
            signed.ends_with(
                "X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
            ),
            "{signed}"
        );
    }

    #[test]
    fn keys_are_encoded_once_in_the_path() {
        assert_eq!(
            canonical_path(&Url::parse("https://h/b/My%20Folder/a+b.txt").unwrap(), false),
            "/b/My%20Folder/a%2Bb.txt"
        );
        assert_eq!(
            canonical_path(&Url::parse("https://h/b/My%20Folder").unwrap(), true),
            "/b/My%2520Folder"
        );
        assert_eq!(
            canonical_query(
                &Url::parse("https://h/b?prefix=a%2F&list-type=2&delimiter=%2F").unwrap()
            ),
            "delimiter=%2F&list-type=2&prefix=a%2F"
        );
        assert_eq!(canonical_path(&Url::parse("https://h").unwrap(), false), "/");
    }

    #[test]
    fn a_host_and_its_port() {
        assert_eq!(host_header(&Url::parse("https://h:443/x").unwrap()), "h");
        assert_eq!(host_header(&Url::parse("http://localhost:9000/x").unwrap()), "localhost:9000");
        assert_eq!(
            Url::parse("http://[::1]:9000/b?q=1").unwrap().text(),
            "http://[::1]:9000/b?q=1"
        );
    }
}
