//! Apache Kafka as a database connection (Swift's `KafkaDriver`), over its
//! own protocol with no client library (`overterm_database::kafka_wire`):
//! the bootstrap servers, then each partition's leader as Metadata names it
//! — or, through an SSH tunnel, the one address given for everything. TLS
//! from the first byte or none; SASL PLAIN, SCRAM-SHA-256/512, OAUTHBEARER
//! (the connection's `authSource`; [`oauth`]), the password or client
//! secret from the keychain, or GSSAPI with the system's Kerberos ticket
//! ([`kerberos`]; macOS and Linux); over TLS, a client certificate when the
//! connection names one ([`identity`]).
//!
//! Never a consumer group of its own: PEEK fetches by offset, so nobody's
//! committed offset moves. The tree: topics (partitions below, their
//! offsets) and consumer groups (their lag).
//!
//! Topics are made, deleted and their configs read and changed (CreateTopics,
//! DeleteTopics, DescribeConfigs, IncrementalAlterConfigs); an empty group's
//! offsets are reset — the plan first, EXECUTE commits it as an admin's
//! OffsetCommit, never as a member.
//!
//! With a Schema Registry ([`schema`]), a Confluent-framed key or value is
//! shown as its Avro, Protobuf or JSON Schema reads it, and a `schema`
//! column says how.
//!
//! TAIL follows a topic's new records as a log ([`tail`]), by offset as
//! PEEK reads, nobody's position moved.

pub mod compression;
pub mod identity;
pub mod kerberos;
pub mod oauth;
pub mod schema;
pub mod tail;

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::SslMode;
use overterm_database::console::kafka::{
    self as text, Command, ConfigChange, GROUPS_SCHEMA, NewTopic, ResetTarget, Start, TOPICS_SCHEMA,
};
use overterm_database::driver::{Answer, Driver};
use overterm_database::kafka_wire::{
    self as wire, Api, Failure, GroupListing, Message, Metadata, Partition, Topic,
};
use overterm_database::mongo::{self, Mechanism, Scram};
use overterm_database::monitoring::{MonitorPart, Monitoring, ServerFact, ServerOverview};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database_tls::Trust;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

/// SASL mechanisms this driver signs in with; none is no SASL.
pub const MECHANISMS: [&str; 5] =
    ["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512", "OAUTHBEARER", "GSSAPI"];

/// What a Kafka connection opens.
#[derive(Clone)]
pub struct KafkaConfig {
    /// The bootstrap servers: `a:9092,b:9092`.
    pub host: String,
    pub port: Option<u16>,
    /// The SASL user; for GSSAPI the principal whose ticket signs in
    /// (empty: the default ticket's).
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// GSSAPI's broker service (`kafka` when empty): `<service>@<host>`.
    pub kerberos_service: String,
    /// The SASL mechanism (the connection's `authSource`); empty, none.
    pub mechanism: String,
    /// Disable and Prefer are plain; Require encrypts without checking;
    /// Verify Full checks against the system's or `ca_file`.
    pub ssl_mode: SslMode,
    pub ca_file: String,
    /// The name TLS checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    pub read_only: bool,
    /// Through a tunnel: only the address given is reachable.
    pub one_address: bool,
    /// OAUTHBEARER's tokens, when that is the mechanism: the client ID is
    /// `user`, the secret `password`.
    pub oauth: Option<Arc<oauth::OAuth>>,
    /// mTLS's certificate, presented over TLS when the broker asks; none
    /// when the connection names none.
    pub client_identity: Option<identity::ClientIdentity>,
    /// The connection's Schema Registry, when it names one; shared by
    /// whatever reads with this config, so its schemas are fetched once.
    pub registry: Option<Arc<schema::Registry>>,
}

impl std::fmt::Debug for KafkaConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KafkaConfig")
            .field("host", &self.host)
            .field("mechanism", &self.mechanism)
            .finish_non_exhaustive()
    }
}

impl KafkaConfig {
    fn mechanism(&self) -> String {
        self.mechanism.trim().to_uppercase()
    }

    /// The bootstrap servers.
    pub fn seeds(&self) -> Vec<(String, u16)> {
        let fallback = self.port.unwrap_or(9092);
        let seeds: Vec<(String, u16)> = self
            .host
            .split(',')
            .map(str::trim)
            .filter(|it| !it.is_empty())
            .map(|item| {
                let (host, own) = mongo::split(item);
                let host = if host.is_empty() { "127.0.0.1".to_string() } else { host };
                (host, own.and_then(|it| u16::try_from(it).ok()).unwrap_or(fallback))
            })
            .collect();
        if seeds.is_empty() { vec![("127.0.0.1".into(), fallback)] } else { seeds }
    }
}

fn closed_words(address: &str) -> String {
    format!("{address} closed the connection.")
}

fn failed(failure: Failure) -> DatabaseError {
    DatabaseError::failed(failure.message)
}

trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

/// One socket to one broker.
struct Link {
    socket: Box<dyn Socket>,
    buffer: Vec<u8>,
    next: i32,
    address: String,
    /// When SASL's session ends (`session_lifetime_ms`): a link used past it
    /// would be closed by the broker.
    session_ends: Option<Instant>,
    broken: bool,
}

impl Link {
    fn is_active(&self) -> bool {
        !self.broken
            && self.session_ends.is_none_or(|end| Instant::now() + Duration::from_secs(10) < end)
    }

    async fn send(
        &mut self,
        api: Api,
        version: i16,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, DatabaseError> {
        let id = self.next;
        self.next = if self.next == i32::MAX { 1 } else { self.next + 1 };
        let frame = wire::request(api, version, id, body);
        let address = self.address.clone();
        let exchange = async {
            let closed = || DatabaseError::failed(closed_words(&address));
            // A write that fails is a peer that has closed: what it said
            // before closing (a TLS alert) may still be read.
            let written = match self.socket.write_all(&frame).await {
                Ok(()) => self.socket.flush().await.is_ok(),
                Err(_) => false,
            };
            loop {
                if let Some((correlation, answer, length)) =
                    wire::answer(&self.buffer).map_err(failed)?
                {
                    self.buffer.drain(..length);
                    if correlation == id {
                        return wire::body(&answer, api, version).map_err(failed);
                    }
                    continue;
                }
                // Read into the heap: a buffer on the stack would sit in
                // every future that awaits this one.
                self.buffer.reserve(64 * 1024);
                match self.socket.read_buf(&mut self.buffer).await {
                    // TLS 1.3 refuses a client's certificate after the
                    // handshake: the broker's alert comes with the first read.
                    Err(error) if error.to_string().contains("received fatal alert") => {
                        return Err(DatabaseError::failed(format!(
                            "TLS with {address} failed — {}",
                            tls_words(&error.to_string())
                        )));
                    }
                    Ok(0) | Err(_) => return Err(closed()),
                    // Nothing it says now answers a request it never had.
                    Ok(_) if !written => return Err(closed()),
                    Ok(_) => {}
                }
            }
        };
        let answer = tokio::time::timeout(timeout, exchange).await.unwrap_or_else(|_| {
            Err(DatabaseError::failed(format!(
                "{} didn't answer {} in time.",
                self.address,
                api.name()
            )))
        });
        if answer.is_err() {
            self.broken = true;
        }
        answer
    }
}

/// Which link a request goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum To {
    Bootstrap,
    Broker(i32),
}

#[derive(Default)]
struct State {
    bootstrap: Option<Link>,
    /// By broker id.
    links: HashMap<i32, Link>,
    versions: BTreeMap<i16, (i16, i16)>,
    metadata: Option<Metadata>,
}

pub struct KafkaDriver {
    config: KafkaConfig,
    runtime: Handle,
    state: Arc<Mutex<State>>,
    /// The newest version of each API this may speak — the tests' way to
    /// talk to a new broker as to an old one; none in the app.
    ceilings: BTreeMap<Api, i16>,
}

/// What TLS failing means for a person.
fn tls_words(said: &str) -> String {
    let lower = said.to_lowercase();
    // An alert from the broker is about the certificate this side presented.
    if lower.contains("received fatal alert") {
        if lower.contains("certificaterequired") {
            return format!(
                "the broker asks for a client certificate: choose one in Edit Connection…. ({said})"
            );
        }
        if lower.contains("certificate") || lower.contains("unknownca") {
            return format!("the broker didn't accept the client certificate. ({said})");
        }
    }
    if lower.contains("certificate") || lower.contains("unknownissuer") {
        return format!(
            "its certificate isn't trusted here. Choose its CA bundle, or don't check the certificate. ({said})"
        );
    }
    if lower.contains("corrupt message") || lower.contains("content type") {
        return format!("it doesn't speak TLS on this port: turn TLS off. ({said})");
    }
    said.to_string()
}

/// A time as the grid shows it, in this computer's zone; `—` for none.
pub fn time(milliseconds: i64) -> String {
    if milliseconds < 0 {
        return "—".into();
    }
    match jiff::Timestamp::from_millisecond(milliseconds) {
        Ok(at) => at
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%Y-%m-%d %H:%M:%S%.3f")
            .to_string(),
        Err(_) => "—".into(),
    }
}

impl KafkaDriver {
    pub fn new(config: KafkaConfig, runtime: Handle) -> KafkaDriver {
        KafkaDriver { config, runtime, state: Arc::default(), ceilings: BTreeMap::new() }
    }

    /// Speaks at most these versions (the tests' old broker).
    pub fn with_ceilings(mut self, ceilings: BTreeMap<Api, i16>) -> KafkaDriver {
        self.ceilings = ceilings;
        self
    }

    fn session(&self) -> Session {
        Session { config: self.config.clone(), ceilings: self.ceilings.clone() }
    }

    fn with<T: Send + 'static>(
        &self,
        work: impl for<'s> FnOnce(
            &'s Session,
            &'s mut State,
        )
            -> Pin<Box<dyn Future<Output = Result<T, DatabaseError>> + Send + 's>>
        + Send
        + 'static,
    ) -> Answer<'static, T> {
        let (session, state) = (self.session(), self.state.clone());
        let running = self.runtime.spawn(async move {
            let mut state = state.lock().await;
            if state.bootstrap.is_none() {
                session.connect(&mut state).await?;
            }
            work(&session, &mut state).await
        });
        Box::pin(async move {
            running.await.unwrap_or_else(|_| {
                Err(DatabaseError::failed("The connection's task ended before it answered."))
            })
        })
    }
}

/// What every request needs besides the links.
struct Session {
    config: KafkaConfig,
    ceilings: BTreeMap<Api, i16>,
}

impl Session {
    async fn connect(&self, state: &mut State) -> Result<(), DatabaseError> {
        let mut failures = Vec::new();
        for (host, port) in self.config.seeds() {
            match self.open(state, &host, port).await {
                Ok(link) => {
                    state.bootstrap = Some(link);
                    match self.refresh(state).await {
                        Ok(_) => return Ok(()),
                        Err(error) => {
                            close_all(state).await;
                            failures.push(error.to_string());
                        }
                    }
                }
                Err(error) => {
                    let words = error.to_string();
                    // A password refused is refused by every broker: said at once.
                    if words.starts_with("Authentication failed") {
                        return Err(error);
                    }
                    failures.push(words);
                }
            }
        }
        Err(DatabaseError::failed(failures.join("\n")))
    }

    /// A socket to one broker, its versions read and signed in.
    async fn open(&self, state: &mut State, host: &str, port: u16) -> Result<Link, DatabaseError> {
        let address = format!("{host}:{port}");
        let tcp = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect((host, port)))
            .await
            .map_err(|_| {
                DatabaseError::failed(format!(
                    "Couldn't reach Kafka at {address} — no answer in 8 s"
                ))
            })?
            .map_err(|error| {
                DatabaseError::failed(format!("Couldn't reach Kafka at {address} — {error}"))
            })?;
        let _ = tcp.set_nodelay(true);
        let trust = match self.config.ssl_mode {
            SslMode::Disable | SslMode::Prefer => None,
            SslMode::Require => Some(Trust::Any { sni: false }),
            SslMode::VerifyFull if self.config.ca_file.trim().is_empty() => Some(Trust::System),
            SslMode::VerifyFull => Some(Trust::Bundle(self.config.ca_file.trim().to_string())),
        };
        let mut asked = None;
        let socket: Box<dyn Socket> = match trust {
            None => Box::new(tcp),
            Some(trust) => {
                // Read at each socket, as Swift's: a chain file changed is seen.
                let presented = match &self.config.client_identity {
                    Some(it) => it.read()?,
                    None => None,
                };
                let tls = overterm_database_tls::client_with(&trust, presented.as_ref()).map_err(
                    |error| DatabaseError::failed(format!("TLS couldn't be set up: {error}")),
                )?;
                let (tls, noted) = overterm_database_tls::noting_certificate_requests(&tls);
                asked = Some(noted);
                let name = self.config.server_name.clone().unwrap_or_else(|| host.to_string());
                let secured =
                    overterm_database_tls::connect(tcp, tls, &name).await.map_err(|error| {
                        let said = error.strip_prefix("TLS failed: ").unwrap_or(&error).to_string();
                        DatabaseError::failed(format!(
                            "TLS with {address} failed — {}",
                            tls_words(&said)
                        ))
                    })?;
                Box::new(secured)
            }
        };
        let mut link = Link {
            socket,
            buffer: Vec::new(),
            next: 1,
            address: address.clone(),
            session_ends: None,
            broken: false,
        };
        let versions = link.send(Api::ApiVersions, 0, &[], Duration::from_secs(10)).await;
        let versions = versions.and_then(|it| wire::api_versions(&it).map_err(failed));
        match versions {
            Ok(theirs) => {
                if state.versions.is_empty() {
                    state.versions = theirs;
                }
            }
            // The broker's TLS alert, already said.
            Err(error) if error.to_string().starts_with("TLS with ") => return Err(error),
            // It asked for a certificate, none was given, and it closed: its
            // alert lost (`noting_certificate_requests`), the refusal is that.
            Err(error)
                if error.to_string() == closed_words(&address)
                    && asked.as_ref().is_some_and(|it| it.is_set()) =>
            {
                return Err(DatabaseError::failed(format!(
                    "TLS with {address} failed — the broker asks for a client certificate: choose one in Edit Connection…. (It asked for one, and closed the connection when none was given.)"
                )));
            }
            Err(error) => {
                return Err(DatabaseError::failed(
                    if self.config.ssl_mode == SslMode::Disable
                        || self.config.ssl_mode == SslMode::Prefer
                    {
                        format!(
                            "{address} didn't answer as Kafka — if its listener wants TLS, turn TLS on. ({error})"
                        )
                    } else {
                        format!(
                            "{address} didn't answer as Kafka over TLS — it may not speak TLS on this port: try with TLS off. ({error})"
                        )
                    },
                ));
            }
        }
        self.authenticate(&state.versions, &mut link, host).await?;
        Ok(link)
    }

    async fn authenticate(
        &self,
        versions: &BTreeMap<i16, (i16, i16)>,
        link: &mut Link,
        host: &str,
    ) -> Result<(), DatabaseError> {
        let mechanism = self.config.mechanism();
        if mechanism.is_empty() {
            return Ok(());
        }
        let scram = match mechanism.as_str() {
            "PLAIN" => None,
            "SCRAM-SHA-256" => Some(Mechanism::Sha256),
            "SCRAM-SHA-512" => Some(Mechanism::Sha512),
            "OAUTHBEARER" | "GSSAPI" => None,
            other => {
                return Err(DatabaseError::failed(format!(
                    "Overterm signs in to Kafka with PLAIN, SCRAM-SHA-256, SCRAM-SHA-512, OAUTHBEARER or GSSAPI, not {other}."
                )));
            }
        };
        let password = self.config.password.as_ref().map(|it| it.as_str()).unwrap_or_default();
        if mechanism != "GSSAPI" && password.is_empty() {
            return Err(DatabaseError::failed(if mechanism == "OAUTHBEARER" {
                "Kafka signs in with OAUTHBEARER and the client secret, and none was given (authMechanismRequiresPassword).".to_string()
            } else {
                format!(
                    "Kafka signs {} in with {mechanism} and a password, and none was given (authMechanismRequiresPassword).",
                    self.config.user
                )
            }));
        }
        let ten = Duration::from_secs(10);
        let handshake = link
            .send(Api::SaslHandshake, 1, &wire::sasl_handshake_request(&mechanism), ten)
            .await?;
        let (code, offered) = wire::sasl_handshake(&handshake).map_err(failed)?;
        if code != 0 {
            return Err(DatabaseError::failed(format!(
                "Authentication failed: the broker doesn't take {mechanism} on this listener — it takes {}.",
                offered.join(", ")
            )));
        }
        let version = self.version(versions, Api::SaslAuthenticate, None)?;
        let wrong = match mechanism.as_str() {
            "OAUTHBEARER" => "the broker refused the token",
            "GSSAPI" => "the broker refused the Kerberos ticket",
            _ => "the user or the password is wrong",
        };
        let round = async |token: &[u8], link: &mut Link| -> Result<Vec<u8>, DatabaseError> {
            let body = wire::sasl_authenticate_request(token, version);
            let answer =
                link.send(Api::SaslAuthenticate, version, &body, Duration::from_secs(15)).await?;
            match wire::sasl_session(&answer, version) {
                Ok((said, lifetime)) => {
                    if lifetime > 0 {
                        let end = Instant::now() + Duration::from_millis(lifetime as u64);
                        link.session_ends = Some(link.session_ends.map_or(end, |it| it.min(end)));
                    }
                    Ok(said)
                }
                Err(failure) => {
                    let said = if failure.message.starts_with("Authentication failed") {
                        failure.message
                    } else {
                        format!("Authentication failed: {}", failure.message)
                    };
                    Err(DatabaseError::failed(format!("{said} — {wrong}.")))
                }
            }
        };
        if mechanism == "GSSAPI" {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                let mut kerberos = kerberos::Kerberos::start(
                    &self.config.kerberos_service,
                    host,
                    &self.config.user,
                )
                .await?;
                let mut input = None;
                loop {
                    let step = kerberos.step(input.take()).await?;
                    if step.done {
                        // The last token, if the mechanism had one, else an
                        // empty message: the broker answers with its offer.
                        let offer = round(&step.token, link).await?;
                        let reply = kerberos.answer(offer).await?;
                        round(&reply, link).await?;
                        return Ok(());
                    }
                    input = Some(round(&step.token, link).await?);
                }
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            {
                let _ = host;
                return Err(kerberos::unavailable());
            }
        }
        if mechanism == "OAUTHBEARER" {
            let Some(oauth) = self.config.oauth.clone() else {
                return Err(DatabaseError::failed(
                    "OAUTHBEARER needs the token URL Kafka's clients get their tokens from.",
                ));
            };
            let token = oauth.current().await?;
            let challenge = round(&oauth::initial_response(&token.value), link).await?;
            // A refusal comes as a challenge first (RFC 7628, 3.2.2): ^A ends
            // the exchange, and the broker's error follows.
            if !challenge.is_empty() {
                oauth.forget().await;
                let _ = round(&[1], link).await;
                return Err(DatabaseError::failed(format!(
                    "Authentication failed: {} — check the token URL, the client and the scope the broker wants.",
                    oauth::refusal(&challenge)
                )));
            }
            // Never longer than the token: the next link fetches anew.
            let end = Instant::now() + token.life;
            link.session_ends = Some(link.session_ends.map_or(end, |it| it.min(end)));
            return Ok(());
        }
        let Some(scram) = scram else {
            let mut token = Zeroizing::new(vec![0u8]);
            token.extend_from_slice(self.config.user.as_bytes());
            token.push(0);
            token.extend_from_slice(password.as_bytes());
            round(&token, link).await?;
            return Ok(());
        };
        // Kafka's ScramFormatter takes the password's UTF-8 as it is: no SASLprep.
        let mut raw = [0u8; 24];
        getrandom::fill(&mut raw)
            .map_err(|_| DatabaseError::failed("No random bytes for a nonce."))?;
        let nonce: String = raw.iter().map(|it| format!("{it:02x}")).collect();
        let exchange = Scram::raw(scram, &self.config.user, password, &nonce);
        let first = round(exchange.client_first().as_bytes(), link).await?;
        let (message, signature) = exchange
            .client_final(&String::from_utf8_lossy(&first))
            .map_err(|it| DatabaseError::failed(format!("Authentication failed: {it}")))?;
        let last = round(message.as_bytes(), link).await?;
        mongo::verify(&String::from_utf8_lossy(&last), &signature)
            .map_err(|it| DatabaseError::failed(format!("Authentication failed: {it}")))
    }

    fn version(
        &self,
        versions: &BTreeMap<i16, (i16, i16)>,
        api: Api,
        up_to: Option<i16>,
    ) -> Result<i16, DatabaseError> {
        let cap = [up_to, self.ceilings.get(&api).copied()].into_iter().flatten().min();
        wire::version(api, versions, cap).map_err(failed)
    }

    /// The link a request to `to` goes on, opened when it isn't: the
    /// bootstrap's when it is that broker, or when only the address given
    /// can be reached.
    async fn link(&self, state: &mut State, to: To) -> Result<To, DatabaseError> {
        if !state.bootstrap.as_ref().is_some_and(Link::is_active) {
            // A broker drops a connection idle for connections.max.idle.ms.
            close_all(state).await;
            self.connect(state).await?;
        }
        let To::Broker(id) = to else { return Ok(To::Bootstrap) };
        if self.config.one_address {
            return Ok(To::Bootstrap);
        }
        if state.links.get(&id).is_some_and(Link::is_active) {
            return Ok(to);
        }
        let Some(broker) =
            state.metadata.as_ref().and_then(|it| it.brokers.iter().find(|b| b.id == id)).cloned()
        else {
            return Err(DatabaseError::failed(format!(
                "Broker {id} isn't in the cluster's metadata."
            )));
        };
        let address = format!("{}:{}", broker.host, broker.port);
        if state.bootstrap.as_ref().is_some_and(|it| it.address == address) {
            return Ok(To::Bootstrap);
        }
        let port = u16::try_from(broker.port).unwrap_or(9092);
        match self.open(state, &broker.host, port).await {
            Ok(opened) => {
                state.links.insert(id, opened);
                Ok(to)
            }
            Err(error) => Err(DatabaseError::failed(format!(
                "{error}\n\nBroker {id} advertises {address}, which this Mac can't reach — the cluster's advertised.listeners name addresses for inside its network."
            ))),
        }
    }

    /// One request, at the newest version both speak (at most `up_to`): its
    /// answer's body and the version it was asked in.
    async fn call(
        &self,
        state: &mut State,
        api: Api,
        up_to: Option<i16>,
        body: impl FnOnce(i16) -> Vec<u8>,
        to: To,
    ) -> Result<(Vec<u8>, i16), DatabaseError> {
        let to = self.link(state, to).await?;
        let version = self.version(&state.versions, api, up_to)?;
        let link = match to {
            To::Bootstrap => state.bootstrap.as_mut(),
            To::Broker(id) => state.links.get_mut(&id),
        }
        .ok_or(DatabaseError::NotConnected)?;
        let answer = link.send(api, version, &body(version), Duration::from_secs(30)).await?;
        Ok((answer, version))
    }

    /// The cluster's brokers and topics, read again.
    async fn refresh(&self, state: &mut State) -> Result<Metadata, DatabaseError> {
        // Asked of the bootstrap as it is: `link` would connect again.
        let version = self.version(&state.versions, Api::Metadata, None)?;
        let link = state.bootstrap.as_mut().ok_or(DatabaseError::NotConnected)?;
        let body = link
            .send(
                Api::Metadata,
                version,
                &wire::metadata_request(version, None, false),
                Duration::from_secs(30),
            )
            .await?;
        let read = wire::metadata(&body, version).map_err(failed)?;
        state.metadata = Some(read.clone());
        Ok(read)
    }

    async fn topic(&self, state: &mut State, name: &str) -> Result<Topic, DatabaseError> {
        self.link(state, To::Bootstrap).await?;
        let metadata = self.refresh(state).await?;
        let topic =
            metadata.topics.into_iter().find(|it| it.name == name).ok_or_else(|| {
                DatabaseError::failed(format!("No topic “{name}” in this cluster."))
            })?;
        if topic.error != 0 {
            return Err(DatabaseError::failed(format!("“{name}”: {}.", wire::error(topic.error))));
        }
        Ok(topic)
    }

    /// The topic a PUBLISH writes to: made by the broker when it is missing
    /// and the cluster makes topics on first use, its partitions given a
    /// moment to have leaders.
    async fn topic_to_write(&self, state: &mut State, name: &str) -> Result<Topic, DatabaseError> {
        self.link(state, To::Bootstrap).await?;
        if let Some(known) = self
            .refresh(state)
            .await?
            .topics
            .into_iter()
            .find(|it| it.name == name && it.error == 0)
        {
            return Ok(known);
        }
        let asked = [name.to_string()];
        for attempt in 0..10u64 {
            let (body, version) = self
                .call(
                    state,
                    Api::Metadata,
                    None,
                    |v| wire::metadata_request(v, Some(&asked), true),
                    To::Bootstrap,
                )
                .await?;
            let read = wire::metadata(&body, version).map_err(failed)?;
            if let Some(made) = read.topics.into_iter().find(|it| it.name == name) {
                if made.error == 0
                    && !made.partitions.is_empty()
                    && made.partitions.iter().all(|p| p.leader >= 0)
                {
                    self.refresh(state).await?;
                    return Ok(made);
                }
                // Only "not yet" is waited out; anything else is the answer.
                if ![3, 5].contains(&made.error) {
                    return Err(DatabaseError::failed(format!(
                        "“{name}”: {}.",
                        wire::error(made.error)
                    )));
                }
            }
            tokio::time::sleep(Duration::from_millis(200 * (attempt + 1))).await;
        }
        Err(DatabaseError::failed(format!(
            "No topic “{name}” in this cluster, and it doesn't make topics on first use (auto.create.topics.enable) — create it first."
        )))
    }

    /// Partitions' offsets, asked of each leader: the next one's (`LATEST`)
    /// or the first kept (`EARLIEST`).
    async fn offsets(
        &self,
        state: &mut State,
        partitions: &BTreeMap<String, Vec<Partition>>,
        at: i64,
    ) -> Result<BTreeMap<String, BTreeMap<i32, i64>>, DatabaseError> {
        let mut by_leader: BTreeMap<i32, BTreeMap<String, Vec<(i32, i64)>>> = BTreeMap::new();
        for (topic, list) in partitions {
            for partition in list.iter().filter(|it| it.leader >= 0) {
                by_leader
                    .entry(partition.leader)
                    .or_default()
                    .entry(topic.clone())
                    .or_default()
                    .push((partition.index, at));
            }
        }
        let mut out: BTreeMap<String, BTreeMap<i32, i64>> = BTreeMap::new();
        for (leader, asks) in by_leader {
            let (body, version) = self
                .call(
                    state,
                    Api::ListOffsets,
                    None,
                    |v| wire::list_offsets_request(v, &asks),
                    To::Broker(leader),
                )
                .await?;
            for (topic, answers) in wire::list_offsets(&body, version).map_err(failed)? {
                for (index, answer) in answers {
                    if let Ok(offset) = answer {
                        out.entry(topic.clone()).or_default().insert(index, offset);
                    }
                }
            }
        }
        Ok(out)
    }

    async fn ends(
        &self,
        state: &mut State,
        partitions: &BTreeMap<String, Vec<Partition>>,
    ) -> Result<
        (BTreeMap<String, BTreeMap<i32, i64>>, BTreeMap<String, BTreeMap<i32, i64>>),
        DatabaseError,
    > {
        let latest = self.offsets(state, partitions, wire::LATEST).await?;
        let earliest = self.offsets(state, partitions, wire::EARLIEST).await?;
        Ok((earliest, latest))
    }

    async fn topics(&self, state: &mut State) -> Result<QueryResult, DatabaseError> {
        let listed = listed(self.refresh(state).await?);
        let partitions = listed.iter().map(|it| (it.name.clone(), it.partitions.clone())).collect();
        let (earliest, latest) = self.ends(state, &partitions).await?;
        let rows = listed
            .iter()
            .map(|topic| {
                let count: i64 = topic
                    .partitions
                    .iter()
                    .map(|p| {
                        let at = |map: &BTreeMap<String, BTreeMap<i32, i64>>| {
                            map.get(&topic.name)
                                .and_then(|it| it.get(&p.index))
                                .copied()
                                .unwrap_or(0)
                        };
                        (at(&latest) - at(&earliest)).max(0)
                    })
                    .sum();
                vec![
                    Some(topic.name.clone()),
                    Some(topic.partitions.len().to_string()),
                    Some(topic.partitions.first().map_or(0, |it| it.replicas.len()).to_string()),
                    Some(count.to_string()),
                    Some(topic.is_internal.to_string()),
                ]
            })
            .collect();
        Ok(table(
            &[
                ("topic", "string"),
                ("partitions", "int"),
                ("replication", "int"),
                ("messages", "int"),
                ("internal", "bool"),
            ],
            rows,
        ))
    }

    async fn describe(&self, state: &mut State, name: &str) -> Result<QueryResult, DatabaseError> {
        let topic = self.topic(state, name).await?;
        let asked = BTreeMap::from([(name.to_string(), topic.partitions.clone())]);
        let (earliest, latest) = self.ends(state, &asked).await?;
        let (earliest, latest) = (
            earliest.get(name).cloned().unwrap_or_default(),
            latest.get(name).cloned().unwrap_or_default(),
        );
        let joined = |ids: &[i32]| ids.iter().map(i32::to_string).collect::<Vec<_>>().join(", ");
        let rows = topic
            .partitions
            .iter()
            .map(|p| {
                let first = earliest.get(&p.index).copied();
                let next = latest.get(&p.index).copied();
                vec![
                    Some(p.index.to_string()),
                    Some(if p.leader >= 0 { p.leader.to_string() } else { "none".into() }),
                    Some(joined(&p.replicas)),
                    Some(joined(&p.in_sync)),
                    first.map(|it| it.to_string()),
                    next.map(|it| it.to_string()),
                    first.zip(next).map(|(f, n)| (n - f).max(0).to_string()),
                ]
            })
            .collect();
        Ok(table(
            &[
                ("partition", "int"),
                ("leader", "int"),
                ("replicas", "string"),
                ("in sync", "string"),
                ("earliest", "int"),
                ("latest", "int"),
                ("messages", "int"),
            ],
            rows,
        ))
    }

    /// The newest `count` messages of the topic (of one partition), or the
    /// first `count` from the beginning or an offset: fetched by offset from
    /// each leader, never as a group.
    async fn peek(
        &self,
        state: &mut State,
        name: &str,
        count: usize,
        partition: Option<i32>,
        from: &Start,
    ) -> Result<QueryResult, DatabaseError> {
        let topic = self.topic(state, name).await?;
        let mut partitions = topic.partitions.clone();
        if let Some(wanted) = partition {
            let Some(one) = partitions.iter().find(|it| it.index == wanted).cloned() else {
                return Err(DatabaseError::failed(format!(
                    "“{name}” has partitions 0–{}; there is no {wanted}.",
                    partitions.len().saturating_sub(1)
                )));
            };
            partitions = vec![one];
        }
        let asked = BTreeMap::from([(name.to_string(), partitions.clone())]);
        let (earliest, latest) = self.ends(state, &asked).await?;
        let (earliest, latest) = (
            earliest.get(name).cloned().unwrap_or_default(),
            latest.get(name).cloned().unwrap_or_default(),
        );
        let newest = matches!(from, Start::Newest);
        let order = |messages: &mut Vec<Message>| {
            if newest {
                messages.sort_by(|a, b| {
                    (b.timestamp, b.partition, b.offset).cmp(&(a.timestamp, a.partition, a.offset))
                });
            } else {
                messages.sort_by_key(|it| (it.partition, it.offset));
            }
        };
        let mut messages: Vec<Message> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for p in &partitions {
            let (Some(&end), Some(&first)) = (latest.get(&p.index), earliest.get(&p.index)) else {
                notes.push(format!("partition {}: its offsets couldn't be read — its leader may be moving; run it again.", p.index));
                continue;
            };
            if end <= first {
                continue;
            }
            let start = match from {
                Start::Newest => first.max(end - count as i64),
                Start::Beginning => first,
                Start::Offset(offset) => first.max((*offset).min(end)),
            };
            match self.fetch(state, &topic, p, start, end.min(start + count as i64), count).await {
                Ok(more) => {
                    // Kept to `count` across partitions as they come.
                    messages.extend(more);
                    if messages.len() > count {
                        order(&mut messages);
                        messages.truncate(count);
                    }
                }
                Err(error) => notes.push(format!("partition {}: {error}", p.index)),
            }
        }
        order(&mut messages);
        messages.truncate(count);
        let mut result = rows(&messages, self.config.registry.as_deref()).await;
        notes.extend(result.message.take());
        if !notes.is_empty() {
            if result.rows.is_empty() {
                return Err(DatabaseError::failed(notes.join("\n")));
            }
            result.message = Some(notes.join("\n"));
        }
        Ok(result)
    }

    /// A partition's messages from `start` until `end` (exclusive), at most
    /// `count`, a fetch at a time from its leader.
    async fn fetch(
        &self,
        state: &mut State,
        topic: &Topic,
        partition: &Partition,
        start: i64,
        end: i64,
        count: usize,
    ) -> Result<Vec<Message>, DatabaseError> {
        if partition.leader < 0 {
            return Err(DatabaseError::failed("it has no leader now"));
        }
        let mut offset = start;
        let mut out: Vec<Message> = Vec::new();
        let mut max_bytes: i32 = 1 << 20;
        let mut rounds = 0;
        while offset < end && out.len() < count && rounds < 64 {
            rounds += 1;
            // By name up to 12, by id from 13 — only when Metadata gave the id.
            let up_to = topic.id.is_none().then_some(wire::LAST_FETCH_BY_NAME);
            let asks = [(partition.index, offset)];
            let (body, version) = self
                .call(
                    state,
                    Api::Fetch,
                    up_to,
                    |v| {
                        wire::fetch_request(
                            v,
                            &topic.name,
                            topic.id.as_deref(),
                            &asks,
                            max_bytes,
                            500,
                        )
                    },
                    To::Broker(partition.leader),
                )
                .await?;
            let fetched = wire::fetch(&body, version).map_err(failed)?;
            let Some(answer) = fetched.into_iter().find(|it| it.partition == partition.index)
            else {
                break;
            };
            if answer.error != 0 {
                return Err(DatabaseError::failed(wire::error(answer.error)));
            }
            let (read, next) = wire::messages(
                &answer.records,
                offset,
                count - out.len(),
                &mut compression::inflate,
            )
            .map_err(failed)?;
            let Some(next) = next else {
                // Nothing whole: a batch bigger than what was asked for — ask
                // for more, up to 16 MB.
                if answer.records.is_empty() || max_bytes >= 16 << 20 {
                    break;
                }
                max_bytes *= 4;
                continue;
            };
            for mut message in read.into_iter().filter(|it| it.offset >= offset && it.offset < end)
            {
                message.partition = partition.index;
                out.push(message);
            }
            if next <= offset {
                break;
            }
            offset = next;
        }
        out.truncate(count);
        Ok(out)
    }

    /// One record, `acks=all`: PUBLISH's.
    async fn produce(
        &self,
        state: &mut State,
        name: &str,
        partition: Option<i32>,
        key: Option<&[u8]>,
        value: &[u8],
    ) -> Result<(i32, i64), DatabaseError> {
        let now = jiff::Timestamp::now().as_millisecond();
        let batch = wire::batch(key, Some(value), &[], now);
        let mut attempt = 0u64;
        loop {
            let topic = self.topic_to_write(state, name).await?;
            let index = match (partition, key) {
                (Some(wanted), _) => {
                    if !topic.partitions.iter().any(|it| it.index == wanted) {
                        return Err(DatabaseError::failed(format!(
                            "“{name}” has partitions 0–{}; there is no {wanted}.",
                            topic.partitions.len().saturating_sub(1)
                        )));
                    }
                    wanted
                }
                (None, Some(key)) => wire::partition(key, topic.partitions.len()),
                (None, None) => {
                    let mut pick = [0u8; 4];
                    let _ = getrandom::fill(&mut pick);
                    let at = u32::from_le_bytes(pick) as usize % topic.partitions.len().max(1);
                    topic.partitions.get(at).map_or(0, |it| it.index)
                }
            };
            let Some(target) =
                topic.partitions.iter().find(|it| it.index == index && it.leader >= 0)
            else {
                return Err(DatabaseError::failed(format!(
                    "Partition {index} of “{name}” has no leader now."
                )));
            };
            let up_to = topic.id.is_none().then_some(wire::LAST_PRODUCE_BY_NAME);
            let (body, version) = self
                .call(
                    state,
                    Api::Produce,
                    up_to,
                    |v| wire::produce_request(v, name, topic.id.as_deref(), index, &batch),
                    To::Broker(target.leader),
                )
                .await?;
            match wire::produce(&body, version) {
                Ok(offset) => return Ok((index, offset)),
                // A leader moving wrote nothing: asked again of the leader
                // Metadata names now, as a producer retries.
                Err(failure) if matches!(failure.code, Some(5 | 6)) && attempt < 5 => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * attempt)).await;
                }
                Err(failure) => return Err(failed(failure)),
            }
        }
    }

    /// Every consumer group: ListGroups asks each broker for the ones it coordinates.
    async fn group_list(&self, state: &mut State) -> Result<Vec<GroupListing>, DatabaseError> {
        self.link(state, To::Bootstrap).await?;
        let metadata = self.refresh(state).await?;
        let brokers: Vec<To> = if self.config.one_address {
            vec![To::Bootstrap]
        } else {
            metadata.brokers.iter().map(|it| To::Broker(it.id)).collect()
        };
        let mut seen: BTreeMap<String, GroupListing> = BTreeMap::new();
        for to in brokers {
            let (body, version) =
                self.call(state, Api::ListGroups, None, wire::list_groups_request, to).await?;
            for group in wire::list_groups(&body, version).map_err(failed)? {
                seen.insert(group.id.clone(), group);
            }
        }
        Ok(seen.into_values().collect())
    }

    async fn coordinator(&self, state: &mut State, group: &str) -> Result<To, DatabaseError> {
        let (body, version) = self
            .call(
                state,
                Api::FindCoordinator,
                None,
                |v| wire::find_coordinator_request(v, group),
                To::Bootstrap,
            )
            .await?;
        let broker = wire::find_coordinator(&body, version).map_err(failed)?;
        if self.config.one_address {
            return Ok(To::Bootstrap);
        }
        if let Some(metadata) = state.metadata.as_mut()
            && !metadata.brokers.iter().any(|it| it.id == broker.id)
        {
            metadata.brokers.push(broker.clone());
        }
        Ok(To::Broker(broker.id))
    }

    /// A group's committed offsets, by topic and partition.
    async fn committed(
        &self,
        state: &mut State,
        group: &str,
    ) -> Result<BTreeMap<String, BTreeMap<i32, i64>>, DatabaseError> {
        let to = self.coordinator(state, group).await?;
        let (body, version) = self
            .call(state, Api::OffsetFetch, None, |v| wire::offset_fetch_request(v, group), to)
            .await?;
        wire::offset_fetch(&body, version).map_err(failed)
    }

    async fn groups(&self, state: &mut State) -> Result<QueryResult, DatabaseError> {
        let mut rows = Vec::new();
        for listing in self.group_list(state).await? {
            // One the user may not describe, or a KIP-848 group the classic
            // API doesn't: a dash, not "0 members".
            let described = match self.coordinator(state, &listing.id).await {
                Ok(to) => {
                    let groups = [listing.id.clone()];
                    match self
                        .call(
                            state,
                            Api::DescribeGroups,
                            None,
                            |v| wire::describe_groups_request(v, &groups),
                            to,
                        )
                        .await
                    {
                        Ok((body, version)) => wire::describe_groups(&body, version)
                            .ok()
                            .and_then(|it| it.into_iter().next())
                            .filter(|it| it.error == 0),
                        Err(_) => None,
                    }
                }
                Err(_) => None,
            };
            let state_word = described.as_ref().map_or("—".to_string(), |it| {
                if it.state.is_empty() { "—".into() } else { it.state.clone() }
            });
            let protocol = if listing.protocol_type.is_empty() {
                described.as_ref().map(|it| it.protocol_type.clone()).unwrap_or_default()
            } else {
                listing.protocol_type.clone()
            };
            rows.push(vec![
                Some(listing.id.clone()),
                Some(state_word),
                Some(protocol),
                described.map(|it| it.members.len().to_string()),
            ]);
        }
        Ok(table(
            &[("group", "string"), ("state", "string"), ("protocol", "string"), ("members", "int")],
            rows,
        ))
    }

    /// Each partition the group has committed for: its offset and the end.
    async fn lag_rows(
        &self,
        state: &mut State,
        group: &str,
    ) -> Result<Vec<(String, i32, i64, Option<i64>)>, DatabaseError> {
        let committed = self.committed(state, group).await?;
        if committed.is_empty() {
            return Ok(Vec::new());
        }
        let metadata = match state.metadata.clone() {
            Some(known) => known,
            None => self.refresh(state).await?,
        };
        let partitions: BTreeMap<String, Vec<Partition>> = metadata
            .topics
            .iter()
            .filter(|it| committed.contains_key(&it.name))
            .map(|it| (it.name.clone(), it.partitions.clone()))
            .collect();
        let ends = self.offsets(state, &partitions, wire::LATEST).await?;
        let mut rows = Vec::new();
        for (topic, offsets) in committed {
            for (partition, offset) in offsets {
                let end = ends.get(&topic).and_then(|it| it.get(&partition)).copied();
                rows.push((topic.clone(), partition, offset, end));
            }
        }
        Ok(rows)
    }

    async fn lag(&self, state: &mut State, group: &str) -> Result<QueryResult, DatabaseError> {
        // A group nobody has made: said so — a cluster with none yet has no
        // coordinator to ask either.
        if !self.group_list(state).await?.iter().any(|it| it.id == group) {
            return Err(DatabaseError::failed(format!(
                "No consumer group “{group}” in this cluster."
            )));
        }
        let rows = self.lag_rows(state, group).await?;
        if rows.is_empty() {
            return Err(DatabaseError::failed(format!("“{group}” has committed no offsets.")));
        }
        let rows = rows
            .into_iter()
            .map(|(topic, partition, committed, end)| {
                vec![
                    Some(topic),
                    Some(partition.to_string()),
                    Some(committed.to_string()),
                    end.map(|it| it.to_string()),
                    end.map(|it| (it - committed).max(0).to_string()),
                ]
            })
            .collect();
        Ok(table(
            &[
                ("topic", "string"),
                ("partition", "int"),
                ("committed", "int"),
                ("end", "int"),
                ("lag", "int"),
            ],
            rows,
        ))
    }

    // MARK: Topics' admin (Swift's KafkaDriver: createTopic … alterTopic)

    /// The controller's link, where topics are made and deleted; the
    /// bootstrap's when the metadata names none.
    async fn controller(&self, state: &mut State) -> Result<To, DatabaseError> {
        self.link(state, To::Bootstrap).await?;
        let metadata = self.refresh(state).await?;
        let known = metadata.brokers.iter().any(|it| it.id == metadata.controller);
        Ok(if metadata.controller >= 0 && known {
            To::Broker(metadata.controller)
        } else {
            To::Bootstrap
        })
    }

    async fn create_topic(
        &self,
        state: &mut State,
        topic: &NewTopic,
    ) -> Result<QueryResult, DatabaseError> {
        let to = self.controller(state).await?;
        let (body, version) = self
            .call(
                state,
                Api::CreateTopics,
                None,
                |v| wire::create_topics_request(v, topic, false),
                to,
            )
            .await?;
        let (partitions, replication) = wire::create_topics(&body, version).map_err(failed)?;
        self.refresh(state).await?;
        let partitions = partitions.or((topic.partitions > 0).then_some(topic.partitions));
        let replication = replication.or((topic.replication > 0).then_some(topic.replication));
        let mut message = format!("Created topic {}", topic.name);
        if let Some(n) = partitions {
            message += &format!(": {n} partition{}", if n == 1 { "" } else { "s" });
        }
        if let Some(n) = replication {
            message += &format!(", replication {n}");
        }
        message.push('.');
        Ok(QueryResult { affected: Some(1), message: Some(message), ..QueryResult::default() })
    }

    async fn delete_topic(
        &self,
        state: &mut State,
        name: &str,
    ) -> Result<QueryResult, DatabaseError> {
        self.topic(state, name).await?;
        let to = self.controller(state).await?;
        let (body, version) = self
            .call(state, Api::DeleteTopics, None, |v| wire::delete_topics_request(v, name), to)
            .await?;
        wire::delete_topics(&body, version).map_err(failed)?;
        self.refresh(state).await?;
        Ok(QueryResult {
            affected: Some(1),
            message: Some(format!("Deleted topic {name}.")),
            ..QueryResult::default()
        })
    }

    /// A topic's configs: every one, its value (a sensitive one never
    /// shown), where it comes from, whether it can be changed.
    async fn configs(&self, state: &mut State, name: &str) -> Result<QueryResult, DatabaseError> {
        self.topic(state, name).await?;
        let (body, version) = self
            .call(
                state,
                Api::DescribeConfigs,
                None,
                |v| wire::describe_configs_request(v, name),
                To::Bootstrap,
            )
            .await?;
        let mut configs = wire::describe_configs(&body, version).map_err(failed)?;
        // Those set on the topic first, then the rest by name.
        configs.sort_by(|a, b| (!a.is_own(), &a.name).cmp(&(!b.is_own(), &b.name)));
        let rows = configs
            .iter()
            .map(|config| {
                vec![
                    Some(config.name.clone()),
                    if config.sensitive {
                        Some("(sensitive — not shown)".into())
                    } else {
                        config.value.clone()
                    },
                    Some(config.origin().into()),
                    Some(config.read_only.to_string()),
                ]
            })
            .collect();
        Ok(table(
            &[
                ("config", "string"),
                ("value", "string"),
                ("source", "string"),
                ("read-only", "bool"),
            ],
            rows,
        ))
    }

    async fn alter_topic(
        &self,
        state: &mut State,
        name: &str,
        changes: &[ConfigChange],
    ) -> Result<QueryResult, DatabaseError> {
        self.topic(state, name).await?;
        let (body, version) = self
            .call(
                state,
                Api::IncrementalAlterConfigs,
                None,
                |v| wire::incremental_alter_configs_request(v, name, changes, false),
                To::Bootstrap,
            )
            .await?;
        wire::incremental_alter_configs(&body, version).map_err(failed)?;
        let said: Vec<String> = changes
            .iter()
            .map(|change| match change {
                ConfigChange::Set(key, value) => format!("{key}={value}"),
                ConfigChange::Reset(key) => format!("{key} reset to what it inherits"),
            })
            .collect();
        Ok(QueryResult {
            affected: Some(changes.len() as u64),
            message: Some(format!("Changed {name}: {}.", said.join(", "))),
            ..QueryResult::default()
        })
    }

    // MARK: A group's offsets reset (Swift's KafkaDriver.resetOffsets)

    /// The group as its coordinator describes it; `None` when it can't.
    async fn describe_group(
        &self,
        state: &mut State,
        group: &str,
    ) -> Result<Option<wire::Group>, DatabaseError> {
        let to = self.coordinator(state, group).await?;
        let groups = [group.to_string()];
        let (body, version) = self
            .call(
                state,
                Api::DescribeGroups,
                None,
                |v| wire::describe_groups_request(v, &groups),
                to,
            )
            .await?;
        Ok(wire::describe_groups(&body, version).map_err(failed)?.into_iter().next())
    }

    /// Why the group's offsets can't be moved now; nothing when it is empty.
    /// DescribeGroups' state, or for a group the classic API doesn't describe
    /// (KIP-848's), ListGroups'.
    async fn require_empty(&self, state: &mut State, group: &str) -> Result<(), DatabaseError> {
        let Some(listing) = self.group_list(state).await?.into_iter().find(|it| it.id == group)
        else {
            return Err(DatabaseError::failed(format!(
                "No consumer group “{group}” in this cluster."
            )));
        };
        if let Ok(Some(described)) = self.describe_group(state, group).await
            && described.error == 0
            && !described.state.is_empty()
            && described.state != "Dead"
        {
            return match wire::reset_refusal(group, Some(&described.state), described.members.len())
            {
                Some(why) => Err(DatabaseError::failed(why)),
                None => Ok(()),
            };
        }
        match wire::reset_refusal(group, listing.state.as_deref(), 0) {
            Some(why) => Err(DatabaseError::failed(why)),
            None => Ok(()),
        }
    }

    /// What moves where, read from the group's commits and each partition's
    /// bounds — then, with EXECUTE, committed as an admin's OffsetCommit.
    /// Only while the group is empty, checked again just before the commit;
    /// refused on a read-only connection before this. Never a member of the
    /// group: the commit is generation -1's.
    async fn reset_offsets(
        &self,
        state: &mut State,
        group: &str,
        name: Option<&str>,
        to: &ResetTarget,
        execute: bool,
    ) -> Result<QueryResult, DatabaseError> {
        self.require_empty(state, group).await?;
        let metadata = self.refresh(state).await?;
        let current = self.committed(state, group).await?;
        let mut partitions: BTreeMap<String, Vec<Partition>> = BTreeMap::new();
        if let Some(name) = name {
            partitions.insert(name.to_string(), self.topic(state, name).await?.partitions);
        } else {
            if current.is_empty() {
                return Err(DatabaseError::failed(format!(
                    "“{group}” has committed no offsets — RESET OFFSETS {} TOPIC <topic> TO … names the topic to start it on.",
                    text::quoted(group)
                )));
            }
            for topic in &metadata.topics {
                if current.contains_key(&topic.name) && topic.error == 0 {
                    partitions.insert(topic.name.clone(), topic.partitions.clone());
                }
            }
        }
        let leaderless: Vec<String> = partitions
            .iter()
            .flat_map(|(topic, list)| {
                list.iter().filter(|p| p.leader < 0).map(move |p| format!("{topic}[{}]", p.index))
            })
            .collect();
        if !leaderless.is_empty() {
            return Err(DatabaseError::failed(format!(
                "No leader for {} — nothing is reset while a partition can't be read.",
                leaderless.join(", ")
            )));
        }
        let earliest = self.offsets(state, &partitions, wire::EARLIEST).await?;
        let latest = self.offsets(state, &partitions, wire::LATEST).await?;
        let found = match to {
            ResetTarget::Timestamp(ms) => self.offsets(state, &partitions, *ms).await?,
            _ => BTreeMap::new(),
        };
        let indexes: BTreeMap<String, Vec<i32>> = partitions
            .iter()
            .map(|(topic, list)| (topic.clone(), list.iter().map(|p| p.index).collect()))
            .collect();
        let moves = wire::reset_plan(&indexes, &current, &earliest, &latest, &found, to);
        let wanted: usize = indexes.values().map(Vec::len).sum();
        if moves.len() != wanted {
            return Err(DatabaseError::failed(format!(
                "Only {} of {wanted} partitions' offsets could be read — nothing is reset on a part of the group.",
                moves.len()
            )));
        }
        // Topics it committed for that are gone: said, not moved.
        let gone: Vec<&String> = if name.is_none() {
            current.keys().filter(|it| !partitions.contains_key(*it)).collect()
        } else {
            Vec::new()
        };
        let rows = moves
            .iter()
            .map(|it| {
                vec![
                    Some(it.topic.clone()),
                    Some(it.partition.to_string()),
                    it.current.map(|c| c.to_string()),
                    Some(it.new.to_string()),
                    it.current.map(|c| signed(it.new - c)),
                ]
            })
            .collect();
        let mut result = table(
            &[
                ("topic", "string"),
                ("partition", "int"),
                ("current", "int"),
                ("new", "int"),
                ("change", "int"),
            ],
            rows,
        );
        let place = match to {
            ResetTarget::Earliest => "the earliest".to_string(),
            ResetTarget::Latest => "the latest".into(),
            ResetTarget::Timestamp(ms) => format!("the first at or after {}", time(*ms)),
            ResetTarget::Offset(n) => format!("offset {n} (or the nearest each partition holds)"),
        };
        let gone_note = if gone.is_empty() {
            String::new()
        } else {
            let names: Vec<&str> = gone.iter().map(|it| it.as_str()).collect();
            format!(" Not moved: {}, no longer in the cluster.", names.join(", "))
        };
        if !execute {
            result.message = Some(format!(
                "What would move to {place} — nothing moved yet; EXECUTE moves it.{gone_note}"
            ));
            return Ok(result);
        }
        // Checked again just before: a consumer may have joined since.
        self.require_empty(state, group).await?;
        let mut commit: BTreeMap<String, BTreeMap<i32, i64>> = BTreeMap::new();
        for it in &moves {
            commit.entry(it.topic.clone()).or_default().insert(it.partition, it.new);
        }
        let coordinator = self.coordinator(state, group).await?;
        let (body, version) = self
            .call(
                state,
                Api::OffsetCommit,
                None,
                |v| wire::offset_commit_request(v, group, &commit),
                coordinator,
            )
            .await?;
        let refused = wire::offset_commit(&body, version).map_err(failed)?;
        if !refused.is_empty() {
            let which: Vec<String> = refused
                .iter()
                .map(|(topic, partition, code)| {
                    format!("{topic}[{partition}]: {}", wire::error(*code))
                })
                .collect();
            return Err(DatabaseError::failed(format!(
                "{} of {} partitions weren't moved — {}{}. LAG {} shows where it is now.",
                refused.len(),
                moves.len(),
                which[..which.len().min(5)].join("; "),
                if which.len() > 5 { "…" } else { "" },
                text::quoted(group)
            )));
        }
        result.affected = Some(moves.len() as u64);
        result.message = Some(format!(
            "Reset “{group}”: {} partition{} moved to {place}.{gone_note}",
            moves.len(),
            if moves.len() == 1 { "" } else { "s" }
        ));
        Ok(result)
    }

    async fn run(
        &self,
        state: &mut State,
        command: Command,
        limit: usize,
    ) -> Result<QueryResult, DatabaseError> {
        match command {
            Command::Topics => self.topics(state).await,
            Command::Describe(name) => self.describe(state, &name).await,
            Command::Peek { topic, count, partition, from } => {
                let count = usize::try_from(count).unwrap_or(1).min(limit.max(1));
                self.peek(state, &topic, count, partition, &from).await
            }
            Command::Publish { topic, partition, key, value } => {
                let (index, offset) = self
                    .produce(
                        state,
                        &topic,
                        partition,
                        key.as_deref().map(str::as_bytes),
                        value.as_bytes(),
                    )
                    .await?;
                Ok(QueryResult {
                    affected: Some(1),
                    message: Some(format!(
                        "Published to {topic}, partition {index}, offset {offset}."
                    )),
                    ..QueryResult::default()
                })
            }
            Command::Groups => self.groups(state).await,
            Command::Lag(group) => self.lag(state, &group).await,
            Command::Tail { topic, partition, from } => {
                self.tail_check(state, &topic, partition, from).await
            }
            Command::Configs(name) => self.configs(state, &name).await,
            Command::CreateTopic(topic) => self.create_topic(state, &topic).await,
            Command::AlterTopic(name, changes) => self.alter_topic(state, &name, &changes).await,
            Command::DeleteTopic(name) => self.delete_topic(state, &name).await,
            Command::ResetOffsets { group, topic, to, execute } => {
                self.reset_offsets(state, &group, topic.as_deref(), &to, execute).await
            }
        }
    }
}

async fn close_all(state: &mut State) {
    for (_, mut link) in state.links.drain() {
        let _ = link.socket.shutdown().await;
    }
    if let Some(mut link) = state.bootstrap.take() {
        let _ = link.socket.shutdown().await;
    }
}

/// Topics without an error, internal ones last.
fn listed(metadata: Metadata) -> Vec<Topic> {
    let mut topics: Vec<Topic> = metadata.topics.into_iter().filter(|it| it.error == 0).collect();
    topics.sort_by(|a, b| (a.is_internal, &a.name).cmp(&(b.is_internal, &b.name)));
    topics
}

/// A change as the grid shows it: `+3`, `-40`, `0`.
fn signed(n: i64) -> String {
    if n > 0 { format!("+{n}") } else { n.to_string() }
}

fn table(columns: &[(&str, &str)], rows: Vec<Vec<Option<String>>>) -> QueryResult {
    QueryResult {
        columns: columns.iter().map(|it| it.0.to_string()).collect(),
        types: columns.iter().map(|it| it.1.to_string()).collect(),
        rows,
        ..QueryResult::default()
    }
}

/// PEEK's grid: each message's row, its key and value read through the
/// registry when the connection has one (a `schema` column then says how
/// each was read; what couldn't be, said once in `message`), else as text
/// where they are, else as bytes (`console::kafka::text`).
pub async fn rows(messages: &[Message], registry: Option<&schema::Registry>) -> QueryResult {
    let decoded = match registry {
        Some(registry) => registry.values(messages).await,
        None => vec![schema::Values::default(); messages.len()],
    };
    let rows = messages
        .iter()
        .zip(&decoded)
        .map(|(m, read)| {
            let headers: Vec<String> = m
                .headers
                .iter()
                .map(|h| {
                    let value =
                        text::text(h.value.as_deref(), None, 200).unwrap_or_else(|| "null".into());
                    format!("{}={value}", h.key)
                })
                .collect();
            let mut row = vec![
                Some(m.partition.to_string()),
                Some(m.offset.to_string()),
                Some(time(m.timestamp)),
                read.key.clone().or_else(|| text::text(m.key.as_deref(), None, 50_000)),
                read.value
                    .clone()
                    .or_else(|| text::text(m.value.as_deref(), Some(m.value_size), 50_000)),
                (!headers.is_empty()).then(|| headers.join(", ")),
            ];
            if registry.is_some() {
                row.push(read.said.clone());
            }
            row
        })
        .collect();
    let mut columns = vec![
        ("partition", "int"),
        ("offset", "int"),
        ("timestamp", "timestamp"),
        ("key", "bytes"),
        ("value", "bytes"),
        ("headers", "string"),
    ];
    if registry.is_some() {
        columns.push(("schema", "string"));
    }
    let mut result = table(&columns, rows);
    let mut problems: Vec<String> = Vec::new();
    for problem in decoded.into_iter().filter_map(|it| it.problem) {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
    if !problems.is_empty() {
        result.message = Some(problems.join("\n"));
    }
    result
}

impl Driver for KafkaDriver {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        self.with(|_, _| Box::pin(async { Ok(()) }))
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let state = self.state.clone();
        let running = self.runtime.spawn(async move { close_all(&mut *state.lock().await).await });
        Box::pin(async move {
            let _ = running.await;
        })
    }

    fn execute<'a>(&'a self, statement: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let command = match text::parse(statement) {
            Ok(command) => command,
            Err(problem) => return Box::pin(async move { Err(DatabaseError::failed(problem.0)) }),
        };
        if self.config.read_only && command.writes() {
            let verb = command.verb().to_string();
            return Box::pin(async move { Err(DatabaseError::ReadOnly(verb)) });
        }
        self.with(move |session, state| {
            Box::pin(async move {
                let started = Instant::now();
                let mut result = session.run(state, command, limit).await?;
                if result.rows.len() > limit {
                    result.rows.truncate(limit);
                    result.truncated = true;
                }
                result.duration = started.elapsed();
                Ok(result)
            })
        })
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async { Ok(vec![TOPICS_SCHEMA.to_string(), GROUPS_SCHEMA.to_string()]) })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        let schema = schema.to_string();
        self.with(move |session, state| {
            Box::pin(async move {
                if schema == GROUPS_SCHEMA {
                    return Ok(session
                        .group_list(state)
                        .await?
                        .into_iter()
                        .map(|it| CatalogTable {
                            schema: schema.clone(),
                            detail: (!it.protocol_type.is_empty())
                                .then(|| it.protocol_type.clone()),
                            name: it.id,
                            is_view: false,
                        })
                        .collect());
                }
                session.link(state, To::Bootstrap).await?;
                Ok(listed(session.refresh(state).await?)
                    .into_iter()
                    .map(|topic| {
                        let count = topic.partitions.len();
                        let partitions =
                            format!("{count} partition{}", if count == 1 { "" } else { "s" });
                        CatalogTable {
                            schema: schema.clone(),
                            name: topic.name,
                            is_view: false,
                            detail: Some(if topic.is_internal {
                                format!("{partitions}, internal")
                            } else {
                                partitions
                            }),
                        }
                    })
                    .collect())
            })
        })
    }

    /// A topic's partitions with their offsets; a group's partitions with their lag.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        let schema = schema.to_string();
        self.with(move |session, state| {
            Box::pin(async move {
                let mut columns = Vec::new();
                if schema == GROUPS_SCHEMA {
                    let groups = session.group_list(state).await?;
                    // One group this user may not read leaves the others; none read is a failure.
                    let mut refused = None;
                    for group in groups.iter().take(200) {
                        match session.lag_rows(state, &group.id).await {
                            Ok(rows) => columns.extend(rows.into_iter().map(
                                |(topic, partition, committed, end)| CatalogColumn {
                                    table: group.id.clone(),
                                    name: format!("{topic}/{partition}"),
                                    kind: end.map_or(format!("at {committed}"), |it| {
                                        format!("lag {}", (it - committed).max(0))
                                    }),
                                    nullable: true,
                                },
                            )),
                            Err(error) => refused = Some(error),
                        }
                    }
                    return match refused {
                        Some(error) if columns.is_empty() => Err(error),
                        _ => Ok(columns),
                    };
                }
                session.link(state, To::Bootstrap).await?;
                let listed = listed(session.refresh(state).await?);
                let partitions =
                    listed.iter().map(|it| (it.name.clone(), it.partitions.clone())).collect();
                let (earliest, latest) = session.ends(state, &partitions).await?;
                for topic in &listed {
                    for p in &topic.partitions {
                        let at = |map: &BTreeMap<String, BTreeMap<i32, i64>>| {
                            map.get(&topic.name)
                                .and_then(|it| it.get(&p.index))
                                .map_or("?".to_string(), i64::to_string)
                        };
                        columns.push(CatalogColumn {
                            table: topic.name.clone(),
                            name: format!("partition {}", p.index),
                            kind: format!(
                                "{}–{} · leader {}",
                                at(&earliest),
                                at(&latest),
                                p.leader
                            ),
                            nullable: true,
                        });
                    }
                }
                Ok(columns)
            })
        })
    }
}

/// What a cluster's metadata says of its health (Swift's `KafkaOps.Health`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub topics: usize,
    pub internal_topics: usize,
    pub partitions: usize,
    pub under_replicated: usize,
    pub leaderless: usize,
}

pub fn health(metadata: &Metadata) -> Health {
    let mut health = Health::default();
    for topic in metadata.topics.iter().filter(|it| it.error == 0) {
        if topic.is_internal {
            health.internal_topics += 1;
        } else {
            health.topics += 1;
        }
        for partition in &topic.partitions {
            health.partitions += 1;
            if partition.in_sync.len() < partition.replicas.len() {
                health.under_replicated += 1;
            }
            if partition.leader < 0 {
                health.leaderless += 1;
            }
        }
    }
    health
}

/// The page's overview from Metadata and the groups listed — `None`, not
/// listed (Swift's `KafkaDriver.overview`).
pub fn overview(metadata: &Metadata, groups: Option<usize>, one_address: bool) -> ServerOverview {
    let health = health(metadata);
    let facts = vec![
        ServerFact::new(
            "Cluster",
            metadata.cluster_id.clone().unwrap_or_else(|| "—".into()),
            Some("its id".into()),
        ),
        ServerFact::new(
            "Brokers",
            metadata.brokers.len().to_string(),
            (metadata.controller >= 0).then(|| format!("controller {}", metadata.controller)),
        ),
        ServerFact::new(
            "Topics",
            health.topics.to_string(),
            (health.internal_topics > 0)
                .then(|| format!("and {} internal", health.internal_topics)),
        ),
        ServerFact::new("Partitions", health.partitions.to_string(), None),
        ServerFact::new(
            "Under-replicated",
            health.under_replicated.to_string(),
            Some(if health.under_replicated > 0 {
                "fewer in sync than replicas".into()
            } else {
                "every replica in sync".into()
            }),
        ),
        ServerFact::new(
            "Offline",
            health.leaderless.to_string(),
            Some(if health.leaderless > 0 {
                "partitions without a leader".into()
            } else {
                "every partition led".into()
            }),
        ),
        ServerFact::new(
            "Consumer groups",
            groups.map_or_else(|| "—".into(), |it| it.to_string()),
            groups.is_none().then(|| "not listed — no permission?".into()),
        ),
    ];
    let mut notes = Vec::new();
    if one_address {
        notes.push("Through an SSH tunnel: every request goes to the one broker given.".into());
    }
    let mut brokers: Vec<&wire::Broker> = metadata.brokers.iter().collect();
    brokers.sort_by_key(|it| it.id);
    for broker in brokers {
        let rack = broker.rack.as_ref().map(|it| format!(", rack {it}")).unwrap_or_default();
        notes.push(format!("Broker {}: {}:{}{rack}", broker.id, broker.host, broker.port));
    }
    ServerOverview { facts, notes, measures: Vec::new() }
}

/// A cluster's page: the overview alone — from Metadata and ListGroups;
/// nothing a broker doesn't say over the protocol (no JMX).
impl Monitoring for KafkaDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        self.with(|session, state| {
            Box::pin(async move {
                session.link(state, To::Bootstrap).await?;
                let metadata = session.refresh(state).await?;
                let groups = session.group_list(state).await.ok().map(|it| it.len());
                Ok(overview(&metadata, groups, session.config.one_address))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_clusters_health_and_its_page() {
        use overterm_database::kafka_wire::Broker;
        let partition = |leader, replicas: &[i32], in_sync: &[i32]| Partition {
            index: 0,
            error: 0,
            leader,
            replicas: replicas.to_vec(),
            in_sync: in_sync.to_vec(),
            offline: vec![],
        };
        let topic = |name: &str, internal, partitions| Topic {
            name: name.into(),
            error: 0,
            is_internal: internal,
            partitions,
            id: None,
        };
        let metadata = Metadata {
            brokers: vec![
                Broker { id: 2, host: "b".into(), port: 9092, rack: None },
                Broker { id: 1, host: "a".into(), port: 9092, rack: Some("eu-1a".into()) },
            ],
            cluster_id: Some("abc".into()),
            controller: -1,
            topics: vec![
                topic(
                    "orders",
                    false,
                    vec![partition(1, &[1, 2], &[1]), partition(-1, &[1], &[1])],
                ),
                topic("__consumer_offsets", true, vec![partition(2, &[2], &[2])]),
                Topic { error: 3, ..topic("broken", false, vec![partition(1, &[1], &[1])]) },
            ],
        };
        assert_eq!(
            health(&metadata),
            Health {
                topics: 1,
                internal_topics: 1,
                partitions: 3,
                under_replicated: 1,
                leaderless: 1
            }
        );
        let page = overview(&metadata, None, true);
        let said: Vec<(&str, &str, Option<&str>)> = page
            .facts
            .iter()
            .map(|it| (it.title.as_str(), it.value.as_str(), it.detail.as_deref()))
            .collect();
        assert_eq!(
            said,
            [
                ("Cluster", "abc", Some("its id")),
                ("Brokers", "2", None),
                ("Topics", "1", Some("and 1 internal")),
                ("Partitions", "3", None),
                ("Under-replicated", "1", Some("fewer in sync than replicas")),
                ("Offline", "1", Some("partitions without a leader")),
                ("Consumer groups", "—", Some("not listed — no permission?")),
            ]
        );
        assert_eq!(
            page.notes,
            [
                "Through an SSH tunnel: every request goes to the one broker given.",
                "Broker 1: a:9092, rack eu-1a",
                "Broker 2: b:9092",
            ]
        );
    }

    use super::*;

    #[test]
    fn seeds_take_their_own_ports() {
        let config = KafkaConfig {
            host: "a:9093, b ,".into(),
            port: None,
            user: String::new(),
            password: None,
            kerberos_service: String::new(),
            mechanism: String::new(),
            ssl_mode: SslMode::Disable,
            ca_file: String::new(),
            server_name: None,
            read_only: false,
            one_address: false,
            oauth: None,
            client_identity: None,
            registry: None,
        };
        assert_eq!(config.seeds(), [("a".to_string(), 9093), ("b".into(), 9092)]);
        assert_eq!(
            KafkaConfig { host: String::new(), ..config }.seeds(),
            [("127.0.0.1".to_string(), 9092)]
        );
        assert_eq!(time(-1), "—");
    }
}
