//! Docker Model Runner — the Models section — read from the runner's own
//! API, never `docker model`: on Docker Engine the CLI installs the runner —
//! pulls its image, makes a container and a volume — the first time any of
//! its commands runs, `list` and `status` too. Docker Desktop's runner
//! answers over the engine's socket under `/exp/vDD4.40`; an engine's is a
//! `docker/model-runner` container already there, at its published port.
//! Swift's `ModelRunner`, `RunnerModel`, `RunningModel`, `RunnerDiskUsage`.

use overterm_net::{Cancel, Method, Net, Request};
use serde::Deserialize;

use crate::endpoint::Endpoint;
use crate::engine::{DockerError, Engine};
use crate::models::{ContainerState, ContainerSummary};
use crate::runtime::Runtime;
use crate::stats::PublishedPort;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ModelConfig {
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub quantization: Option<String>,
    /// `8B`.
    #[serde(default)]
    pub parameters: Option<String>,
    #[serde(default)]
    pub architecture: Option<String>,
    /// `4.68 GiB`, as the runner writes it.
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub context_size: Option<i64>,
}

/// A model the runner has pulled, as its `/models` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunnerModel {
    pub id: String,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Seconds since 1970.
    pub created: i64,
    #[serde(default)]
    pub config: Option<ModelConfig>,
}

impl RunnerModel {
    /// `ai/smollm2:latest` → `smollm2`, as `docker model list` shows it.
    pub fn display(tag: &str) -> String {
        let mut name = tag;
        for prefix in ["index.docker.io/", "docker.io/", "ai/"] {
            if let Some(rest) = name.strip_prefix(prefix) {
                name = rest;
            }
        }
        name.strip_suffix(":latest").unwrap_or(name).to_owned()
    }

    pub fn short_id(&self) -> String {
        self.id.replace("sha256:", "").chars().take(12).collect()
    }

    /// Its first tag as shown, else its short id.
    pub fn name(&self) -> String {
        self.tags
            .as_ref()
            .and_then(|it| it.first())
            .map_or_else(|| self.short_id(), |it| Self::display(it))
    }

    /// What `docker model run` and `rm` take.
    pub fn reference(&self) -> String {
        self.tags.as_ref().and_then(|it| it.first()).cloned().unwrap_or_else(|| self.id.clone())
    }

    /// `8B · Q4_K_M · 4.68 GiB · llama`.
    pub fn summary(&self) -> String {
        let Some(config) = &self.config else { return String::new() };
        [&config.parameters, &config.quantization, &config.size, &config.architecture]
            .into_iter()
            .flatten()
            .filter(|it| !it.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// A model loaded in a backend (`/engines/ps`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunningModel {
    pub backend_name: String,
    pub model_name: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub in_use: Option<bool>,
    #[serde(default)]
    pub loading: Option<bool>,
}

impl RunningModel {
    /// Whether it is `model`: by id, or by a tag written either way.
    pub fn runs(&self, model: &RunnerModel) -> bool {
        let name = RunnerModel::display(&self.model_name.to_lowercase());
        self.model_name == model.id
            || model
                .tags
                .iter()
                .flatten()
                .any(|it| RunnerModel::display(&it.to_lowercase()) == name)
    }
}

/// What the models and the backend take on disk, in bytes (`/engines/df`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct DiskUsage {
    pub models_disk_usage: i64,
    pub default_backend_disk_usage: i64,
}

/// Where this engine's runner is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Docker Desktop's, over the engine's own socket.
    Desktop,
    /// The runner's container, at 127.0.0.1:port.
    Container { id: String, port: i64 },
    /// The container is there, stopped.
    Stopped { id: String, name: String },
    /// No runner here; what installs or enables one.
    Absent { command: Option<String> },
    /// On a remote engine: not read from here.
    Remote,
}

pub const DESKTOP_PREFIX: &str = "/exp/vDD4.40";

/// Where this engine's runner is. A remote engine's isn't this computer's.
pub fn place(runtime: Runtime, remote: bool, containers: &[ContainerSummary]) -> Place {
    if remote {
        return Place::Remote;
    }
    if runtime == Runtime::DockerDesktop {
        return Place::Desktop;
    }
    let Some(runner) = containers.iter().find(|it| it.image.starts_with("docker/model-runner"))
    else {
        return Place::Absent { command: Some("docker model install-runner".into()) };
    };
    if runner.container_state() != ContainerState::Running {
        return Place::Stopped { id: runner.id.clone(), name: runner.name() };
    }
    let ports = PublishedPort::of(runner.ports.as_deref().unwrap_or_default(), None);
    let port = ports.iter().find(|it| it.container_port == 12434).or(ports.first());
    match port {
        Some(port) => Place::Container { id: runner.id.clone(), port: port.host_port },
        None => Place::Absent { command: None },
    }
}

/// The OpenAI-compatible endpoint, for a container and for this computer.
pub fn endpoints(place: &Place) -> Option<(String, Option<String>)> {
    match place {
        Place::Desktop => Some(("http://model-runner.docker.internal/engines/v1".into(), None)),
        Place::Container { port, .. } => Some((
            format!("http://host.docker.internal:{port}/engines/v1"),
            Some(format!("http://localhost:{port}/engines/v1")),
        )),
        _ => None,
    }
}

/// What it has, what is loaded, what it takes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub models: Vec<RunnerModel>,
    pub running: Vec<RunningModel>,
    pub usage: Option<DiskUsage>,
}

/// The engine, or the runner's own container, and the paths' prefix.
fn client(place: &Place, engine: &Engine, net: &Net) -> Option<(Engine, &'static str)> {
    match place {
        Place::Desktop => Some((engine.clone(), DESKTOP_PREFIX)),
        Place::Container { port, .. } => {
            let address = Endpoint::address_of(&format!("tcp://127.0.0.1:{port}"));
            let endpoint = Endpoint { address, context: None, source: "model runner".into() };
            Some((Engine::new(net, endpoint), ""))
        }
        _ => None,
    }
}

async fn get(engine: &Engine, path: &str) -> Result<overterm_net::Response, DockerError> {
    let request = Request::new(Method::GET, path);
    engine.transport().send(request, &Cancel::new()).await.map_err(DockerError::from)
}

/// A reference as a path's part: what a path may hold kept, the rest
/// percent-encoded (Foundation's `.urlPathAllowed`).
fn in_path(reference: &str) -> String {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte);
    reference
        .bytes()
        .map(|byte| if allowed(byte) { (byte as char).to_string() } else { format!("%{byte:02X}") })
        .collect()
}

/// Removes a model — what `docker model rm` asks the runner. A read-only
/// engine refuses it before anything is sent.
pub async fn remove(
    place: &Place,
    engine: &Engine,
    net: &Net,
    reference: &str,
) -> Result<(), DockerError> {
    let Some((client, prefix)) = client(place, engine, net) else {
        return Err(DockerError::new(0, "Docker Model Runner isn't reached here."));
    };
    engine.check_write_now()?;
    let request = Request::new(Method::DELETE, format!("{prefix}/models/{}", in_path(reference)));
    let answer =
        client.transport().send(request, &Cancel::new()).await.map_err(DockerError::from)?;
    if (200..300).contains(&answer.status) {
        Ok(())
    } else {
        Err(DockerError::new(answer.status, answer.error_message()))
    }
}

/// Read: None when there is nothing to read here, or Docker Desktop's
/// runner is off (503).
pub async fn read(
    place: &Place,
    engine: &Engine,
    net: &Net,
) -> Result<Option<Contents>, DockerError> {
    let Some((client, prefix)) = client(place, engine, net) else { return Ok(None) };
    let models = get(&client, &format!("{prefix}/models")).await?;
    if models.status == 503 {
        return Ok(None);
    }
    if models.status != 200 {
        return Err(DockerError::new(models.status, models.error_message()));
    }
    let decoded: Option<Vec<RunnerModel>> = serde_json::from_slice(&models.body)
        .map_err(|it| DockerError::new(200, format!("The runner's models didn't read: {it}")))?;
    let mut models = decoded.unwrap_or_default();
    models.sort_by_key(|it| it.name().to_lowercase());
    let decode = |response: Result<overterm_net::Response, DockerError>| {
        response.ok().filter(|it| it.status == 200).map(|it| it.body)
    };
    let running = decode(get(&client, &format!("{prefix}/engines/ps")).await)
        .and_then(|body| serde_json::from_slice::<Option<Vec<RunningModel>>>(&body).ok().flatten())
        .unwrap_or_default();
    let usage = decode(get(&client, &format!("{prefix}/engines/df")).await)
        .and_then(|body| serde_json::from_slice(&body).ok());
    Ok(Some(Contents { models, running, usage }))
}
