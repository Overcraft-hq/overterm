//! SASL OAUTHBEARER's token, as Kafka's own client gets one (Swift's
//! `KafkaOAuth`): the client credentials grant at the connection's token URL
//! — the client ID is its user, the secret its password, from the keychain —
//! kept until 80 % of its life has passed (Kafka's refresh window), then
//! fetched again before it is sent. One fetch at a time; a refusal said in
//! the token URL's words. The request goes through `overterm-net`.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use overterm_database::result::DatabaseError;
use overterm_database_tls::Trust;
use overterm_net::{Address, Cancel, Limits, Net, Request, Transport};
use serde_json::Value;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

/// A token URL, read: where it is and its path with any query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenUrl {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl TokenUrl {
    /// As it is shown in a message: no query, which may carry a secret.
    pub fn shown(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        let path = self.path.split('?').next().unwrap_or_default();
        let host =
            if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("{scheme}://{host}:{}{path}", self.port)
    }
}

/// What's wrong with a token URL, in the form's words; `None`: nothing.
pub fn problem(text: &str) -> Option<String> {
    read_url(text).err()
}

/// The token URL as written: https, or http to this computer only; no
/// credentials or fragment in it.
pub fn read_url(text: &str) -> Result<TokenUrl, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("OAUTHBEARER needs the token URL Kafka's clients get their tokens from.".into());
    }
    let not_one = || "The token URL isn't an address — https://login.example.com/oauth2/token.";
    let (scheme, rest) = trimmed.split_once("://").ok_or_else(not_one)?;
    let scheme = scheme.to_lowercase();
    if rest.contains('#') {
        return Err("The token URL has a fragment (#…) — leave it out.".into());
    }
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    if authority.contains('@') {
        return Err("The token URL carries a user or password; the client ID and secret go in their own fields (the secret in the keychain).".into());
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner.split_once(']').ok_or_else(not_one)?;
        (host.to_string(), after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(not_one().into());
    }
    let tls = match scheme.as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(not_one().into()),
    };
    let local = ["localhost", "127.0.0.1", "::1"].contains(&host.to_lowercase().as_str());
    if !tls && !local {
        return Err(
            "The token URL must be https (http only to this Mac): the client secret goes to it."
                .into(),
        );
    }
    let port = match port {
        None => {
            if tls {
                443
            } else {
                80
            }
        }
        Some(port) => port.parse().map_err(|_| not_one())?,
    };
    let path =
        if path.is_empty() || path.starts_with('?') { format!("/{path}") } else { path.into() };
    Ok(TokenUrl { tls, host, port, path })
}

/// Percent-escaped as a form wants it: everything but letters, digits and
/// `-._~`, a space as `+` (RFC 6749, 2.3.1, as Kafka's client sends it).
fn form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The client credentials grant: the ID and secret by Basic auth, each
/// form-encoded first.
pub fn request(url: &TokenUrl, client: &str, secret: &str, scope: &str) -> Request {
    let pair = Zeroizing::new(format!("{}:{}", form(client), form(secret)));
    let basic = base64::engine::general_purpose::STANDARD.encode(pair.as_bytes());
    let mut body = "grant_type=client_credentials".to_string();
    if !scope.is_empty() {
        body += &format!("&scope={}", form(scope));
    }
    Request::new(http::Method::POST, url.path.clone())
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .header("Authorization", format!("Basic {basic}"))
        .body(body)
}

/// A token, and how long it lives from when it was fetched.
#[derive(Clone, PartialEq, Eq)]
pub struct Token {
    pub value: Zeroizing<String>,
    pub life: Duration,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token").field("life", &self.life).finish_non_exhaustive()
    }
}

impl Token {
    /// When the next is fetched, from when this one was: 80 % of its life,
    /// and never later than a minute before it ends.
    pub fn refresh(&self) -> Duration {
        self.life.mul_f64(0.8).min(self.life.saturating_sub(Duration::from_secs(60)))
    }
}

/// The token endpoint's answer: `access_token`, its life from `expires_in`,
/// else the token's own `exp` (a JWT), else five minutes; at most a week.
pub fn read(body: &[u8], status: u16, now: SystemTime) -> Result<Token, DatabaseError> {
    if body.len() > 1 << 20 {
        return Err(DatabaseError::failed(
            "The token URL answered more than 1 MB — that isn't a token.",
        ));
    }
    let object: Option<serde_json::Map<String, Value>> =
        serde_json::from_slice(body).ok().and_then(|it: Value| it.as_object().cloned());
    let field = |name: &str| object.as_ref().and_then(|it| it.get(name));
    if !(200..300).contains(&status) {
        let code = field("error").and_then(Value::as_str);
        let said = field("error_description")
            .and_then(Value::as_str)
            .map(|it| it.chars().take(300).collect::<String>());
        let words: Vec<&str> = [code, said.as_deref()].into_iter().flatten().collect();
        let hint = if status == 401 || code == Some("invalid_client") {
            " — the client ID or secret is wrong."
        } else {
            "."
        };
        let words =
            if words.is_empty() { String::new() } else { format!(" ({})", words.join(": ")) };
        return Err(DatabaseError::failed(format!(
            "Authentication failed: the token URL answered {status}{words}{hint}"
        )));
    }
    let Some(value) = field("access_token").and_then(Value::as_str).filter(|it| !it.is_empty())
    else {
        return Err(DatabaseError::failed("The token URL's answer has no access_token."));
    };
    if !value
        .chars()
        .all(|c| c.is_ascii() && !c.is_ascii_whitespace() && c != '\u{1}' && !c.is_ascii_control())
    {
        return Err(DatabaseError::failed(
            "The token URL's access_token isn't one Kafka can carry.",
        ));
    }
    let given = field("expires_in").and_then(|it| {
        it.as_f64().or_else(|| it.as_str().and_then(|text| text.trim().parse().ok()))
    });
    let life = match given.filter(|it| *it > 0.0) {
        Some(seconds) => seconds,
        None => match expiry(value) {
            Some(exp) => {
                let now = now.duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64());
                exp - now
            }
            None => 300.0,
        },
    };
    if life <= 0.0 {
        return Err(DatabaseError::failed("The token URL gave a token that has already expired."));
    }
    Ok(Token {
        value: Zeroizing::new(value.to_string()),
        life: Duration::from_secs_f64(life.min(86_400.0 * 7.0)),
    })
}

/// A JWT's `exp` (seconds since 1970), read without checking it: only to
/// know when to refresh.
pub fn expiry(token: &str) -> Option<f64> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || parts[1].len() > 64 * 1024 {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(parts[1].trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    claims.get("exp")?.as_f64()
}

/// SASL OAUTHBEARER's client message (RFC 7628): the GS2 header, then the
/// bearer token, each key-value pair ended by ^A.
pub fn initial_response(token: &str) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(format!("n,,\u{1}auth=Bearer {token}\u{1}\u{1}").into_bytes())
}

/// The broker's error challenge (`{"status":"invalid_token",…}`), said.
pub fn refusal(challenge: &[u8]) -> String {
    let status = serde_json::from_slice::<Value>(&challenge[..challenge.len().min(4096)])
        .ok()
        .and_then(|it| it.get("status")?.as_str().map(|s| s.chars().take(80).collect::<String>()));
    match status {
        Some(status) => format!("the broker refused the token ({status})"),
        None => "the broker refused the token".into(),
    }
}

/// A connection's tokens: fetched, kept and refreshed before they end.
pub struct OAuth {
    url: TokenUrl,
    transport: Transport,
    client: String,
    secret: Zeroizing<String>,
    scope: String,
    /// The token and when it was fetched; the lock makes one fetch at a time.
    kept: Mutex<Option<(Token, Instant)>>,
}

impl OAuth {
    /// `client` is the connection's user, `secret` its password. The URL's
    /// certificate is checked as the system's are.
    pub fn new(
        net: &Net,
        url: &str,
        client: &str,
        secret: Zeroizing<String>,
        scope: &str,
    ) -> Result<OAuth, DatabaseError> {
        let url = read_url(url).map_err(DatabaseError::failed)?;
        OAuth::with_trust(net, url, client, secret, scope, Trust::System)
    }

    /// The same, the URL's certificate checked as `trust` says (the tests'
    /// own server).
    pub fn with_trust(
        net: &Net,
        url: TokenUrl,
        client: &str,
        secret: Zeroizing<String>,
        scope: &str,
        trust: Trust,
    ) -> Result<OAuth, DatabaseError> {
        let host_header = if url.port == if url.tls { 443 } else { 80 } {
            url.host.clone()
        } else {
            format!("{}:{}", url.host, url.port)
        };
        let address = if url.tls {
            let config = overterm_database_tls::client(&trust).map_err(DatabaseError::failed)?;
            Address::TlsWith {
                host: url.host.clone(),
                port: url.port,
                name: url.host.clone(),
                config,
            }
        } else {
            Address::Tcp { host: url.host.clone(), port: url.port }
        };
        let transport = net
            .transport(address, host_header)
            .limits(Limits { body: 1 << 20, timeout: Duration::from_secs(10) });
        Ok(OAuth {
            url,
            transport,
            client: client.to_string(),
            secret,
            scope: scope.trim().to_string(),
            kept: Mutex::new(None),
        })
    }

    /// The token, fetched when there is none or it is due.
    pub async fn current(&self) -> Result<Token, DatabaseError> {
        let mut kept = self.kept.lock().await;
        if let Some((token, fetched)) = kept.as_ref()
            && fetched.elapsed() < token.refresh()
        {
            return Ok(token.clone());
        }
        let request = request(&self.url, &self.client, &self.secret, &self.scope);
        let answer = self.transport.send(request, &Cancel::new()).await.map_err(|error| {
            DatabaseError::failed(format!(
                "The token URL {} couldn't be reached — {error}",
                self.url.shown()
            ))
        })?;
        let token = read(&answer.body, answer.status, SystemTime::now())?;
        *kept = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    /// Forgets the token: the broker refused it, so the next is fetched.
    pub async fn forget(&self) {
        *self.kept.lock().await = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_url_is_https_or_this_macs_http() {
        let url = read_url(" https://login.example.com/oauth2/token?tenant=a ").unwrap();
        assert_eq!(
            url,
            TokenUrl {
                tls: true,
                host: "login.example.com".into(),
                port: 443,
                path: "/oauth2/token?tenant=a".into()
            }
        );
        assert_eq!(url.shown(), "https://login.example.com:443/oauth2/token");
        let local = read_url("http://[::1]:8080").unwrap();
        assert_eq!((local.host.as_str(), local.port, local.path.as_str()), ("::1", 8080, "/"));
        assert!(problem("http://login.example.com/token").unwrap().contains("must be https"));
        assert!(
            problem("https://id:secret@login.example.com/").unwrap().contains("user or password")
        );
        assert!(problem("https://login.example.com/#x").unwrap().contains("fragment"));
        assert!(problem("login.example.com").unwrap().contains("isn't an address"));
        assert!(problem("").unwrap().starts_with("OAUTHBEARER needs"));
        assert_eq!(problem("http://localhost:9000/t"), None);
    }

    #[test]
    fn the_grant_is_basic_auth_form_encoded() {
        let url = read_url("https://a.example/t").unwrap();
        let asked = request(&url, "my app", "s&c:r", "kafka read");
        assert_eq!(asked.path, "/t");
        let basic = asked.headers.iter().find(|it| it.0 == "Authorization").unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(basic.1.trim_start_matches("Basic "))
            .unwrap();
        assert_eq!(String::from_utf8(decoded).unwrap(), "my+app:s%26c%3Ar");
        assert_eq!(&asked.body[..], b"grant_type=client_credentials&scope=kafka+read");
    }

    #[test]
    fn a_token_lives_as_its_answer_says() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let token = read(br#"{"access_token":"abc","expires_in":3600}"#, 200, now).unwrap();
        assert_eq!(token.life, Duration::from_secs(3600));
        assert_eq!(token.refresh(), Duration::from_secs(2880));
        let short = read(br#"{"access_token":"abc","expires_in":"100"}"#, 200, now).unwrap();
        assert_eq!(short.refresh(), Duration::from_secs(40), "a minute before it ends");
        // A JWT's exp, else five minutes.
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"exp":1000600}"#);
        let jwt = format!("h.{claims}.s");
        let body = format!(r#"{{"access_token":"{jwt}"}}"#);
        assert_eq!(read(body.as_bytes(), 200, now).unwrap().life, Duration::from_secs(600));
        assert_eq!(
            read(br#"{"access_token":"x"}"#, 200, now).unwrap().life,
            Duration::from_secs(300)
        );
        let refused =
            read(br#"{"error":"invalid_client","error_description":"bad"}"#, 400, now).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "Authentication failed: the token URL answered 400 (invalid_client: bad) — the client ID or secret is wrong."
        );
        assert!(read(b"{}", 200, now).unwrap_err().to_string().contains("no access_token"));
        assert!(read(br#"{"access_token":"a b"}"#, 200, now).is_err());
    }

    #[test]
    fn the_sasl_message_and_a_refusal() {
        assert_eq!(&initial_response("t")[..], b"n,,\x01auth=Bearer t\x01\x01");
        assert_eq!(
            refusal(br#"{"status":"invalid_token"}"#),
            "the broker refused the token (invalid_token)"
        );
        assert_eq!(refusal(b"garbage"), "the broker refused the token");
    }
}
