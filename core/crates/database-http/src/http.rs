//! The HTTP the drivers over a REST API share (Swift's `HTTPDriverTransport`
//! and `ClickHouseTrust`): where a connection's requests go — TLS as its mode
//! says, the certificate checked only on Verify Full —, a path with its query
//! escaped, and a failure to reach the server said in plain words.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use overterm_database::connection::{Connection, Kind, SslMode};
use overterm_database::result::DatabaseError;
use overterm_database::s3::{self, Signer, Url};
use overterm_database_tls::Trust;
use overterm_net::{Address, Cancel, Error, Limits, Net, Request, Response, Stream, Transport};
use serde_json::Value;
use zeroize::Zeroizing;

/// How a connection's requests go out.
pub struct Http {
    transport: Transport,
    kind: Kind,
    /// `host:port`, for what is said.
    place: String,
    host: String,
    port: u16,
    tls: bool,
    /// What the requests' `Host` says: what SigV4 signs.
    host_header: String,
    /// The connection's base path, `/base` or nothing.
    base: String,
    cancel: Mutex<Cancel>,
}

/// An AWS profile's keys, as the app resolved them (the person's
/// `~/.aws/credentials`, or the AWS CLI for one without a key there): never
/// read here.
#[derive(Clone)]
pub struct AwsCredentials {
    pub access_key: String,
    pub secret_key: Zeroizing<String>,
    pub session_token: Option<Zeroizing<String>>,
    /// The profile's region, when it names one.
    pub region: Option<String>,
}

impl std::fmt::Debug for AwsCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AwsCredentials").field("region", &self.region).finish_non_exhaustive()
    }
}

impl AwsCredentials {
    /// The headers that sign `request` (its body already in it) for `service`
    /// in `region`, as SigV4 has them; `host_header` what its Host says.
    pub fn signed(
        &self,
        request: Request,
        host_header: &str,
        tls: bool,
        region: &str,
        service: &str,
    ) -> Request {
        let payload = s3::sha256(&request.body);
        self.signed_over(request, &payload, host_header, tls, region, service)
    }

    /// [`signed`](Self::signed) for a body sent as it is read: its hash
    /// worked out beforehand, a piece at a time.
    pub fn signed_over(
        &self,
        request: Request,
        payload: &str,
        host_header: &str,
        tls: bool,
        region: &str,
        service: &str,
    ) -> Request {
        let mut signer = Signer::new(self.access_key.clone(), self.secret_key.as_str(), region);
        signer.service = service.to_owned();
        signer.session_token = self.session_token.as_ref().map(|it| it.as_str().to_owned());
        let (route, query) = match request.path.split_once('?') {
            Some((route, query)) => (route.to_owned(), Some(query.to_owned())),
            None => (request.path.clone(), None),
        };
        let (host, port) = split_host(host_header);
        let url = Url {
            scheme: if tls { "https" } else { "http" }.into(),
            host,
            port,
            path: route,
            query,
        };
        let mut headers = BTreeMap::new();
        for (name, value) in &request.headers {
            if name.eq_ignore_ascii_case("content-type")
                || name.to_lowercase().starts_with("x-amz-")
            {
                headers.insert(name.to_lowercase(), value.clone());
            }
        }
        let method = request.method.as_str().to_owned();
        let signed = signer.sign(&method, &url, &headers, payload, jiff::Timestamp::now());
        let mut request = request;
        request.headers.retain(|(name, _)| !headers.contains_key(&name.to_lowercase()));
        for (name, value) in signed {
            request = request.header(name, value);
        }
        request
    }
}

/// Where a connection's server is: its TLS, host and port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub tls: bool,
    pub host: String,
    pub port: u16,
}

impl Place {
    /// https only on Require and Verify Full (Prefer is plain: none of these
    /// negotiate), the kind's port unless the connection names one.
    pub fn of(connection: &Connection) -> Place {
        let tls = matches!(connection.ssl_mode, SslMode::Require | SslMode::VerifyFull);
        Place::with(connection, tls, connection.kind.default_port().unwrap_or(80))
    }

    /// `tls` as the driver decides, `port` unless the connection names one.
    pub fn with(connection: &Connection, tls: bool, port: u16) -> Place {
        let port = connection.port.and_then(|it| u16::try_from(it).ok()).unwrap_or(port);
        Place { tls, host: connection.host.trim().to_owned(), port }
    }
}

impl Http {
    /// `server_name`: the name a certificate is checked for, where `host` is
    /// a tunnel's local end.
    pub fn new(
        net: &Net,
        connection: &Connection,
        place: Place,
        server_name: Option<&str>,
        timeout: Duration,
    ) -> Result<Http, DatabaseError> {
        if place.host.is_empty() {
            return Err(DatabaseError::failed("The host isn't a valid address."));
        }
        let host_header = if place.port == if place.tls { 443 } else { 80 } {
            bracketed(&place.host)
        } else {
            format!("{}:{}", bracketed(&place.host), place.port)
        };
        let address = if place.tls {
            // Prefer and Require take any certificate, as libpq's do; Verify
            // Full leaves it to the system's, for the database's own name.
            let trust = if connection.ssl_mode == SslMode::VerifyFull {
                Trust::System
            } else {
                Trust::Any { sni: true }
            };
            let config = overterm_database_tls::client(&trust).map_err(DatabaseError::failed)?;
            Address::TlsWith {
                host: place.host.clone(),
                port: place.port,
                name: server_name.unwrap_or(&place.host).to_owned(),
                config,
            }
        } else {
            Address::Tcp { host: place.host.clone(), port: place.port }
        };
        let host_header_text = host_header.clone();
        let transport =
            net.transport(address, host_header).limits(Limits { body: 64 << 20, timeout });
        let base = connection.base_path.trim_matches(|it| it == '/' || it == ' ');
        Ok(Http {
            transport,
            kind: connection.kind,
            place: format!("{}:{}", place.host, place.port),
            host: place.host,
            port: place.port,
            tls: place.tls,
            host_header: host_header_text,
            base: if base.is_empty() { String::new() } else { format!("/{base}") },
            cancel: Mutex::new(Cancel::new()),
        })
    }

    /// `/base/path?query`, the query's every reserved character escaped (a
    /// query's `a + b` arrives as one).
    pub fn path(&self, path: &str, query: &[(&str, &str)]) -> String {
        let mut out = format!("{}{path}", self.base);
        if !query.is_empty() {
            out.push('?');
            out.push_str(&form(query));
        }
        out
    }

    /// A request with Basic auth, when there is a user or a password.
    pub fn basic(user: &str, password: &str) -> Option<String> {
        if user.is_empty() && password.is_empty() {
            return None;
        }
        Some(Http::basic_always(user, password))
    }

    /// Basic auth, even with neither: `Basic Og==`.
    pub fn basic_always(user: &str, password: &str) -> String {
        let pair = format!("{user}:{password}");
        format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair))
    }

    /// The request sent; a failure to reach the server said as one. Any
    /// status comes back: the driver reads its refusals.
    pub async fn send(&self, request: Request) -> Result<Response, DatabaseError> {
        let cancel = self.cancel.lock().unwrap_or_else(PoisonError::into_inner).clone();
        self.transport.send(request, &cancel).await.map_err(|error| self.unreachable(&error))
    }

    /// The answer read as it comes, until `cancel` or the end; its status
    /// any.
    pub async fn stream(&self, request: Request, cancel: &Cancel) -> Result<Stream, DatabaseError> {
        self.transport.stream(request, cancel).await.map_err(|error| self.unreachable(&error))
    }

    /// A request whose body is written as it goes (an upload), until
    /// `cancel`; its answer's status any.
    pub fn duplex(&self, request: Request, cancel: &Cancel) -> overterm_net::Duplex {
        self.transport.duplex(request, cancel)
    }

    /// What the requests' `Host` says.
    pub fn host_header(&self) -> &str {
        &self.host_header
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn tls(&self) -> bool {
        self.tls
    }

    /// Stops what is in flight; what is sent after goes out again.
    pub fn close(&self) {
        let mut cancel = self.cancel.lock().unwrap_or_else(PoisonError::into_inner);
        cancel.cancel();
        *cancel = Cancel::new();
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Why it couldn't be reached, in words: nobody there, no such host, TLS
    /// where the server speaks none (or a certificate refused).
    pub fn unreachable(&self, error: &Error) -> DatabaseError {
        let (title, place) = (self.kind.title(), &self.place);
        DatabaseError::failed(match error {
            Error::Cancelled => "Cancelled.".to_owned(),
            Error::TimedOut => format!("{title} at {place} didn't answer in time."),
            Error::Refused(_) => {
                format!("Nothing answers at {place} — is {title} running, and on that port?")
            }
            Error::NoHost(_) => format!("There's no host {} — check the name.", self.host),
            Error::Broken(why) if why.starts_with("TLS") => format!(
                "TLS failed with {place}: {why} — turn TLS off for a server that speaks plain HTTP, or don't verify a self-signed certificate."
            ),
            other => format!("Couldn't reach {title} at {place}: {other}"),
        })
    }

    /// What the server said when it refused: a JSON `message`/`error`, else
    /// its text.
    pub fn said(&self, response: &Response) -> String {
        said(&response.body, response.status, self.kind)
    }
}

/// A `Host` header's name and port: `db:9200`, `[::1]:9200`, `db`.
pub(crate) fn split_host(header: &str) -> (String, Option<u16>) {
    if let Some(rest) = header.strip_prefix('[') {
        let (host, port) = rest.split_once(']').unwrap_or((rest, ""));
        return (host.to_owned(), port.strip_prefix(':').and_then(|it| it.parse().ok()));
    }
    match header.split_once(':') {
        Some((host, port)) => (host.to_owned(), port.parse().ok()),
        None => (header.to_owned(), None),
    }
}

/// `[::1]` for an address with colons.
fn bracketed(host: &str) -> String {
    if host.contains(':') { format!("[{host}]") } else { host.to_owned() }
}

/// What the server said when it refused: a JSON `message`/`error`, else its
/// text.
pub fn said(body: &[u8], status: u16, kind: Kind) -> String {
    if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(body) {
        for key in ["message", "Message", "error", "err"] {
            if let Some(Value::String(text)) = object.get(key)
                && !text.is_empty()
            {
                return text.clone();
            }
        }
    }
    let text = String::from_utf8_lossy(&body[..body.len().min(2000)]);
    let text = text.trim();
    if text.is_empty() { format!("{} answered {status}.", kind.title()) } else { text.to_owned() }
}

/// `name=value&…`, each escaped but for the unreserved characters.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", escaped(name), escaped(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-escaped: everything but letters, digits and `-._~`.
pub fn escaped(text: &str) -> String {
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

/// A JSON value as the grid shows it: strings bare, booleans as words,
/// numbers as written, the rest as compact JSON with sorted keys.
pub fn text(value: Option<&Value>) -> Option<String> {
    overterm_database::console::search::cell(value)
}

/// A string as a JSON literal.
pub fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// A random UUID, as Swift's `UUID().uuidString` says one: capitals.
pub fn uuid() -> String {
    let mut bytes = [0u8; 16];
    // A query's id only has to differ from the others running.
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|it| format!("{it:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_is_escaped_and_a_refusal_said() {
        assert_eq!(form(&[("q", "a + b"), ("db", "my db")]), "q=a%20%2B%20b&db=my%20db");
        assert_eq!(said(br#"{"error":"no such bucket"}"#, 404, Kind::Influxdb), "no such bucket");
        assert_eq!(said(b"  ", 500, Kind::Neo4j), "Neo4j answered 500.");
        let id = uuid();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
        assert_eq!(Http::basic("", ""), None);
        assert_eq!(Http::basic("u", "p").unwrap(), "Basic dTpw");
    }
}
