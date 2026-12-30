//! The engine: its address, the API version both sides speak, and the calls
//! — JSON in, JSON out, streams for what goes on — over `overterm-net`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use overterm_net::{Address as NetAddress, Cancel, Method, Net, Request, Response, Transport};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::endpoint::{Address, Endpoint};
use crate::frames::{LineSplitter, LogChunk, LogDemuxer};
use crate::models::{
    ContainerSummary, DiskUsage, EngineInfo, Event, ImageSummary, NetworkSummary, PruneReport,
    VolumeList, VolumeSummary,
};
use crate::platform::Platform;
use crate::ssh::Forwards;
use crate::stats::StatsSample;

/// The engine's error status and its message, or (status 0) an engine that
/// couldn't be reached or a write it refused before sending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockerError {
    pub status: u16,
    pub message: String,
}

impl DockerError {
    pub fn new(status: u16, message: impl Into<String>) -> DockerError {
        DockerError { status, message: message.into() }
    }

    /// A volume a helper was to mount, gone (Swift's `volumeGone`).
    pub fn volume_gone(name: &str) -> DockerError {
        DockerError::new(410, format!("The volume {name} is gone."))
    }
}

impl fmt::Display for DockerError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}

impl std::error::Error for DockerError {}

impl From<overterm_net::Error> for DockerError {
    fn from(error: overterm_net::Error) -> DockerError {
        DockerError::new(0, error.to_string())
    }
}

/// What Overterm is written against; the engine's own, if older, wins.
pub const CLIENT_VERSION: &str = "1.47";
/// Where a container first says what it runs.
pub const MANIFEST_VERSION: &str = "1.48";

/// `1.44` vs `1.47`: the lower, by its numbers.
pub fn older<'a>(a: &'a str, b: &'a str) -> &'a str {
    let numbers = |text: &str| -> Vec<i64> {
        text.split('.').filter(|it| !it.is_empty()).filter_map(swift_int).collect()
    };
    if numbers(a) < numbers(b) { a } else { b }
}

fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// What URLComponents leaves as it is in a path.
fn path_keeps(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte)
}

/// What URLComponents leaves as it is in a query item's name or value.
fn query_keeps(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~!$'()*+,;:@/?".contains(&byte)
}

fn escaped(text: &str, keeps: fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if keeps(byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A call's path: the version, the path escaped, the query by name. `+`
/// becomes `%2B` (the engine reads a plus as a space) and `;` `%3B` (Go
/// refuses a query with one).
pub fn versioned_path(version: &str, path: &str, query: &BTreeMap<String, String>) -> String {
    let mut out = escaped(&format!("/v{version}{path}"), path_keeps);
    if !query.is_empty() {
        let items: Vec<String> = query
            .iter()
            .map(|(name, value)| {
                format!("{}={}", escaped(name, query_keeps), escaped(value, query_keeps))
            })
            .collect();
        out.push('?');
        out.push_str(&items.join("&").replace('+', "%2B").replace(';', "%3B"));
    }
    out
}

/// What a container's verbs ask of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    Pause,
    Unpause,
    Kill,
}

impl ContainerAction {
    pub fn word(self) -> &'static str {
        match self {
            ContainerAction::Start => "start",
            ContainerAction::Stop => "stop",
            ContainerAction::Restart => "restart",
            ContainerAction::Pause => "pause",
            ContainerAction::Unpause => "unpause",
            ContainerAction::Kill => "kill",
        }
    }

    /// The verb a word names: `stop` → Stop.
    pub fn from_word(word: &str) -> Option<ContainerAction> {
        [
            ContainerAction::Start,
            ContainerAction::Stop,
            ContainerAction::Restart,
            ContainerAction::Pause,
            ContainerAction::Unpause,
            ContainerAction::Kill,
        ]
        .into_iter()
        .find(|it| it.word() == word)
    }
}

/// What a prune removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prunable {
    Containers,
    Images,
    Volumes,
    Networks,
    BuildCache,
}

#[derive(Default)]
struct State {
    /// The version `ping` settled on, and the engine's own.
    negotiated: Option<(String, String)>,
    /// Why this engine takes no write from Overterm.
    write_refusal: Option<String>,
}

/// One engine, reached over its socket (or TCP). Cheap to clone; every clone
/// shares what `ping` negotiated.
#[derive(Clone)]
pub struct Engine {
    endpoint: Endpoint,
    transport: Transport,
    state: Arc<Mutex<State>>,
}

fn query(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
}

impl Engine {
    /// The engine at `endpoint`. A remote one over ssh is reached by
    /// [`Engine::reaching`]; Windows' pipe by a transport the caller makes
    /// ([`Engine::with_transport`]); here they fail as unreachable.
    pub fn new(net: &Net, endpoint: Endpoint) -> Engine {
        let address = Engine::address(&endpoint, None);
        Engine::with_transport(endpoint, net.transport(address, "docker"))
    }

    /// The engine at `endpoint`, a remote one over ssh too: its socket is the
    /// local end of `forwards`' forward to the host, opened at the first
    /// connection and again when its ssh has gone.
    pub fn reaching(net: &Net, endpoint: Endpoint, forwards: &Arc<Forwards>) -> Engine {
        let address = Engine::address(&endpoint, Some(forwards));
        Engine::with_transport(endpoint, net.transport(address, "docker"))
    }

    fn address(endpoint: &Endpoint, forwards: Option<&Arc<Forwards>>) -> NetAddress {
        match &endpoint.address {
            Address::Unix(path) => NetAddress::Unix(PathBuf::from(path)),
            Address::Tcp { host, port } => {
                NetAddress::Tcp { host: host.clone(), port: u16::try_from(*port).unwrap_or(2375) }
            }
            Address::Ssh(target) if let Some(forwards) = forwards => {
                let (target, forwards) = (target.clone(), forwards.clone());
                NetAddress::Found(Arc::new(move || {
                    forwards.socket(&target).map_err(|error| std::io::Error::other(error.message))
                }))
            }
            Address::Pipe(path) => NetAddress::Pipe(path.clone()),
            Address::Ssh(_) | Address::Unsupported(_) => {
                let host = endpoint.host();
                NetAddress::Found(Arc::new(move || {
                    Err(std::io::Error::other(format!(
                        "{host} isn't an address Overterm reaches yet."
                    )))
                }))
            }
        }
    }

    pub fn with_transport(endpoint: Endpoint, transport: Transport) -> Engine {
        Engine { endpoint, transport, state: Arc::default() }
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Whether `other` is this engine, a clone of it — not another made for
    /// the same endpoint (Swift's `===`).
    pub fn same(&self, other: &Engine) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Why this engine takes no write (`docker.engines`' `writable: false`),
    /// None when it does: every method but GET and HEAD is refused before it
    /// is sent.
    pub fn set_write_refusal(&self, why: Option<String>) {
        self.state().write_refusal = why;
    }

    fn check_write(&self, method: &Method, reading: bool) -> Result<(), DockerError> {
        if *method == Method::GET || *method == Method::HEAD || reading {
            return Ok(());
        }
        match &self.state().write_refusal {
            Some(why) => Err(DockerError::new(0, why.clone())),
            None => Ok(()),
        }
    }

    /// The version every call speaks.
    pub fn version(&self) -> String {
        self.state()
            .negotiated
            .as_ref()
            .map_or_else(|| CLIENT_VERSION.to_owned(), |it| it.0.clone())
    }

    /// A call's version when it wants a later one and the engine speaks it.
    pub fn version_wanting(&self, wanted: &str) -> String {
        match &self.state().negotiated {
            Some((_, server)) => older(server, wanted).to_owned(),
            None => CLIENT_VERSION.to_owned(),
        }
    }

    /// Answers when the engine does; its API version, then used for every
    /// call.
    pub async fn ping(&self) -> Result<String, DockerError> {
        let response = self.transport.send(Request::get("/_ping"), &Cancel::new()).await?;
        if response.status != 200 {
            return Err(DockerError::new(response.status, response.error_message()));
        }
        let server = response.header("API-Version").unwrap_or(CLIENT_VERSION).to_owned();
        let version = older(&server, CLIENT_VERSION).to_owned();
        self.state().negotiated = Some((version.clone(), server));
        Ok(version)
    }

    /// The raw answer, after its status was checked.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        query: &BTreeMap<String, String>,
        body: Option<Vec<u8>>,
        version: Option<String>,
    ) -> Result<Response, DockerError> {
        self.send_as(method, path, query, body, version, false).await
    }

    /// `send`, `reading` for a call that changes nothing of the person's —
    /// Overterm's own helpers, made to read and removed after — which a
    /// read-only engine takes too.
    async fn send_as(
        &self,
        method: Method,
        path: &str,
        query: &BTreeMap<String, String>,
        body: Option<Vec<u8>>,
        version: Option<String>,
        reading: bool,
    ) -> Result<Response, DockerError> {
        self.check_write(&method, reading)?;
        let version = version.unwrap_or_else(|| self.version());
        let mut request = Request::new(method, versioned_path(&version, path, query));
        if let Some(body) = body {
            request = request.header("Content-Type", "application/json").body(body);
        }
        let response = self.transport.send(request, &Cancel::new()).await?;
        if !(200..300).contains(&response.status) && response.status != 304 {
            return Err(DockerError::new(response.status, response.error_message()));
        }
        Ok(response)
    }

    /// A JSON body sent, `reading` for a call that changes nothing of the
    /// person's (a listing's exec), which a read-only engine takes too.
    pub(crate) async fn send_reading(
        &self,
        method: Method,
        path: &str,
        body: String,
        reading: bool,
    ) -> Result<Response, DockerError> {
        self.send_as(method, path, &BTreeMap::new(), Some(body.into_bytes()), None, reading).await
    }

    /// Whether a write may go now, for one sent past `send`.
    pub(crate) fn check_write_now(&self) -> Result<(), DockerError> {
        self.check_write(&Method::PUT, false)
    }

    pub(crate) fn transport(&self) -> &Transport {
        &self.transport
    }

    /// A call whose answer is JSON.
    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &BTreeMap<String, String>,
        version: Option<String>,
    ) -> Result<T, DockerError> {
        let response = self.send(Method::GET, path, query, None, version).await?;
        serde_json::from_slice(&response.body).map_err(|error| {
            DockerError::new(
                response.status,
                format!("Docker's answer to {path} didn't read: {error}"),
            )
        })
    }

    /// A GET's answer as it comes, after its status was checked.
    pub async fn stream(
        &self,
        path: &str,
        query: &BTreeMap<String, String>,
        cancel: &Cancel,
    ) -> Result<overterm_net::Stream, DockerError> {
        let request = Request::get(versioned_path(&self.version(), path, query));
        let stream = self.transport.stream(request, cancel).await?;
        if !(200..300).contains(&stream.status) {
            let mut body = Vec::new();
            let mut stream = stream;
            while let Some(Ok(chunk)) = stream.next().await {
                body.extend_from_slice(&chunk);
                if body.len() > 64 << 10 {
                    break;
                }
            }
            let response =
                Response { status: stream.status, headers: stream.headers.clone(), body };
            return Err(DockerError::new(response.status, response.error_message()));
        }
        Ok(stream)
    }

    pub async fn info(&self) -> Result<EngineInfo, DockerError> {
        self.get("/info", &BTreeMap::new(), None).await
    }

    /// Every container, stopped ones too unless `all` is false; at 1.48
    /// where the engine speaks it, each says the platform it runs.
    pub async fn containers(&self, all: bool) -> Result<Vec<ContainerSummary>, DockerError> {
        let query = if all { query(&[("all", "1")]) } else { BTreeMap::new() };
        self.get("/containers/json", &query, Some(self.version_wanting(MANIFEST_VERSION))).await
    }

    /// Inspect's answer as JSON: what the detail reads.
    pub async fn container(&self, id: &str) -> Result<Value, DockerError> {
        self.get(
            &format!("/containers/{id}/json"),
            &BTreeMap::new(),
            Some(self.version_wanting(MANIFEST_VERSION)),
        )
        .await
    }

    /// Inspect as the engine wrote it, indented, for the Inspect tab.
    pub async fn container_json(&self, id: &str) -> Result<String, DockerError> {
        let response = self
            .send(Method::GET, &format!("/containers/{id}/json"), &BTreeMap::new(), None, None)
            .await?;
        pretty_json(&response.body)
    }

    pub async fn perform(&self, action: ContainerAction, id: &str) -> Result<(), DockerError> {
        // A stop waits for the process; ten seconds, as the CLI.
        let query = if matches!(action, ContainerAction::Stop | ContainerAction::Restart) {
            query(&[("t", "10")])
        } else {
            BTreeMap::new()
        };
        self.send(Method::POST, &format!("/containers/{id}/{}", action.word()), &query, None, None)
            .await?;
        Ok(())
    }

    pub async fn remove_container(
        &self,
        id: &str,
        force: bool,
        volumes: bool,
    ) -> Result<(), DockerError> {
        let query = query(&[
            ("force", if force { "1" } else { "0" }),
            ("v", if volumes { "1" } else { "0" }),
        ]);
        self.send(Method::DELETE, &format!("/containers/{id}"), &query, None, None).await?;
        Ok(())
    }

    /// Its inspect, typed as far as Overterm reads it.
    pub async fn container_detail(
        &self,
        id: &str,
    ) -> Result<crate::detail::ContainerDetail, DockerError> {
        self.get(&format!("/containers/{id}/json"), &BTreeMap::new(), None).await
    }

    /// The env an image sets itself.
    pub async fn image_env(&self, name: &str) -> Result<Vec<String>, DockerError> {
        let image: Value =
            self.get(&format!("/images/{name}/json"), &BTreeMap::new(), None).await?;
        let env = image["Config"]["Env"].as_array().cloned().unwrap_or_default();
        Ok(env.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect())
    }

    /// `docker commit`: the container's files as an image, named when
    /// `name` is given (`repository`, `tag`), `changes` put over its config.
    /// Its id back.
    pub async fn commit(
        &self,
        id: &str,
        name: Option<(&str, &str)>,
        comment: &str,
        changes: &[String],
    ) -> Result<String, DockerError> {
        let mut query = query(&[("container", id)]);
        if let Some((repository, tag)) = name {
            query.insert("repo".to_owned(), repository.to_owned());
            query.insert("tag".to_owned(), tag.to_owned());
        }
        if !comment.is_empty() {
            query.insert("comment".to_owned(), comment.to_owned());
        }
        if !changes.is_empty() {
            query.insert("changes".to_owned(), changes.join("\n"));
        }
        let response = self.send(Method::POST, "/commit", &query, None, None).await?;
        let answer: Value = serde_json::from_slice(&response.body).unwrap_or_default();
        answer["Id"].as_str().map(str::to_owned).ok_or_else(|| {
            DockerError::new(response.status, "Docker's answer to a commit didn't read.")
        })
    }

    /// A commit whose image keeps nothing `changes` take out. The classic
    /// image store writes the container's own config into the image too
    /// (secrets, Compose's labels), so the container is committed untagged
    /// with the changes; a container made from that (never started) is
    /// committed under the name, its own config the changed one; and it is
    /// removed. Swift's `commitAnew`.
    pub async fn commit_anew(
        &self,
        id: &str,
        helper: &str,
        name: (&str, &str),
        comment: &str,
        changes: &[String],
    ) -> Result<String, DockerError> {
        let first = self.commit(id, None, "", changes).await?;
        let body = serde_json::json!({"Image": first}).to_string().into_bytes();
        let made = self
            .send(Method::POST, "/containers/create", &query(&[("name", helper)]), Some(body), None)
            .await
            .and_then(|it| {
                let made: Value = serde_json::from_slice(&it.body).unwrap_or_default();
                made["Id"].as_str().map(str::to_owned).ok_or_else(|| {
                    DockerError::new(it.status, "Docker's answer to a create didn't read.")
                })
            });
        let made = match made {
            Ok(made) => made,
            Err(error) => {
                let _ = self.remove_image(&first, false).await;
                return Err(error);
            }
        };
        let image = self.commit(&made, Some(name), comment, &[]).await;
        let _ = self.remove_container(&made, true, true).await;
        if image.is_err() {
            let _ = self.remove_image(&first, false).await;
        }
        image
    }

    /// `docker update`: only what changed; the engine's warnings back.
    pub async fn update_container(
        &self,
        id: &str,
        change: &crate::settings::ContainerUpdate,
    ) -> Result<Vec<String>, DockerError> {
        let body = serde_json::to_vec(change).map_err(|it| DockerError::new(0, it.to_string()))?;
        let path = format!("/containers/{id}/update");
        let response = self.send(Method::POST, &path, &BTreeMap::new(), Some(body), None).await?;
        let answer: Value = serde_json::from_slice(&response.body).unwrap_or_default();
        let warnings = answer["Warnings"].as_array().cloned().unwrap_or_default();
        Ok(warnings.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect())
    }

    pub async fn rename_container(&self, id: &str, name: &str) -> Result<(), DockerError> {
        self.send(
            Method::POST,
            &format!("/containers/{id}/rename"),
            &query(&[("name", name)]),
            None,
            None,
        )
        .await?;
        Ok(())
    }

    /// The last `tail` lines, then (`follow`) what comes; demultiplexed when
    /// the container has no TTY.
    pub async fn logs(
        &self,
        id: &str,
        options: &LogOptions,
        cancel: &Cancel,
    ) -> Result<LogStream, DockerError> {
        let mut query = query(&[
            ("stdout", "1"),
            ("stderr", "1"),
            ("timestamps", if options.timestamps { "1" } else { "0" }),
            ("follow", if options.follow { "1" } else { "0" }),
        ]);
        query.insert("tail".to_owned(), options.tail.to_string());
        if let Some(since) = options.since {
            query.insert("since".to_owned(), since.to_string());
        }
        if let Some(until) = &options.until {
            query.insert("until".to_owned(), until.clone());
        }
        let stream = self.stream(&format!("/containers/{id}/logs"), &query, cancel).await?;
        Ok(LogStream { stream, demuxer: LogDemuxer::new(!options.tty), ended: false })
    }

    /// A sample a second, while read.
    pub async fn stats(
        &self,
        id: &str,
        cancel: &Cancel,
    ) -> Result<JsonLines<StatsSample>, DockerError> {
        let stream = self
            .stream(&format!("/containers/{id}/stats"), &query(&[("stream", "1")]), cancel)
            .await?;
        Ok(JsonLines::new(stream))
    }

    /// One sample, taken as it is asked (`one-shot`): no `precpu_stats`.
    pub async fn one_shot_stats(&self, id: &str) -> Result<StatsSample, DockerError> {
        self.get(
            &format!("/containers/{id}/stats"),
            &query(&[("one-shot", "true"), ("stream", "false")]),
            None,
        )
        .await
    }

    /// The same, given up when `cancel` is: its connection closed, so a read
    /// that hangs (a shim that stopped answering) doesn't hold a thread. A
    /// read, which a read-only engine takes too.
    pub async fn one_shot_stats_until(
        &self,
        id: &str,
        cancel: &Cancel,
    ) -> Result<StatsSample, DockerError> {
        let path = format!("/containers/{id}/stats");
        let query = query(&[("one-shot", "true"), ("stream", "false")]);
        let request = Request::new(Method::GET, versioned_path(&self.version(), &path, &query));
        let response = self.transport.send(request, cancel).await?;
        if !(200..300).contains(&response.status) {
            return Err(DockerError::new(response.status, response.error_message()));
        }
        serde_json::from_slice(&response.body).map_err(|error| {
            DockerError::new(
                response.status,
                format!("Docker's answer to {path} didn't read: {error}"),
            )
        })
    }

    /// What changes the lists, as it happens, from now on.
    pub async fn events(&self, cancel: &Cancel) -> Result<JsonLines<Event>, DockerError> {
        let words = |words: &[&str]| {
            words.iter().map(|it| format!("\"{it}\"")).collect::<Vec<_>>().join(",")
        };
        let mut listed = Event::LISTED.to_vec();
        listed.sort_unstable();
        let filters =
            format!(r#"{{"type":[{}],"event":[{}]}}"#, words(&Event::TYPES), words(&listed));
        let stream = self.stream("/events", &query(&[("filters", &filters)]), cancel).await?;
        Ok(JsonLines::new(stream))
    }

    pub async fn top(&self, id: &str) -> Result<(Vec<String>, Vec<Vec<String>>), DockerError> {
        #[derive(serde::Deserialize)]
        struct Top {
            #[serde(rename = "Titles")]
            titles: Vec<String>,
            #[serde(rename = "Processes")]
            processes: Vec<Vec<String>>,
        }
        let top: Top = self.get(&format!("/containers/{id}/top"), &BTreeMap::new(), None).await?;
        Ok((top.titles, top.processes))
    }

    pub async fn images(&self) -> Result<Vec<ImageSummary>, DockerError> {
        self.get("/images/json", &BTreeMap::new(), None).await
    }

    /// What an image is built for, from its inspect; None when it says no
    /// architecture.
    pub async fn platform_of_image(&self, id: &str) -> Result<Option<Platform>, DockerError> {
        #[derive(serde::Deserialize)]
        struct Image {
            #[serde(rename = "Os", default)]
            os: Option<String>,
            #[serde(rename = "Architecture", default)]
            architecture: Option<String>,
            #[serde(rename = "Variant", default)]
            variant: Option<String>,
        }
        let image: Image = self.get(&format!("/images/{id}/json"), &BTreeMap::new(), None).await?;
        Ok(Platform::of_image(
            image.os.as_deref(),
            image.architecture.as_deref(),
            image.variant.as_deref(),
        ))
    }

    /// Several images' platforms, eight asked at a time; one that can't be
    /// read (gone, or no architecture said) is left out.
    pub async fn platforms_of_images(&self, ids: &[String]) -> BTreeMap<String, Platform> {
        let mut found = BTreeMap::new();
        for chunk in ids.chunks(8) {
            let answers = futures::future::join_all(
                chunk.iter().map(|id| async move { (id, self.platform_of_image(id).await) }),
            )
            .await;
            for (id, answer) in answers {
                if let Ok(Some(platform)) = answer {
                    found.insert(id.clone(), platform);
                }
            }
        }
        found
    }

    /// What the images, volumes, containers and build cache take.
    pub async fn disk_usage(&self) -> Result<DiskUsage, DockerError> {
        self.get("/system/df", &BTreeMap::new(), None).await
    }

    pub async fn remove_image(&self, id: &str, force: bool) -> Result<(), DockerError> {
        self.send(
            Method::DELETE,
            &format!("/images/{id}"),
            &query(&[("force", if force { "1" } else { "0" })]),
            None,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn volumes(&self) -> Result<Vec<VolumeSummary>, DockerError> {
        let list: VolumeList = self.get("/volumes", &BTreeMap::new(), None).await?;
        Ok(list.volumes.unwrap_or_default())
    }

    pub async fn remove_volume(&self, name: &str, force: bool) -> Result<(), DockerError> {
        self.send(
            Method::DELETE,
            &format!("/volumes/{name}"),
            &query(&[("force", if force { "1" } else { "0" })]),
            None,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn networks(&self) -> Result<Vec<NetworkSummary>, DockerError> {
        self.get("/networks", &BTreeMap::new(), None).await
    }

    pub async fn remove_network(&self, id: &str) -> Result<(), DockerError> {
        self.send(Method::DELETE, &format!("/networks/{id}"), &BTreeMap::new(), None, None).await?;
        Ok(())
    }

    /// What's unused, removed; `everything_unused` for images every unused
    /// one rather than only untagged ones, for volumes named ones too.
    pub async fn prune(
        &self,
        what: Prunable,
        everything_unused: bool,
    ) -> Result<PruneReport, DockerError> {
        let mut query = BTreeMap::new();
        match what {
            Prunable::Images if everything_unused => {
                query.insert("filters".to_owned(), r#"{"dangling":["false"]}"#.to_owned());
            }
            Prunable::Volumes if everything_unused => {
                query.insert("filters".to_owned(), r#"{"all":["true"]}"#.to_owned());
            }
            _ => {}
        }
        let path = match what {
            Prunable::Containers => "/containers/prune",
            Prunable::Images => "/images/prune",
            Prunable::Volumes => "/volumes/prune",
            Prunable::Networks => "/networks/prune",
            Prunable::BuildCache => "/build/prune",
        };
        let response = self.send(Method::POST, path, &query, None, None).await?;
        Ok(serde_json::from_slice(&response.body).unwrap_or_default())
    }

    /// An empty volume, as `docker volume create` makes one.
    pub async fn create_volume(&self, name: &str) -> Result<(), DockerError> {
        let body = serde_json::to_vec(&serde_json::json!({"Name": name})).unwrap_or_default();
        self.send(Method::POST, "/volumes/create", &BTreeMap::new(), Some(body), None)
            .await
            .map(|_| ())
    }

    /// A bridge network, as `docker network create` makes one.
    pub async fn create_network(&self, name: &str) -> Result<(), DockerError> {
        let body = serde_json::json!({"Name": name, "Driver": "bridge", "CheckDuplicate": true});
        let body = serde_json::to_vec(&body).unwrap_or_default();
        self.send(Method::POST, "/networks/create", &BTreeMap::new(), Some(body), None)
            .await
            .map(|_| ())
    }

    /// The volume there, or why not: a container bound to a name the engine
    /// doesn't know makes an empty volume of it — one removed in a terminal,
    /// or pruned, would come back, and a save would land in it.
    pub async fn require_volume(&self, name: &str) -> Result<(), DockerError> {
        match self
            .send(Method::GET, &format!("/volumes/{name}"), &BTreeMap::new(), None, None)
            .await
        {
            Err(error) if error.status == 404 => Err(DockerError::volume_gone(name)),
            other => other.map(|_| ()),
        }
    }

    /// A container of Overterm's own made (`crate::helpers`), named `name`
    /// from `body`: on a read-only engine too, as what is done with it is
    /// checked on its own. Its ID.
    pub async fn create_helper(&self, name: &str, body: &Value) -> Result<String, DockerError> {
        #[derive(serde::Deserialize)]
        struct Created {
            #[serde(rename = "Id")]
            id: String,
        }
        let response = self
            .send_as(
                Method::POST,
                "/containers/create",
                &query(&[("name", name)]),
                Some(body.to_string().into_bytes()),
                None,
                true,
            )
            .await?;
        let created: Created = serde_json::from_slice(&response.body).map_err(|error| {
            DockerError::new(
                response.status,
                format!("Docker's answer to a create didn't read: {error}"),
            )
        })?;
        Ok(created.id)
    }

    /// A helper started (a Files tab's, which runs); read-only engines too.
    pub async fn start_helper(&self, id: &str) -> Result<(), DockerError> {
        self.send_as(
            Method::POST,
            &format!("/containers/{id}/start"),
            &BTreeMap::new(),
            None,
            None,
            true,
        )
        .await?;
        Ok(())
    }

    /// A helper's removal itself: with force, a running one too, and with
    /// its anonymous volumes — an image's `VOLUME` (postgres', redis') made
    /// one at create, and AutoRemove would take them only when its sleep
    /// ends. The volume it was given by name is never one of them. Gone
    /// already (AutoRemove, a 404) is no failure; a removal on its way
    /// elsewhere (a 409) is waited for, at most `patience`, till the engine
    /// no longer has it. Answers when done, whatever the engine said.
    pub async fn delete_helper(&self, id: &str, patience: std::time::Duration) {
        let removed = self
            .send_as(
                Method::DELETE,
                &format!("/containers/{id}"),
                &query(&[("force", "1"), ("v", "1")]),
                None,
                None,
                true,
            )
            .await;
        if !matches!(&removed, Err(error) if error.status == 409) {
            return;
        }
        let until = std::time::Instant::now() + patience;
        while std::time::Instant::now() < until {
            let path = format!("/containers/{id}/json");
            if self.send(Method::GET, &path, &BTreeMap::new(), None, None).await.is_err() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Overterm's helpers as the engine lists them, whichever run made them.
    pub async fn helpers(&self) -> Result<Vec<ContainerSummary>, DockerError> {
        let filters = format!(r#"{{"label":["{}=1"]}}"#, crate::helpers::LABEL);
        let list: Vec<ContainerSummary> = self
            .get("/containers/json", &query(&[("all", "1"), ("filters", &filters)]), None)
            .await?;
        Ok(list.into_iter().filter(ContainerSummary::is_helper).collect())
    }
}

/// How much of a log, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogOptions {
    /// Its bytes come plain, not framed.
    pub tty: bool,
    pub tail: u32,
    pub follow: bool,
    pub timestamps: bool,
    /// A Unix second.
    pub since: Option<i64>,
    /// A Unix time with its fraction (`1730000000.123456789`).
    pub until: Option<String>,
}

impl Default for LogOptions {
    fn default() -> LogOptions {
        LogOptions {
            tty: false,
            tail: 500,
            follow: false,
            timestamps: true,
            since: None,
            until: None,
        }
    }
}

/// A container's log as it comes: chunks of its streams, the TTY's last line
/// too once it ends.
pub struct LogStream {
    stream: overterm_net::Stream,
    demuxer: LogDemuxer,
    ended: bool,
}

impl LogStream {
    /// The next chunks; `None` at the end.
    pub async fn next(&mut self) -> Option<Result<Vec<LogChunk>, DockerError>> {
        loop {
            if self.ended {
                return None;
            }
            match self.stream.next().await {
                Some(Ok(data)) => {
                    let chunks = self.demuxer.feed(&data);
                    if !chunks.is_empty() {
                        return Some(Ok(chunks));
                    }
                }
                Some(Err(error)) => {
                    self.ended = true;
                    return Some(Err(error.into()));
                }
                None => {
                    self.ended = true;
                    let rest = self.demuxer.flush();
                    return (!rest.is_empty()).then_some(Ok(rest));
                }
            }
        }
    }

    pub fn next_blocking(&mut self) -> Option<Result<Vec<LogChunk>, DockerError>> {
        futures::executor::block_on(self.next())
    }
}

/// Newline-delimited JSON as it comes, each line read as a `T`; a line that
/// isn't one is passed over.
pub struct JsonLines<T> {
    stream: overterm_net::Stream,
    splitter: LineSplitter,
    queued: std::collections::VecDeque<Vec<u8>>,
    ended: bool,
    kind: std::marker::PhantomData<T>,
}

impl<T: DeserializeOwned> JsonLines<T> {
    fn new(stream: overterm_net::Stream) -> JsonLines<T> {
        JsonLines {
            stream,
            splitter: LineSplitter::new(),
            queued: Default::default(),
            ended: false,
            kind: std::marker::PhantomData,
        }
    }

    pub async fn next(&mut self) -> Option<Result<T, DockerError>> {
        loop {
            while let Some(line) = self.queued.pop_front() {
                if let Ok(value) = serde_json::from_slice(&line) {
                    return Some(Ok(value));
                }
            }
            if self.ended {
                return None;
            }
            match self.stream.next().await {
                Some(Ok(data)) => self.queued.extend(self.splitter.feed(&data)),
                Some(Err(error)) => {
                    self.ended = true;
                    return Some(Err(error.into()));
                }
                None => {
                    self.ended = true;
                    self.queued.extend(self.splitter.finish());
                }
            }
        }
    }

    pub fn next_blocking(&mut self) -> Option<Result<T, DockerError>> {
        futures::executor::block_on(self.next())
    }
}

/// JSON indented as Foundation indents it, keys sorted, as the Inspect tab
/// shows it: `"key" : value`, two spaces, an empty array `[\n\n]`. Only an
/// object or an array is a document.
pub fn pretty_json(data: &[u8]) -> Result<String, DockerError> {
    let value: Value =
        serde_json::from_slice(data).map_err(|error| DockerError::new(0, error.to_string()))?;
    if !value.is_object() && !value.is_array() {
        return Err(DockerError::new(0, "Docker's answer isn't a JSON document.".to_owned()));
    }
    let mut out = String::new();
    write_pretty(&value, 0, &mut out);
    Ok(out)
}

fn write_pretty(value: &Value, depth: usize, out: &mut String) {
    let pad = |depth: usize| "  ".repeat(depth);
    match value {
        Value::Array(items) => {
            out.push_str("[\n");
            for (at, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                write_pretty(item, depth + 1, out);
                if at + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            if items.is_empty() {
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        Value::Object(map) => {
            out.push_str("{\n");
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (at, key) in keys.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&Value::String((*key).clone()).to_string());
                out.push_str(" : ");
                write_pretty(&map[*key], depth + 1, out);
                if at + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            if keys.is_empty() {
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
        Value::Number(number) if number.is_f64() => {
            out.push_str(&number.as_f64().map_or_else(String::new, g17))
        }
        other => out.push_str(&other.to_string()),
    }
}

/// C's `%.17g`: what Foundation writes a double as.
fn g17(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    let scientific = format!("{value:.16e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |text: String| -> String {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    };
    if (-4..17).contains(&exponent) {
        let decimals = usize::try_from(16 - exponent).unwrap_or(0);
        trim(format!("{value:.decimals$}"))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa.to_owned()), exponent.unsigned_abs())
    }
}
