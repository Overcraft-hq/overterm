//! MCP authorization's pure parts (Swift's `MCPOAuth`): what a refusing
//! server's challenge says, where metadata is looked for, PKCE's challenge,
//! the authorization request, the checks on its answer, the token
//! endpoint's answer, and what the system's store keeps of a sign-in — in
//! Swift's own JSON, so a sign-in made by either app is read by the other.

use std::sync::Arc;

use overterm_platform::secrets::{Secret, SecretName, SecretStore};
use sha2::{Digest, Sha256};

use crate::import::{Json, parse_json, trim_spaces};
use crate::mcp_config::SECRETS_SERVICE;
use crate::protobuf::base64;
use crate::url;

/// Seconds since 2001-01-01 UTC, as Swift's `Date` counts them (and keeps them in JSON).
pub type ReferenceSeconds = f64;

/// What a server said when it refused a request: RFC 6750's `Bearer`
/// challenge, with RFC 9728's `resource_metadata`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Challenge {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

impl Challenge {
    /// A `WWW-Authenticate` header's Bearer parameters; `None` when it
    /// names no Bearer challenge.
    pub fn parse(header: Option<&str>) -> Option<Challenge> {
        let header = header?;
        let at = header.to_ascii_lowercase().find("bearer")?;
        let mut parameters: Vec<(String, String)> = Vec::new();
        let mut rest = &header[at + 6..];
        while !rest.is_empty() {
            rest = rest.trim_start_matches([' ', ',', '\t']);
            let Some(equals) = rest.find('=') else { break };
            let name = trim_spaces(&rest[..equals]).to_lowercase();
            rest = rest[equals + 1..].trim_start_matches(' ');
            let mut value = String::new();
            if let Some(quoted) = rest.strip_prefix('"') {
                rest = quoted;
                let mut escaped = false;
                let mut end = rest.len();
                for (offset, c) in rest.char_indices() {
                    if escaped {
                        value.push(c);
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        end = offset + 1;
                        break;
                    } else {
                        value.push(c);
                    }
                }
                rest = &rest[end..];
            } else {
                let end = rest.find(',').unwrap_or(rest.len());
                value = trim_spaces(&rest[..end]).to_owned();
                rest = &rest[end..];
            }
            // A name with a space in it is the next scheme's: its token, then a parameter.
            let key = name
                .split(' ')
                .rfind(|it| !it.is_empty())
                .map_or_else(|| name.clone(), str::to_owned);
            if !parameters.iter().any(|(it, _)| *it == key) {
                parameters.push((key, value));
            }
        }
        let find =
            |key: &str| parameters.iter().find(|(it, _)| it == key).map(|(_, value)| value.clone());
        Some(Challenge {
            resource_metadata: find("resource_metadata").and_then(|it| url::foundation(&it)),
            scope: find("scope"),
            error: find("error"),
        })
    }
}

/// An authorization server's metadata (RFC 8414, or OpenID Connect
/// Discovery), as far as the client reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMetadata {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub code_challenge_methods: Vec<String>,
    pub iss_parameter_supported: bool,
    pub scopes_supported: Vec<String>,
}

fn strings(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|it| it.as_str().map(str::to_owned))
        .collect()
}

impl ServerMetadata {
    pub fn read(value: &Json) -> Option<ServerMetadata> {
        let address = |key: &str| value.get(key).and_then(Json::as_str).and_then(url::foundation);
        Some(ServerMetadata {
            issuer: value.get("issuer")?.as_str()?.to_owned(),
            authorization_endpoint: address("authorization_endpoint")?,
            token_endpoint: address("token_endpoint")?,
            registration_endpoint: address("registration_endpoint"),
            code_challenge_methods: strings(value.get("code_challenge_methods_supported")),
            iss_parameter_supported: value
                .get("authorization_response_iss_parameter_supported")
                .and_then(Json::as_bool)
                == Some(true),
            scopes_supported: strings(value.get("scopes_supported")),
        })
    }
}

/// A client registered with an authorization server — by dynamic
/// registration (RFC 7591) or typed by the person. Bound to the issuer that
/// issued it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    /// The loopback redirect it was registered with; `None` for one typed.
    pub redirect_uri: Option<String>,
}

/// What a sign-in got: kept in the system's store only.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<ReferenceSeconds>,
    pub scope: Option<String>,
    pub issuer: String,
    pub token_endpoint: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub resource: String,
}

impl Tokens {
    /// Expired, or about to be: refreshed before it is sent.
    pub fn expiring(&self, now: ReferenceSeconds, margin: f64) -> bool {
        self.expires_at.is_some_and(|at| at - now < margin)
    }
}

/// Why a step of a sign-in stopped, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

fn fail<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure { message: message.into() })
}

/// The server's canonical URI (RFC 8707 §2): scheme and host lowercased, no
/// fragment, no query, no trailing slash.
pub fn canonical_resource(address: &str) -> String {
    let Some(mut parts) = url::components(address) else { return address.to_owned() };
    parts.scheme = parts.scheme.map(|it| it.to_lowercase());
    parts.host = parts.host.map(|it| it.to_lowercase());
    parts.fragment = None;
    parts.query = None;
    if parts.path.ends_with('/') {
        parts.path.pop();
    }
    parts.string()
}

fn without_trailing_slash(path: String) -> String {
    match path.strip_suffix('/') {
        Some(it) => it.to_owned(),
        None => path,
    }
}

/// Where the protected resource metadata is looked for, in order: the
/// challenge's `resource_metadata`, then the well-known URI with the
/// server's path, then at the root (RFC 9728 §3).
pub fn resource_metadata_urls(server: &str, challenge: Option<&Challenge>) -> Vec<String> {
    let mut urls: Vec<String> =
        challenge.and_then(|it| it.resource_metadata.clone()).into_iter().collect();
    let Some(mut root) = url::components(server) else { return urls };
    let path = without_trailing_slash(root.decoded_path());
    root.query = None;
    root.fragment = None;
    if !path.is_empty() {
        root.set_path(&format!("/.well-known/oauth-protected-resource{path}"));
        urls.extend(root.url());
    }
    root.set_path("/.well-known/oauth-protected-resource");
    urls.extend(root.url());
    urls
}

/// Where an issuer's metadata is looked for, in the order MCP authorization
/// gives: OAuth's with the path inserted, OpenID's with it inserted,
/// OpenID's appended — or, without a path, OAuth's then OpenID's.
pub fn server_metadata_urls(issuer: &str) -> Vec<String> {
    let Some(mut parts) = url::components(issuer) else { return Vec::new() };
    let path = without_trailing_slash(parts.decoded_path());
    parts.query = None;
    parts.fragment = None;
    let mut at = |new_path: &str| {
        parts.set_path(new_path);
        parts.url()
    };
    if path.is_empty() {
        return [
            at("/.well-known/oauth-authorization-server"),
            at("/.well-known/openid-configuration"),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    [
        at(&format!("/.well-known/oauth-authorization-server{path}")),
        at(&format!("/.well-known/openid-configuration{path}")),
        at(&format!("{path}/.well-known/openid-configuration")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// An endpoint the client may use: HTTPS, or HTTP to this machine's
/// loopback.
pub fn is_allowed(address: &str) -> bool {
    match url::components(address).and_then(|it| it.scheme).map(|it| it.to_lowercase()).as_deref() {
        Some("https") => true,
        Some("http") => is_loopback(address),
        _ => false,
    }
}

pub fn is_loopback(address: &str) -> bool {
    let host = url::components(address)
        .and_then(|it| it.bare_host().map(str::to_lowercase))
        .unwrap_or_default();
    ["127.0.0.1", "localhost", "::1", "[::1]"].contains(&host.as_str())
}

/// A PKCE code verifier's S256 challenge: base64url(SHA-256(verifier)).
pub fn challenge_for(verifier: &str) -> String {
    base64_url(&Sha256::digest(verifier.as_bytes()))
}

pub fn base64_url(data: &[u8]) -> String {
    base64(data).replace('+', "-").replace('/', "_").replace('=', "")
}

/// The scopes asked: the challenge's, else every one the resource metadata
/// lists, else none.
pub fn scope(challenge: Option<&Challenge>, supported: &[String]) -> Option<String> {
    if let Some(scope) = challenge.and_then(|it| it.scope.clone()).filter(|it| !it.is_empty()) {
        return Some(scope);
    }
    (!supported.is_empty()).then(|| supported.join(" "))
}

pub struct AuthorizationRequest<'a> {
    pub endpoint: &'a str,
    pub client_id: &'a str,
    pub redirect_uri: &'a str,
    pub challenge: &'a str,
    pub state: &'a str,
    pub scope: Option<&'a str>,
    pub resource: &'a str,
}

/// The authorization request's URL, its items added to the endpoint's own
/// query as `URLComponents` adds them, `+` spelled out.
pub fn authorization_url(request: &AuthorizationRequest<'_>) -> Option<String> {
    let mut address = url::foundation(request.endpoint)?;
    let mut items = vec![
        ("response_type", "code"),
        ("client_id", request.client_id),
        ("redirect_uri", request.redirect_uri),
        ("code_challenge", request.challenge),
        ("code_challenge_method", "S256"),
        ("state", request.state),
        ("resource", request.resource),
    ];
    if let Some(scope) = request.scope {
        items.push(("scope", scope));
    }
    for (name, value) in items {
        address = url::with_query_item(&address, name, value);
    }
    // `+` is a space to a form decoder: spelled out.
    let mut parts = url::components(&address)?;
    parts.query = parts.query.map(|it| it.replace('+', "%2B"));
    parts.url()
}

/// RFC 9207 §2.4: a present `iss` must be the issuer recorded, compared as
/// a plain string; absent, it is refused only where the server says it
/// sends one.
pub fn issuer_accepted(iss: Option<&str>, recorded: &str, advertised: bool) -> bool {
    match iss {
        Some(iss) => iss == recorded,
        None => !advertised,
    }
}

/// The answer the redirect carried, checked before the code goes anywhere:
/// the state, the issuer, the error — in that order.
pub fn code(
    callback: &[(String, String)],
    state: &str,
    metadata: &ServerMetadata,
) -> Result<String, Failure> {
    let field =
        |key: &str| callback.iter().find(|(it, _)| it == key).map(|(_, value)| value.as_str());
    if field("state") != Some(state) {
        return fail(
            "The sign-in came back with another state — it was not this one, and is ignored.",
        );
    }
    if !issuer_accepted(field("iss"), &metadata.issuer, metadata.iss_parameter_supported) {
        return fail(format!(
            "The sign-in came back from another issuer than {} — it is ignored.",
            metadata.issuer
        ));
    }
    if let Some(error) = field("error") {
        let description =
            field("error_description").map(|it| format!(" — {it}")).unwrap_or_default();
        return fail(format!("The authorization server refused: {error}{description}"));
    }
    match field("code") {
        Some(code) if !code.is_empty() => Ok(code.to_owned()),
        _ => fail("The sign-in came back without a code."),
    }
}

/// Where a sign-in's tokens are for.
pub struct TokenContext<'a> {
    pub now: ReferenceSeconds,
    pub previous: Option<&'a Tokens>,
    pub issuer: &'a str,
    pub token_endpoint: &'a str,
    pub client_id: &'a str,
    pub client_secret: Option<&'a str>,
    pub resource: &'a str,
}

/// A token endpoint's answer (RFC 6749 §5.1); the refresh token kept when a
/// refresh doesn't send a new one.
pub fn tokens(answer: &Json, context: &TokenContext<'_>) -> Result<Tokens, Failure> {
    let text = |key: &str| answer.get(key).and_then(Json::as_str).map(str::to_owned);
    let Some(access) = text("access_token").filter(|it| !it.is_empty()) else {
        let error = text("error").map(|error| {
            let description =
                text("error_description").map(|it| format!(" — {it}")).unwrap_or_default();
            format!(": {error}{description}")
        });
        return fail(format!(
            "The token endpoint gave no access token{}",
            error.unwrap_or_else(|| ".".into())
        ));
    };
    if let Some(kind) = text("token_type").filter(|it| it.to_lowercase() != "bearer") {
        return fail(format!(
            "The token endpoint gave a {kind} token; MCP takes Bearer tokens only."
        ));
    }
    let life = match answer.get("expires_in") {
        Some(Json::Integer(digits)) => digits.parse::<f64>().ok(),
        Some(Json::Float(value)) => Some(*value),
        Some(Json::String(value)) => value.parse::<f64>().ok(),
        _ => None,
    };
    Ok(Tokens {
        access_token: access,
        refresh_token: text("refresh_token")
            .or_else(|| context.previous.and_then(|it| it.refresh_token.clone())),
        expires_at: life.map(|it| context.now + it),
        scope: text("scope").or_else(|| context.previous.and_then(|it| it.scope.clone())),
        issuer: context.issuer.to_owned(),
        token_endpoint: context.token_endpoint.to_owned(),
        client_id: context.client_id.to_owned(),
        client_secret: context.client_secret.map(str::to_owned),
        resource: context.resource.to_owned(),
    })
}

/// A form body, every value percent-encoded as
/// `application/x-www-form-urlencoded` wants.
pub fn form(fields: &[(&str, &str)]) -> String {
    let encode = |text: &str| {
        let mut out = String::new();
        for c in text.chars() {
            // Foundation encodes every character past ASCII, letters too.
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
                out.push(c);
            } else {
                let mut buffer = [0; 4];
                for byte in c.encode_utf8(&mut buffer).bytes() {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
        }
        out
    };
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

// MARK: What the store keeps

/// A value as Swift's `JSONEncoder` writes it: `/` escaped.
fn encoded(text: &str) -> String {
    Json::String(text.to_owned()).compact().replace('/', "\\/")
}

fn object(fields: &[(&str, Option<String>)]) -> String {
    let kept: Vec<String> = fields
        .iter()
        .filter_map(|(key, value)| value.as_ref().map(|value| format!("\"{key}\":{value}")))
        .collect();
    format!("{{{}}}", kept.join(","))
}

impl Tokens {
    /// As the Swift app keeps it: `Codable`'s JSON, the date in seconds since 2001.
    pub fn json(&self) -> String {
        let text = |value: &Option<String>| value.as_deref().map(encoded);
        object(&[
            ("accessToken", Some(encoded(&self.access_token))),
            ("refreshToken", text(&self.refresh_token)),
            ("expiresAt", self.expires_at.map(|it| Json::Float(it).compact())),
            ("scope", text(&self.scope)),
            ("issuer", Some(encoded(&self.issuer))),
            ("tokenEndpoint", Some(encoded(&self.token_endpoint))),
            ("clientID", Some(encoded(&self.client_id))),
            ("clientSecret", text(&self.client_secret)),
            ("resource", Some(encoded(&self.resource))),
        ])
    }

    /// What the Swift app or this one kept, read as `JSONDecoder` reads it.
    pub fn from_json(text: &str) -> Option<Tokens> {
        let value = parse_json(text).filter(Json::is_object)?;
        let required = |key: &str| value.get(key)?.as_str().map(str::to_owned);
        let optional = |key: &str| -> Option<Option<String>> {
            match value.get(key) {
                None | Some(Json::Null) => Some(None),
                Some(Json::String(text)) => Some(Some(text.clone())),
                Some(_) => None,
            }
        };
        let expires_at = match value.get("expiresAt") {
            None | Some(Json::Null) => None,
            Some(Json::Integer(digits)) => Some(digits.parse::<f64>().ok()?),
            Some(Json::Float(value)) => Some(*value),
            Some(_) => return None,
        };
        Some(Tokens {
            access_token: required("accessToken")?,
            refresh_token: optional("refreshToken")?,
            expires_at,
            scope: optional("scope")?,
            issuer: required("issuer")?,
            token_endpoint: required("tokenEndpoint").and_then(|it| url::foundation(&it))?,
            client_id: required("clientID")?,
            client_secret: optional("clientSecret")?,
            resource: required("resource")?,
        })
    }
}

impl Client {
    pub fn json(&self) -> String {
        let text = |value: &Option<String>| value.as_deref().map(encoded);
        object(&[
            ("issuer", Some(encoded(&self.issuer))),
            ("clientID", Some(encoded(&self.client_id))),
            ("clientSecret", text(&self.client_secret)),
            ("redirectURI", text(&self.redirect_uri)),
        ])
    }

    pub fn from_json(text: &str) -> Option<Client> {
        let value = parse_json(text).filter(Json::is_object)?;
        let optional = |key: &str| -> Option<Option<String>> {
            match value.get(key) {
                None | Some(Json::Null) => Some(None),
                Some(Json::String(text)) => Some(Some(text.clone())),
                Some(_) => None,
            }
        };
        Some(Client {
            issuer: value.get("issuer")?.as_str()?.to_owned(),
            client_id: value.get("clientID")?.as_str()?.to_owned(),
            client_secret: optional("clientSecret")?,
            redirect_uri: optional("redirectURI")?,
        })
    }
}

/// A server's OAuth state in the system's store: its tokens, and the
/// clients registered for it by issuer. Never a file, never a log.
pub struct Store {
    pub secrets: Arc<dyn SecretStore>,
}

pub const TOKENS_NAME: &str = "oauth.tokens";

impl Store {
    fn name(server: &str, name: &str) -> SecretName {
        SecretName::new(SECRETS_SERVICE, format!("{server}|{name}"))
    }

    fn read(&self, server: &str, name: &str) -> Option<String> {
        let secret = self.secrets.read(&Self::name(server, name)).ok()??;
        secret.expose_text().map(str::to_owned)
    }

    fn write(&self, value: Option<String>, server: &str, name: &str) {
        let key = Self::name(server, name);
        let _ = self.secrets.remove(&key);
        let Some(value) = value.filter(|it| !it.is_empty()) else { return };
        let label = format!("Overterm MCP: {name} ({server})");
        let _ = self.secrets.write(&key, &label, &Secret::from(value));
    }

    pub fn tokens(&self, server: &str) -> Option<Tokens> {
        self.read(server, TOKENS_NAME).and_then(|it| Tokens::from_json(&it))
    }

    pub fn set_tokens(&self, tokens: Option<&Tokens>, server: &str) {
        self.write(tokens.map(Tokens::json), server, TOKENS_NAME);
    }

    pub fn client(&self, server: &str, issuer: &str) -> Option<Client> {
        self.read(server, &format!("oauth.client|{issuer}")).and_then(|it| Client::from_json(&it))
    }

    pub fn set_client(&self, client: Option<&Client>, server: &str, issuer: &str) {
        self.write(client.map(Client::json), server, &format!("oauth.client|{issuer}"));
    }
}
