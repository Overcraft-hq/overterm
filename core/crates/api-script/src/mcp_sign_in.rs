//! MCP authorization's network side (Swift's `MCPOAuthFlow`,
//! `MCPLoopbackRedirect`, `MCPOAuthSession`), over `overterm_api::mcp_oauth`:
//! the protected resource's metadata (RFC 9728) from the 401's challenge or
//! the well-known URIs, its authorization server's (RFC 8414, OpenID Connect
//! Discovery), a client — one kept for that issuer, one the person typed, or
//! one registered (RFC 7591) —, PKCE (S256) with a verifier from the
//! system's randomness, the browser to a loopback redirect on 127.0.0.1
//! (RFC 8252), the code exchanged with `resource` (RFC 8707). Tokens go to
//! the system's store only, and are refreshed before they expire.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use overterm_api::import::{Json, parse_json, percent_decode};
use overterm_api::mcp_oauth::{
    self, AuthorizationRequest, Challenge, Client, Failure, ReferenceSeconds, ServerMetadata,
    Store, TokenContext, Tokens,
};
use overterm_api::response::Options;
use overterm_api::url;
use overterm_net::{Cancel, Limits, Method, Net, Request};

use crate::client::target;

/// Seconds between 1970 and 2001, where Swift's `Date` counts from.
const REFERENCE_EPOCH: f64 = 978_307_200.0;

/// Now, as Swift's `Date` counts it.
pub fn now() -> ReferenceSeconds {
    let unix =
        SystemTime::now().duration_since(UNIX_EPOCH).map(|it| it.as_secs_f64()).unwrap_or_default();
    unix - REFERENCE_EPOCH
}

/// What a step says as it goes: the inspector's log.
pub type Note = Arc<dyn Fn(&str) + Send + Sync>;

fn failure(message: impl Into<String>) -> Failure {
    Failure { message: message.into() }
}

/// A PKCE code verifier (or a state): 32 bytes of the system's randomness,
/// base64url.
pub fn make_verifier() -> Result<String, Failure> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| failure("The system gave no randomness."))?;
    Ok(mcp_oauth::base64_url(&bytes))
}

/// An answer: its status, and its body as JSON (`Json::Null` when it isn't).
struct Answer {
    status: u16,
    json: Json,
}

/// One HTTP exchange, as the sign-in makes them.
fn exchange(net: &Net, request: Request, address: &str) -> Result<Answer, Failure> {
    let place = target(address, &Options::default()).map_err(failure)?;
    let transport = net
        .transport(place.address, place.host_header)
        .limits(Limits { body: 1 << 20, timeout: Duration::from_secs(30) });
    let mut request = request;
    request.path = place.path;
    let answer = transport
        .send_blocking(request, &Cancel::new())
        .map_err(|error| failure(format!("{address}: {error}")))?;
    let json = parse_json(&String::from_utf8_lossy(&answer.body)).unwrap_or(Json::Null);
    Ok(Answer { status: answer.status, json })
}

fn text(json: &Json, key: &str) -> Option<String> {
    json.get(key).and_then(Json::as_str).map(str::to_owned)
}

fn error_suffix(json: &Json) -> String {
    text(json, "error").map(|it| format!(", {it}")).unwrap_or_default()
}

/// A form POST to a token endpoint.
fn token_request(net: &Net, endpoint: &str, fields: &[(&str, &str)]) -> Result<Answer, Failure> {
    let request = Request::new(Method::POST, "")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(mcp_oauth::form(fields));
    exchange(net, request, endpoint)
}

/// The redirect's end: a listener on 127.0.0.1 taking one `GET /callback`
/// and its query — RFC 8252's loopback redirect.
pub struct LoopbackRedirect {
    port: u16,
    shared: Arc<Mutex<RedirectState>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    changed: Arc<std::sync::Condvar>,
}

#[derive(Default)]
struct RedirectState {
    answer: Option<Vec<(String, String)>>,
    stopped: bool,
}

impl LoopbackRedirect {
    /// Listening on `preferred` if it is free (a client registered with it
    /// keeps working), else on any port.
    pub fn start(preferred: Option<u16>) -> Result<LoopbackRedirect, Failure> {
        let listen = |port: u16| TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let listener = match preferred.filter(|it| *it > 0).map(listen) {
            Some(Ok(listener)) => listener,
            _ => listen(0)
                .map_err(|_| failure("Couldn't listen on 127.0.0.1 for the sign-in's redirect."))?,
        };
        let port = listener
            .local_addr()
            .map_err(|_| failure("Couldn't listen on 127.0.0.1 for the sign-in's redirect."))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|_| failure("Couldn't listen on 127.0.0.1 for the sign-in's redirect."))?;
        let redirect = LoopbackRedirect {
            port,
            shared: Arc::default(),
            stop: Arc::default(),
            changed: Arc::default(),
        };
        let (shared, stop, changed) =
            (redirect.shared.clone(), redirect.stop.clone(), redirect.changed.clone());
        thread::Builder::new()
            .name("overterm-mcp-redirect".into())
            .spawn(move || {
                use std::sync::atomic::Ordering;
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if let Some(query) = serve(stream) {
                                let mut state =
                                    shared.lock().unwrap_or_else(PoisonError::into_inner);
                                state.answer.get_or_insert(query);
                                drop(state);
                                changed.notify_all();
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(20)),
                    }
                }
            })
            .map_err(|_| failure("Couldn't listen on 127.0.0.1 for the sign-in's redirect."))?;
        Ok(redirect)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    /// The redirect's query, or a failure after `timeout`.
    pub fn wait(&self, timeout: Duration) -> Result<Vec<(String, String)>, Failure> {
        let until = Instant::now() + timeout;
        let mut state = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(answer) = &state.answer {
                return Ok(answer.clone());
            }
            if state.stopped {
                return Err(failure("The sign-in was stopped."));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(failure(format!(
                    "Nobody finished the sign-in in {} s.",
                    timeout.as_secs()
                )));
            }
            state =
                self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).stopped = true;
        self.changed.notify_all();
    }
}

impl Drop for LoopbackRedirect {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One connection to the redirect: the query of a `GET /callback`, its
/// first value of each name kept.
fn serve(mut stream: TcpStream) -> Option<Vec<(String, String)>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head = loop {
        if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
            break String::from_utf8_lossy(&buffer[..end]).into_owned();
        }
        if buffer.len() > 64 << 10 {
            respond(&mut stream, 400, "Not a request.");
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
        }
    };
    let line = head.lines().next().unwrap_or_default();
    let mut words = line.split(' ');
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method != "GET" || path != "/callback" {
        respond(&mut stream, 404, "Not here.");
        return None;
    }
    let mut items: Vec<(String, String)> = Vec::new();
    for part in query.split('#').next().unwrap_or_default().split('&').filter(|it| !it.is_empty()) {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let decode = |text: &str| percent_decode(text).unwrap_or_else(|| text.to_owned());
        let name = decode(name);
        if !items.iter().any(|(it, _)| *it == name) {
            items.push((name, decode(value)));
        }
    }
    respond(&mut stream, 200, "Overterm has the answer — you can close this window.");
    Some(items)
}

fn respond(stream: &mut TcpStream, status: u16, text: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Overterm</title><p style=\"font:15px -apple-system\">{text}</p>"
    );
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

/// Where the person signs in: the authorization URL opened, and closed once
/// the loopback redirect has its answer.
pub trait Browser: Send + Sync {
    fn open(&self, url: &str) -> Result<(), Failure>;
    fn close(&self);
}

/// An isolated run's browser (Swift's `MCPFetchBrowser`): the address
/// fetched and its redirects followed to the loopback listener, on a thread
/// of its own — nothing opens, nothing is typed. Only the loopback is
/// reached: the authorization server is the run's own.
pub struct Fetcher(pub Net);

impl Fetcher {
    fn follow(net: &Net, first: String) {
        let mut address = first;
        for _ in 0..5 {
            if !mcp_oauth::is_loopback(&address) {
                return;
            }
            let request = Request::get("").header("Accept", "text/html");
            let Ok(place) = target(&address, &Options::default()) else { return };
            let transport = net
                .transport(place.address, place.host_header)
                .limits(Limits { body: 1 << 20, timeout: Duration::from_secs(30) });
            let mut request = request;
            request.path = place.path;
            let Ok(answer) = transport.send_blocking(request, &Cancel::new()) else { return };
            if !(300..400).contains(&answer.status) {
                return;
            }
            let Some(location) = answer.header("location") else { return };
            address = location.to_owned();
        }
    }
}

impl Browser for Fetcher {
    fn open(&self, url: &str) -> Result<(), Failure> {
        if !mcp_oauth::is_loopback(url) {
            return Err(failure("An isolated run signs in only on 127.0.0.1."));
        }
        let (net, url) = (self.0.clone(), url.to_owned());
        thread::Builder::new()
            .name("mcp sign-in fetch".into())
            .spawn(move || Fetcher::follow(&net, url))
            .map_err(|_| failure("Couldn't start the sign-in."))?;
        Ok(())
    }

    fn close(&self) {}
}

/// The issuer has no registration endpoint and no client is known for it:
/// the person types one, registered there with [`typed_redirect_uri`].
pub fn needs_client_id(issuer: &str) -> String {
    format!(
        "{issuer} registers no clients by itself: type a client ID registered there, its redirect {}.",
        typed_redirect_uri()
    )
}

/// The port a client typed by the person is registered with.
pub const TYPED_PORT: u16 = 33418;

pub fn typed_redirect_uri() -> String {
    format!("http://127.0.0.1:{TYPED_PORT}/callback")
}

/// MCP authorization's sign-in, end to end.
pub struct SignIn {
    pub server: String,
    pub store: Arc<Store>,
    pub browser: Arc<dyn Browser>,
    pub net: Net,
    pub timeout: Duration,
    pub note: Note,
}

impl SignIn {
    fn json(&self, address: &str) -> Option<Json> {
        if !mcp_oauth::is_allowed(address) {
            return None;
        }
        let request = Request::get("").header("Accept", "application/json");
        let answer = exchange(&self.net, request, address).ok()?;
        (answer.status == 200 && !matches!(answer.json, Json::Null)).then_some(answer.json)
    }

    /// The protected resource metadata, checked to name the server asked about.
    pub fn resource_metadata(
        &self,
        server: &str,
        challenge: Option<&Challenge>,
    ) -> Result<Json, Failure> {
        for address in mcp_oauth::resource_metadata_urls(server, challenge) {
            let Some(value) = self.json(&address) else { continue };
            let servers = value.get("authorization_servers").and_then(Json::as_array);
            if servers.is_none_or(<[Json]>::is_empty) {
                continue;
            }
            // RFC 9728 §3.3: the document names the resource it was asked about.
            if let Some(resource) = text(&value, "resource") {
                let canonical = mcp_oauth::canonical_resource(server);
                let named = match url::components(&resource) {
                    Some(_) => mcp_oauth::canonical_resource(&resource),
                    None => mcp_oauth::canonical_resource(server),
                };
                if !canonical.starts_with(&named) {
                    return Err(failure(format!(
                        "The resource metadata at {address} is for {resource}, not {canonical}."
                    )));
                }
            }
            (self.note)(&format!("Protected resource metadata: {address}."));
            return Ok(value);
        }
        Err(failure(
            "The server published no protected resource metadata (RFC 9728): give it a bearer token as a header instead.",
        ))
    }

    /// The authorization server's metadata, checked: its issuer is the one
    /// asked about, it does PKCE with S256, its endpoints are HTTPS.
    pub fn server_metadata(&self, issuer: &str) -> Result<ServerMetadata, Failure> {
        if !mcp_oauth::is_allowed(issuer) {
            return Err(failure(format!(
                "The authorization server {issuer} isn't an HTTPS address."
            )));
        }
        for address in mcp_oauth::server_metadata_urls(issuer) {
            let Some(value) = self.json(&address) else { continue };
            let Some(metadata) = ServerMetadata::read(&value) else { continue };
            if metadata.issuer != issuer {
                return Err(failure(format!(
                    "The metadata at {address} names the issuer {}, not {issuer}.",
                    metadata.issuer
                )));
            }
            if !metadata.code_challenge_methods.iter().any(|it| it == "S256") {
                return Err(failure(format!(
                    "{issuer} doesn't say it supports PKCE with S256 — MCP authorization refuses to go on."
                )));
            }
            let endpoints = [&metadata.authorization_endpoint, &metadata.token_endpoint]
                .into_iter()
                .chain(metadata.registration_endpoint.as_ref());
            for endpoint in endpoints {
                if !mcp_oauth::is_allowed(endpoint) {
                    return Err(failure(format!("{issuer}'s endpoint {endpoint} isn't HTTPS.")));
                }
            }
            (self.note)(&format!("Authorization server metadata: {address}."));
            return Ok(metadata);
        }
        Err(failure(format!("{issuer} published no authorization server metadata.")))
    }

    /// RFC 7591: a public client of the loopback redirect, native.
    pub fn register(
        &self,
        metadata: &ServerMetadata,
        endpoint: &str,
        redirect_uri: &str,
        scope: Option<&str>,
    ) -> Result<Client, Failure> {
        let mut body = serde_json::json!({
            "client_name": "Overterm",
            "redirect_uris": [redirect_uri],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
            "application_type": "native",
        });
        if let Some(scope) = scope {
            body["scope"] = serde_json::Value::String(scope.to_owned());
        }
        let request = Request::new(Method::POST, "")
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .body(body.to_string());
        let answer = exchange(&self.net, request, endpoint)?;
        let id = text(&answer.json, "client_id").filter(|it| !it.is_empty());
        let (true, Some(id)) = (answer.status < 400, id) else {
            return Err(failure(format!(
                "{} refused to register a client ({}{}).",
                metadata.issuer,
                answer.status,
                error_suffix(&answer.json)
            )));
        };
        (self.note)(&format!("Registered as client {id} at {}.", metadata.issuer));
        Ok(Client {
            issuer: metadata.issuer.clone(),
            client_id: id,
            client_secret: text(&answer.json, "client_secret"),
            redirect_uri: Some(redirect_uri.to_owned()),
        })
    }

    /// Signs in to `server_url`: the tokens kept for it and returned.
    pub fn sign_in(
        &self,
        server_url: &str,
        challenge: Option<&Challenge>,
        typed_client_id: Option<&str>,
    ) -> Result<Tokens, Failure> {
        let resource = mcp_oauth::canonical_resource(server_url);
        let protected = self.resource_metadata(server_url, challenge)?;
        let issuer = protected
            .get("authorization_servers")
            .and_then(Json::as_array)
            .and_then(|it| it.first())
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| failure("No authorization server named."))?;
        let metadata = self.server_metadata(&issuer)?;
        let supported: Vec<String> = protected
            .get("scopes_supported")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|it| it.as_str().map(str::to_owned))
            .collect();
        let scope = mcp_oauth::scope(challenge, &supported);

        // The client: typed, kept for this issuer, or registered now.
        let typed = typed_client_id.map(str::trim).filter(|it| !it.is_empty());
        let mut client = typed.map(|id| Client {
            issuer: issuer.clone(),
            client_id: id.to_owned(),
            client_secret: None,
            redirect_uri: None,
        });
        if client.is_none() {
            client = self.store.client(&self.server, &issuer);
        }
        let preferred = client.as_ref().map(|it| {
            it.redirect_uri
                .as_deref()
                .and_then(url::components)
                .and_then(|it| it.port)
                .and_then(|it| it.parse::<u16>().ok())
                .unwrap_or(TYPED_PORT)
        });
        let redirect = LoopbackRedirect::start(preferred)?;
        let redirect_uri = redirect.redirect_uri();
        if let Some(kept) = &client
            && let Some(wanted) = &kept.redirect_uri
            && *wanted != redirect_uri
            && metadata.registration_endpoint.is_some()
        {
            // Its port is taken: registered again where offered.
            client = None;
        }
        let client = match client {
            Some(client) => client,
            None => {
                let Some(endpoint) = metadata.registration_endpoint.clone() else {
                    return Err(failure(needs_client_id(&issuer)));
                };
                self.register(&metadata, &endpoint, &redirect_uri, scope.as_deref())?
            }
        };
        self.store.set_client(Some(&client), &self.server, &issuer);

        let verifier = make_verifier()?;
        let state = make_verifier()?;
        let challenge_text = mcp_oauth::challenge_for(&verifier);
        let address = mcp_oauth::authorization_url(&AuthorizationRequest {
            endpoint: &metadata.authorization_endpoint,
            client_id: &client.client_id,
            redirect_uri: &redirect_uri,
            challenge: &challenge_text,
            state: &state,
            scope: scope.as_deref(),
            resource: &resource,
        })
        .ok_or_else(|| failure("Couldn't make the authorization address."))?;
        (self.note)(&format!(
            "Opening {} to sign in; the answer comes back to {redirect_uri}.",
            metadata.authorization_endpoint
        ));
        self.browser.open(&address)?;
        let callback = redirect.wait(self.timeout);
        self.browser.close();
        let callback = callback?;
        let code = mcp_oauth::code(&callback, &state, &metadata)?;

        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", client.client_id.as_str()),
            ("code_verifier", verifier.as_str()),
            ("resource", resource.as_str()),
        ];
        if let Some(secret) = &client.client_secret {
            fields.push(("client_secret", secret));
        }
        let answer = token_request(&self.net, &metadata.token_endpoint, &fields)?;
        if answer.status >= 400 {
            return Err(failure(format!(
                "The token endpoint refused the code ({}{}).",
                answer.status,
                error_suffix(&answer.json)
            )));
        }
        let at = now();
        let tokens = mcp_oauth::tokens(
            &answer.json,
            &TokenContext {
                now: at,
                previous: None,
                issuer: &issuer,
                token_endpoint: &metadata.token_endpoint,
                client_id: &client.client_id,
                client_secret: client.client_secret.as_deref(),
                resource: &resource,
            },
        )?;
        self.store.set_tokens(Some(&tokens), &self.server);
        let expires = tokens
            .expires_at
            .map(|it| format!(" — the token expires in {} s", (it - at).round() as i64))
            .unwrap_or_default();
        let refresh = if tokens.refresh_token.is_some() { ", a refresh token kept" } else { "" };
        (self.note)(&format!("Signed in{expires}{refresh}. Tokens are in the system's store."));
        Ok(tokens)
    }
}

/// A server's tokens while a client uses them: `Authorization` for each
/// request, refreshed first when about to expire, and once after a refusal.
pub struct Session {
    pub server: String,
    store: Arc<Store>,
    net: Net,
    note: Note,
    /// One refresh at a time: two at once would spend a rotated refresh token twice.
    refreshing: Mutex<()>,
}

impl Session {
    pub fn new(server: impl Into<String>, store: Arc<Store>, net: Net, note: Note) -> Session {
        Session { server: server.into(), store, net, note, refreshing: Mutex::new(()) }
    }

    pub fn tokens(&self) -> Option<Tokens> {
        self.store.tokens(&self.server)
    }

    /// `Bearer …`, refreshed first when it is about to expire; `None`
    /// without a sign-in.
    pub fn authorization(&self) -> Option<String> {
        let _one = self.refreshing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut tokens = self.store.tokens(&self.server)?;
        if tokens.expiring(now(), 60.0) && tokens.refresh_token.is_some() {
            tokens = self.refresh_now(&tokens).ok()?;
        }
        Some(format!("Bearer {}", tokens.access_token))
    }

    /// After a 401: a refresh, if there is a refresh token. True when there
    /// is a new token to try.
    pub fn refresh_after_refusal(&self) -> bool {
        let _one = self.refreshing.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tokens) = self.store.tokens(&self.server) else { return false };
        tokens.refresh_token.is_some() && self.refresh_now(&tokens).is_ok()
    }

    pub fn forget(&self) {
        self.store.set_tokens(None, &self.server);
    }

    pub fn refresh(&self, tokens: &Tokens) -> Result<Tokens, Failure> {
        let _one = self.refreshing.lock().unwrap_or_else(PoisonError::into_inner);
        self.refresh_now(tokens)
    }

    fn refresh_now(&self, tokens: &Tokens) -> Result<Tokens, Failure> {
        let Some(refresh_token) = &tokens.refresh_token else {
            return Err(failure("No refresh token: sign in again."));
        };
        let mut fields = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
            ("client_id", tokens.client_id.as_str()),
            ("resource", tokens.resource.as_str()),
        ];
        if let Some(secret) = &tokens.client_secret {
            fields.push(("client_secret", secret));
        }
        let answer = token_request(&self.net, &tokens.token_endpoint, &fields)?;
        if answer.status >= 400 {
            // A refresh refused (invalid_grant…) leaves no token worth keeping.
            self.store.set_tokens(None, &self.server);
            (self.note)(&format!(
                "The token could not be refreshed ({}{}): sign in again.",
                answer.status,
                error_suffix(&answer.json)
            ));
            return Err(failure(format!("The token could not be refreshed ({}).", answer.status)));
        }
        let at = now();
        let fresh = mcp_oauth::tokens(
            &answer.json,
            &TokenContext {
                now: at,
                previous: Some(tokens),
                issuer: &tokens.issuer,
                token_endpoint: &tokens.token_endpoint,
                client_id: &tokens.client_id,
                client_secret: tokens.client_secret.as_deref(),
                resource: &tokens.resource,
            },
        )?;
        self.store.set_tokens(Some(&fresh), &self.server);
        let expires = fresh
            .expires_at
            .map(|it| format!(" — it expires in {} s", (it - at) as i64))
            .unwrap_or_default();
        (self.note)(&format!("The access token was refreshed{expires}."));
        Ok(fresh)
    }
}
