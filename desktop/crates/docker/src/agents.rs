//! Docker's tools for agents, on the server the app runs for them
//! (`overterm-bridge`): an agent sees the containers and the compose
//! projects, reads a container's log, its inspect and its use — and, where
//! Settings ▸ Docker lets agents act, starts, stops, restarts, runs compose
//! and execs, each asked of the person first. Secrets stay out of every
//! answer: the env's values that look like secrets are masked, and taken out
//! of logs and exec output; the bridge masks once more on the way out.
//!
//! A call runs on a thread of its own. The engine is reached through the
//! app's model, made and shown at the first call if no page had; what only
//! the interface's thread has — a terminal tab, the stacks' own ports — is
//! asked of it ([`Ask`]).

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{App, Entity};
use overterm_bridge::{Answer, Call, Feature, Plan, Question, Tool, ToolError};
use overterm_docker::compose::ComposeProject;
use overterm_docker::database::address::EngineConnection;
use overterm_docker::detail::ContainerDetail;
use overterm_docker::engine::{ContainerAction, Engine, LogOptions};
use overterm_docker::engines::{EngineGuard, Gate, Write};
use overterm_docker::model::DockerModel;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_docker::settings::{ContainerSettings, HostConfig};
use overterm_docker::tools::{self, Executed, Refused, Scope};
use overterm_docker::{brief, bytes, commands, model_runner, port_store, stats::Usage};
use overterm_logs::line::{Level, Stream};
use overterm_masking::names::scrub_env;
use overterm_net::Net;
use serde_json::{Value, json};

use crate::hub::Docker;
use crate::panel::Typed;

const OFF: &str = "Docker isn't available to agents — Settings ▸ Docker.";
const READ_ONLY: &str =
    "Agents only read Docker here. The user can let agents act in Settings ▸ Docker.";
const DECLINED: &str = "The user declined.";

const INSTRUCTIONS: &str = "Docker as the user runs it (Overterm's Docker page): docker_containers and docker_projects show what runs, docker_logs, docker_inspect and docker_stats say why a container failed — read them before guessing. docker_inspect says when a container runs emulated (an amd64 image on Apple silicon: slow). docker_models lists the local LLMs Docker Model Runner serves, with the base URL to use. docker_image_updates says which images are newer in their registries, as of the user's last Check for Updates — it never asks a registry. docker_vulnerabilities lists the CVEs Docker Scout found in an image the user scanned — it never starts a scan, which sends the image's packages to Docker's service. Each container and project says whether it is your checkout's: another checkout's belongs to other work — leave it alone unless the user asks, and the user's question for a write on it says whose it is.";

/// How much of an exec is read, and for how long.
const EXEC_LIMIT: usize = 1 << 20;
const EXEC_TIMEOUT: Duration = Duration::from_secs(120);
/// How long the engine is waited for at a call.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long the model stays shown after an agent's last call.
const HELD: Duration = Duration::from_secs(120);

/// What the person set for agents and Docker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentWishes {
    /// `docker.enabled` and `docker.agentAccess`.
    pub is_on: bool,
    /// `docker.agentWrites` too.
    pub writes: bool,
}

/// A pane's checkout, by the pane's tag.
pub type Checkout = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What a call asks of the interface's thread.
pub enum Ask {
    /// The model made and shown, for a while.
    Wake,
    /// A line typed into a terminal tab the person sees; whether there was a
    /// window to type it in.
    Type(Typed, oneshot::Sender<bool>),
    /// The files a project's compose command reads: the stack's own ports'
    /// override where Overterm moved them.
    Files(Box<ComposeProject>, oneshot::Sender<Option<Vec<String>>>),
    /// What the app's Docker holds in memory said in words: the last Check
    /// for Updates, a scan the person ran.
    Say(Says, oneshot::Sender<String>),
}

/// Words made of what the app's Docker holds, on the interface's thread.
pub type Says = Box<dyn FnOnce(&Docker) -> String + Send>;

/// The app's Docker as the agents' calls reach it.
#[derive(Clone)]
pub struct ForAgents {
    model: Arc<Mutex<Option<DockerModel>>>,
    asks: mpsc::UnboundedSender<Ask>,
    /// What the person set: each engine's own settings among it.
    wishes: Arc<Mutex<crate::hub::Wishes>>,
}

/// Types a line into a new tab of the window in front: false where there is none.
pub type TypesInFront = Rc<dyn Fn(Typed, &mut App) -> bool>;

impl ForAgents {
    /// Over the app's Docker: what the calls ask is done on the interface's thread.
    pub fn new(hub: &Entity<Docker>, types: TypesInFront, cx: &mut App) -> Self {
        let (asks, mut asked) = mpsc::unbounded::<Ask>();
        let model = hub.read(cx).for_agents.clone();
        let wishes = hub.read(cx).shared_wishes();
        let hub = hub.downgrade();
        cx.spawn(async move |cx| {
            while let Some(ask) = asked.next().await {
                cx.update(|cx| match ask {
                    Ask::Wake => {
                        let _ = hub.update(cx, |it, cx| it.serve_agents(HELD, cx));
                    }
                    Ask::Type(typed, answer) => {
                        let _ = answer.send(types(typed, cx));
                    }
                    Ask::Files(project, answer) => {
                        let files = hub.update(cx, |it, _| it.compose_files(&project)).ok();
                        let _ = answer.send(files.flatten());
                    }
                    Ask::Say(says, answer) => {
                        if let Some(hub) = hub.upgrade() {
                            let _ = answer.send(says(hub.read(cx)));
                        }
                    }
                });
            }
        })
        .detach();
        Self { model, asks, wishes }
    }

    /// Over a model, a channel and settings of the tests' own.
    pub fn over(
        model: Arc<Mutex<Option<DockerModel>>>,
        asks: mpsc::UnboundedSender<Ask>,
        wishes: crate::hub::Wishes,
    ) -> Self {
        Self { model, asks, wishes: Arc::new(Mutex::new(wishes)) }
    }

    /// The engine connected now, as its writes see it.
    fn guard(&self, model: &DockerModel) -> Option<EngineGuard> {
        let snapshot = model.snapshot();
        let endpoint = snapshot.endpoint.as_ref()?;
        let wishes = self.wishes.lock().unwrap_or_else(PoisonError::into_inner);
        Some(EngineGuard::new(endpoint, snapshot.runtime, &wishes.engines))
    }

    fn model(&self) -> Option<DockerModel> {
        self.model.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The engine, connected — the model started if nothing had started it.
    fn ready(&self) -> Result<(DockerModel, Engine), ToolError> {
        let _ = self.asks.unbounded_send(Ask::Wake);
        let start = std::time::Instant::now();
        loop {
            if let Some(model) = self.model() {
                match model.connection() {
                    EngineConnection::Running(_) => {
                        if let Some(engine) = model.engine() {
                            return Ok((model, engine));
                        }
                    }
                    // Not started yet, a moment ago: it is, now.
                    EngineConnection::Off if start.elapsed() >= PATIENCE => {
                        return Err(ToolError::refused("Docker is off in Overterm's settings."));
                    }
                    EngineConnection::Down(why) if start.elapsed() >= PATIENCE => {
                        return Err(ToolError::refused(why));
                    }
                    _ => {}
                }
            }
            if start.elapsed() >= PATIENCE {
                return Err(ToolError::refused("Docker isn't answering yet."));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

struct Tools {
    docker: ForAgents,
    wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync>,
    checkout: Checkout,
}

/// Its tools; `wishes` are asked at every list and call — the writing
/// ones listed only while `docker.agentWrites` lets agents ask, as Swift's.
pub fn feature(
    docker: ForAgents,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
    checkout: Checkout,
) -> Feature {
    let wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync> = Arc::new(wishes);
    let on = wishes.clone();
    let tools = Arc::new(Tools { docker, wishes, checkout });
    let reads = |name: &'static str,
                 description,
                 schema,
                 run: fn(&Tools, &Call) -> Result<String, ToolError>| {
        let tools = tools.clone();
        Tool::reads(name, description, schema, move |call| run(&tools, call).map(Answer::text))
    };
    let writes = |name: &'static str,
                  description,
                  schema,
                  run: fn(&Arc<Tools>, &Call) -> Result<Plan, ToolError>| {
        let (tools, wishes) = (tools.clone(), tools.wishes.clone());
        Tool::destroys(name, description, schema, move |call| run(&tools, call))
            .when(move || wishes().writes, READ_ONLY)
    };
    let changes = |name: &'static str,
                   description,
                   schema,
                   run: fn(&Arc<Tools>, &Call) -> Result<Plan, ToolError>| {
        let (tools, wishes) = (tools.clone(), tools.wishes.clone());
        Tool::changes(name, description, schema, move |call| run(&tools, call))
            .when(move || wishes().writes, READ_ONLY)
    };
    Feature::new("Docker", move || on().is_on, OFF)
        .instructions(INSTRUCTIONS)
        .tool(reads("docker_containers", CONTAINERS, containers_schema(), Tools::containers))
        .tool(reads("docker_projects", PROJECTS, object(json!({}), &[]), Tools::projects))
        .tool(reads("docker_logs", LOGS, logs_schema(), Tools::logs))
        .tool(reads("docker_inspect", INSPECT, container_only(), Tools::inspect))
        .tool(reads("docker_stats", STATS, container_only(), Tools::stats))
        .tool(reads("docker_models", MODELS, object(json!({}), &[]), Tools::models))
        .tool(reads("docker_image_updates", UPDATES, updates_schema(), Tools::image_updates))
        .tool(reads(
            "docker_vulnerabilities",
            VULNERABILITIES,
            vulnerabilities_schema(),
            Tools::vulnerabilities,
        ))
        .tool(writes("docker_action", ACTION, action_schema(), Tools::action))
        .tool(changes("docker_update", UPDATE, update_schema(), Tools::update))
        .tool(writes("docker_compose", COMPOSE, compose_schema(), Tools::compose))
        .tool(writes("docker_exec", EXEC, exec_schema(), Tools::exec))
}

const CONTAINERS: &str = "The user's Docker containers: name, image, status, compose project and service, the Testcontainers run it belongs to, published ports and, when Settings ▸ Docker ▸ Domains is on, the name Overterm serves it at (https://<service>.<checkout>.localhost:<port>), and whether it is your checkout's or another's.";
const PROJECTS: &str = "The compose projects: their services, which run, where each was started, and the ports Overterm moved for a worktree.";
const LOGS: &str = "A container's last log lines, levels read; secrets taken out.";
const INSPECT: &str = "Why a container is as it is: its state and error, health check, memory and CPU limits, restart policy, platform (emulated or not), command, ports, mounts, networks, env (secrets masked).";
const STATS: &str = "A running container's CPU, memory and network now.";
const MODELS: &str = "Docker Model Runner's local LLMs: which are pulled and loaded, and the OpenAI-compatible base URL to use from a container or this Mac.";
const UPDATES: &str = "Which local images have a newer image under the same tag in their registry, as the user's last Check for Updates found — with when it was checked and which compose services use them. It never asks a registry itself.";
const VULNERABILITIES: &str = "The vulnerabilities Docker Scout found in an image, from a scan the user ran on the Docker page — each CVE with its severity, Scout's score, the package, the version installed, the fixed version and the advisory's link, the worst first. It never scans.";
const UPDATE: &str = "Change a container's memory limit, CPUs or restart policy in place (docker update); it keeps running. A compose service's container gets its compose file's again when Compose makes it anew. The user is asked first.";
const ACTION: &str = "Start, stop, restart, pause, unpause, kill (SIGKILL at once, for one that won't stop) or remove a container. The user is asked first.";
const COMPOSE: &str = "Compose up, rebuild (up --build), down, restart, stop or start a project, or one of its services. Up, rebuild and down run in a terminal tab the user sees. The user is asked first.";
const EXEC: &str = "Run a command in a running container (no TTY, no input) and get its output and exit code. The user is asked first. Output is read for up to 2 minutes and 1 MB; a command still running then goes on in the container.";

const ACTIONS: [&str; 7] = ["start", "stop", "restart", "pause", "unpause", "kill", "remove"];
const COMPOSE_ACTIONS: [&str; 6] = ["up", "rebuild", "down", "restart", "stop", "start"];

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn named() -> Value {
    json!({"type": "string", "description": "Its name, from docker_containers."})
}

fn container_only() -> Value {
    object(json!({"container": named()}), &["container"])
}

fn containers_schema() -> Value {
    object(
        json!({
            "all": {"type": "boolean", "description": "Stopped ones too (default true)."},
            "project": {"type": "string", "description": "Only this compose project's."},
        }),
        &[],
    )
}

fn logs_schema() -> Value {
    object(
        json!({
            "container": named(),
            "tail": {"type": "integer", "description": "Lines (default 200, at most 2000)."},
            "level": {"type": "string", "description": "error or warning: only those (and stderr's unlevelled lines for warning)."},
            "contains": {"type": "string", "description": "Only lines with this."},
        }),
        &["container"],
    )
}

fn updates_schema() -> Value {
    object(
        json!({"project": {"type": "string", "description": "Only this compose project's images."}}),
        &[],
    )
}

fn vulnerabilities_schema() -> Value {
    object(
        json!({"image": {"type": "string", "description": "Its name (nginx:1.27) or ID."}}),
        &["image"],
    )
}

fn update_schema() -> Value {
    object(
        json!({
            "container": named(),
            "memory": {"type": "string", "description": "A memory limit: 512m, 2g (6m at least). A limit can be changed, not taken away."},
            "cpus": {"type": "number", "description": "CPUs it may use: 0.5, 2 (at most the engine's)."},
            "restart": {"type": "string", "description": "no, always, unless-stopped, on-failure or on-failure:N (N tries at most)."},
        }),
        &["container"],
    )
}

fn action_schema() -> Value {
    object(
        json!({"container": named(), "action": {"type": "string", "enum": ACTIONS}}),
        &["container", "action"],
    )
}

fn compose_schema() -> Value {
    object(
        json!({
            "project": {"type": "string", "description": "Its name, from docker_projects."},
            "action": {"type": "string", "enum": COMPOSE_ACTIONS},
            "service": {"type": "string", "description": "Only this service (not with down)."},
        }),
        &["project", "action"],
    )
}

fn exec_schema() -> Value {
    object(
        json!({
            "container": named(),
            "command": {"type": "string", "description": "A shell command line (run with sh -c)."},
        }),
        &["container", "command"],
    )
}

/// The text `name`, unless it is empty.
fn given<'a>(call: &'a Call, name: &str) -> Option<&'a str> {
    call.text(name).filter(|it| !it.is_empty())
}

/// What a question shows of an agent's text: every character visible.
fn shown(text: &str) -> String {
    overterm_settings::visible::displayed(text)
}

impl Tools {
    fn wishes(&self) -> AgentWishes {
        (self.wishes)()
    }

    /// The calling pane's checkout as a real path: None outside a checkout,
    /// then nothing is said of whose a thing is.
    fn checkout(&self, call: &Call) -> Option<String> {
        let folder = (self.checkout)(call.pane())?;
        let real = std::fs::canonicalize(&folder).unwrap_or(folder);
        Some(real.to_string_lossy().into_owned())
    }

    /// The container the call names.
    fn container(
        &self,
        model: &DockerModel,
        call: &Call,
        tool: &str,
    ) -> Result<ContainerSummary, ToolError> {
        let Some(wanted) = given(call, "container") else {
            return Err(ToolError::arguments(format!(
                "{tool} needs “container” — docker_containers lists them."
            )));
        };
        model.container(wanted).ok_or_else(|| {
            let names: Vec<String> =
                model.containers().iter().map(ContainerSummary::name).collect();
            ToolError::refused(format!("No container “{wanted}”. There are: {}.", names.join(", ")))
        })
    }

    fn containers(&self, call: &Call) -> Result<String, ToolError> {
        let (model, _) = self.docker.ready()?;
        let all = call.arguments().get("all").and_then(Value::as_bool).unwrap_or(true);
        let project = given(call, "project");
        let containers = model.containers();
        let listed: Vec<&ContainerSummary> = containers
            .iter()
            .filter(|it| all || it.container_state().is_up())
            .filter(|it| project.is_none() || it.compose_project() == project)
            .collect();
        let snapshot = model.snapshot();
        let checkout = self.checkout(call);
        let scope =
            |it: &ContainerSummary| checkout.as_deref().map(|at| Scope::of_container(it, at));
        Ok(tools::describe_containers(&listed, snapshot.published_host.as_deref(), scope))
    }

    fn projects(&self, call: &Call) -> Result<String, ToolError> {
        let (model, _) = self.docker.ready()?;
        let checkout = self.checkout(call);
        let scope = |it: &ComposeProject| checkout.as_deref().map(|at| Scope::of_project(it, at));
        Ok(tools::describe_projects(&model.projects(), scope))
    }

    fn detail(call: &Call, engine: &Engine, id: &str) -> Result<ContainerDetail, ToolError> {
        let value =
            call.wait(engine.container(id))?.map_err(|it| ToolError::refused(it.message))?;
        serde_json::from_value(value).map_err(|it| ToolError::refused(it.to_string()))
    }

    fn logs(&self, call: &Call) -> Result<String, ToolError> {
        let (model, engine) = self.docker.ready()?;
        let target = self.container(&model, call, "docker_logs")?;
        let detail = Self::detail(call, &engine, &target.id)?;
        let tail = call.whole("tail").unwrap_or(200).clamp(1, 2000);
        let options = LogOptions {
            tty: detail.config.tty.unwrap_or(false),
            tail: u32::try_from(tail).unwrap_or(200),
            follow: false,
            timestamps: true,
            ..LogOptions::default()
        };
        let lines = call.wait(async {
            let mut stream = engine.logs(&target.id, &options, call.cancel()).await?;
            let mut lines = Vec::new();
            while let Some(chunks) = stream.next().await {
                lines.extend(chunks?.iter().flat_map(|it| it.lines(true, None, None)));
            }
            Ok::<_, overterm_docker::engine::DockerError>(lines)
        })?;
        let lines = lines.map_err(|it| ToolError::refused(it.message))?;
        let least = match given(call, "level") {
            Some(level) if level.starts_with("err") => Some(Level::Error),
            Some(level) if level.starts_with("warn") => Some(Level::Warning),
            _ => None,
        };
        // In the agent's transcript: the env's secrets and every URL's password
        // out before `contains` looks at a line — matched against the raw text,
        // it would give a secret away a character at a time.
        let names = brief::names(&target, detail.config.image.as_deref());
        let keeping: Vec<&str> = names.iter().map(String::as_str).collect();
        let env = detail.env();
        let contains = given(call, "contains").unwrap_or_default().to_lowercase();
        let kept: Vec<String> = lines
            .iter()
            .filter(|line| match least {
                None => true,
                Some(Level::Warning) => {
                    let unlevelled =
                        if line.stream == Stream::Stderr { Level::Warning } else { Level::Info };
                    line.level.unwrap_or(unlevelled) >= Level::Warning
                }
                Some(least) => line.level.unwrap_or(Level::Info) >= least,
            })
            .map(|line| scrub_env(&line.plain(), &env, &keeping))
            .filter(|line| contains.is_empty() || line.to_lowercase().contains(&contains))
            .collect();
        let text = if kept.is_empty() { "(no lines)".to_owned() } else { kept.join("\n") };
        Ok(tools::bounded(&text, tools::MOST))
    }

    fn inspect(&self, call: &Call) -> Result<String, ToolError> {
        let (model, engine) = self.docker.ready()?;
        let target = self.container(&model, call, "docker_inspect")?;
        let detail = Self::detail(call, &engine, &target.id)?;
        let platform = detail.platform.clone();
        let host = model.snapshot().published_host;
        Ok(tools::describe_inspect(&target, &detail, host.as_deref(), platform.as_deref()))
    }

    fn stats(&self, call: &Call) -> Result<String, ToolError> {
        let (model, engine) = self.docker.ready()?;
        let target = self.container(&model, call, "docker_stats")?;
        if target.container_state() != ContainerState::Running {
            return Ok(format!("{} isn't running.", target.name()));
        }
        let sample = call.wait(engine.one_shot_stats(&target.id))?;
        let usage = Usage::of(&sample.map_err(|it| ToolError::refused(it.message))?);
        Ok(format!(
            "{}: CPU {:.1}% (of one core), memory {} of {}, network in {} out {}, {} processes",
            target.name(),
            usage.cpu_percent,
            bytes::string(usage.memory_bytes, true),
            bytes::string(usage.memory_limit, true),
            bytes::string(usage.network_in, false),
            bytes::string(usage.network_out, false),
            usage.processes
        ))
    }

    /// What the person's Docker holds in memory, said on the interface's
    /// thread.
    fn say(&self, call: &Call, says: Says) -> Result<String, ToolError> {
        let (sent, said) = oneshot::channel();
        let _ = self.docker.asks.unbounded_send(Ask::Say(says, sent));
        call.wait(said)?.map_err(|_| ToolError::refused("Overterm is closing."))
    }

    /// Model Runner's models — read from the runner, never `docker model`
    /// (which would install one).
    fn models(&self, call: &Call) -> Result<String, ToolError> {
        let (model, engine) = self.docker.ready()?;
        let snapshot = model.snapshot();
        let remote = snapshot.published_host.is_some();
        let place = model_runner::place(snapshot.runtime, remote, &snapshot.containers);
        let reads =
            matches!(place, model_runner::Place::Desktop | model_runner::Place::Container { .. });
        let contents = if reads {
            let net = Net::new().map_err(|it| ToolError::refused(it.to_string()))?;
            let read = call.wait(model_runner::read(&place, &engine, &net))?;
            read.map_err(|it| ToolError::refused(it.message))?
        } else {
            None
        };
        Ok(tools::describe_models(&place, contents.as_ref()))
    }

    /// What the person's last Check for Updates found: read, never asked
    /// again — a registry's answer spends the person's pulls.
    fn image_updates(&self, call: &Call) -> Result<String, ToolError> {
        let (model, _) = self.docker.ready()?;
        let project = given(call, "project").map(str::to_owned);
        let projects = model.projects();
        if let Some(wanted) = &project
            && !projects.iter().any(|it| it.name == *wanted)
        {
            let names: Vec<&str> = projects.iter().map(|it| it.name.as_str()).collect();
            return Err(ToolError::refused(format!("“project” is one of: {}.", names.join(", "))));
        }
        let containers = model.containers();
        self.say(
            call,
            Box::new(move |docker| {
                let ago = crate::scout::ago;
                tools::describe_updates(
                    &docker.updates,
                    &projects,
                    &containers,
                    project.as_deref(),
                    ago,
                )
            }),
        )
    }

    /// What Docker Scout found in an image the person scanned: read, never
    /// started — a scan sends the image's packages away.
    fn vulnerabilities(&self, call: &Call) -> Result<String, ToolError> {
        let Some(image) = given(call, "image").map(str::to_owned) else {
            return Err(ToolError::arguments(
                "docker_vulnerabilities needs “image” — its name, as the Docker page's Images list it.",
            ));
        };
        self.say(
            call,
            Box::new(move |docker| {
                let scan = docker.scans.matching(&image, &docker.snapshot.images);
                let now = jiff::Timestamp::now();
                tools::describe_vulnerabilities(scan, &image, now, crate::scout::ago, tools::MOST)
            }),
        )
    }

    /// `docker update`: what the agent asks for, checked as the Settings
    /// sheet checks it, then asked of the person with the line it is.
    /// `on-failure:N` tries N times at most; a count that isn't one is
    /// refused, never read as no limit.
    fn update(tools: &Arc<Tools>, call: &Call) -> Result<Plan, ToolError> {
        let (model, engine) = tools.docker.ready()?;
        let target = tools.container(&model, call, "docker_update")?;
        let guard = tools.may_write(&model)?;
        let detail = call
            .wait(engine.container(&target.id))?
            .map_err(|it| ToolError::refused(it.message))?;
        let host: Option<HostConfig> = serde_json::from_value(detail["HostConfig"].clone()).ok();
        let snapshot = model.snapshot();
        let mut settings = ContainerSettings::new(&target, host.as_ref(), snapshot.info.as_ref());
        if let Some(memory) = given(call, "memory") {
            settings.memory = memory.to_owned();
        }
        match call.arguments().get("cpus") {
            Some(Value::Number(number)) => settings.cpus = number.to_string(),
            Some(Value::String(text)) if !text.is_empty() => settings.cpus = text.clone(),
            _ => {}
        }
        if let Some(restart) = given(call, "restart") {
            let (policy, count) = restart.split_once(':').unwrap_or((restart, ""));
            settings.restart = policy.to_owned();
            settings.retries = if restart.contains(':') { count.parse().unwrap_or(-1) } else { 0 };
        }
        if let Some(problem) = settings.problem() {
            return Err(ToolError::arguments(problem));
        }
        let Some(change) = settings.update() else {
            let said = format!("{} already has those settings.", target.name());
            return Ok(Plan::only_reads(move |_| Ok(Answer::text(said))));
        };
        let title =
            format!("An agent wants to change “{}”{}", target.name(), tools.note(call, &target));
        let line = settings.line(&commands::prefix(snapshot.endpoint.as_ref()));
        let question = Self::question(guard.as_ref(), Write::Other, title, &line, false);
        let tools = tools.clone();
        Ok(Plan::ask(question, move |call, _| {
            tools.same_engine(&model, &guard)?;
            let warnings = call
                .wait(engine.update_container(&target.id, &change))?
                .map_err(|it| ToolError::refused(it.message))?;
            let compose = settings
                .project
                .as_ref()
                .map(|it| {
                    format!(" Compose puts back what {it}'s file says when it makes it again.")
                })
                .unwrap_or_default();
            let docker = if warnings.is_empty() {
                String::new()
            } else {
                format!(" Docker says: {}", warnings.join(" "))
            };
            Ok(Answer::text(format!("{}: {}.{compose}{docker}", target.name(), settings.summary())))
        }))
    }

    /// Writes as the person set them and the engine allows them: refused
    /// where agents only read, on a read-only engine, and on a remote or
    /// production one whose entry doesn't let agents change it.
    fn may_write(&self, model: &DockerModel) -> Result<Option<EngineGuard>, ToolError> {
        let guard = self.docker.guard(model);
        let writes = self.wishes().writes;
        let refusal = match &guard {
            Some(engine) => engine.agent_refusal(writes),
            None => (!writes).then(|| READ_ONLY.to_owned()),
        };
        match refusal {
            Some(why) => Err(ToolError::refused(why)),
            None => Ok(guard),
        }
    }

    /// Whether the engine, or its settings, are what they were when asked.
    fn same_engine(
        &self,
        model: &DockerModel,
        asked: &Option<EngineGuard>,
    ) -> Result<(), ToolError> {
        if self.docker.guard(model) == *asked {
            return Ok(());
        }
        Err(ToolError::refused(
            "The engine, or its settings, changed while it was asked: nothing was changed.",
        ))
    }

    /// What a write's title adds for another checkout's container.
    fn note(&self, call: &Call, container: &ContainerSummary) -> String {
        let checkout = self.checkout(call);
        let scope = checkout.map(|it| Scope::of_container(container, &it));
        scope.and_then(|it| it.title_note()).unwrap_or_default()
    }

    /// The question every write is asked with: all of it shown; Return is
    /// "Don't"'s for a remove or a down.
    fn question(
        guard: Option<&EngineGuard>,
        write: Write,
        title: String,
        detail: &str,
        destroys: bool,
    ) -> Question {
        let mut question = Question::new(title, shown(detail), "Allow").or_says(DECLINED);
        if let Some(Gate::Typed(name)) = guard.map(|it| it.gate(write)) {
            question = question.typed(name);
        }
        question.cancel = "Don't".into();
        question.destroys = destroys;
        question.scope = guard.map(EngineGuard::question_scope);
        if let Some(engine) = guard.filter(|it| it.is_production()) {
            (question.production, question.critical) = (true, true);
            question.scope = Some(engine.question_scope());
        }
        question
    }

    fn action(tools: &Arc<Tools>, call: &Call) -> Result<Plan, ToolError> {
        let (model, _) = tools.docker.ready()?;
        let target = tools.container(&model, call, "docker_action")?;
        let action = given(call, "action").filter(|it| ACTIONS.contains(it)).ok_or_else(|| {
            ToolError::arguments(
                "“action” is one of start, stop, restart, pause, unpause, kill, remove.",
            )
        })?;
        let guard = tools.may_write(&model)?;
        let action = action.to_owned();
        let title =
            format!("An agent wants to {action} “{}”{}", target.name(), tools.note(call, &target));
        let detail = format!("{} — {}", target.image, target.status);
        let write = match action.as_str() {
            "remove" => Write::Remove,
            word => ContainerAction::from_word(word).map_or(Write::Other, Write::of),
        };
        let question = Self::question(guard.as_ref(), write, title, &detail, action == "remove");
        let tools = tools.clone();
        Ok(Plan::ask(question, move |_, _| {
            tools.same_engine(&model, &guard)?;
            let done = match action.as_str() {
                "remove" => model.remove(&target.id, true, false),
                word => {
                    let verb = ContainerAction::from_word(word)
                        .ok_or_else(|| ToolError::refused("No such action."))?;
                    model.perform(verb, &target.id)
                }
            };
            done.map_err(|it| ToolError::refused(it.message))?;
            let now = model.container(&target.id).map_or_else(|| "gone".to_owned(), |it| it.status);
            Ok(Answer::text(format!("{}: {action} done — {now}.", target.name())))
        }))
    }

    fn compose(tools: &Arc<Tools>, call: &Call) -> Result<Plan, ToolError> {
        let (model, _) = tools.docker.ready()?;
        let projects = model.projects();
        let names: Vec<&str> = projects.iter().map(|it| it.name.as_str()).collect();
        let said = format!("“project” is one of: {}.", names.join(", "));
        let project = match given(call, "project") {
            None => return Err(ToolError::arguments(said)),
            Some(wanted) => projects
                .iter()
                .find(|it| it.name == wanted)
                .cloned()
                .ok_or_else(|| ToolError::refused(said))?,
        };
        let action = given(call, "action").unwrap_or_default().to_owned();
        let service = given(call, "service").map(str::to_owned);
        // Up and rebuild read the files: a stack on ports of its own goes up
        // with its override, as Overterm's Up does.
        let (sent, files) = oneshot::channel();
        let _ = tools.docker.asks.unbounded_send(Ask::Files(Box::new(project.clone()), sent));
        let files = call.wait(files)?.ok().flatten();
        let endpoint = model.snapshot().endpoint;
        let command = tools::compose_command(
            &project,
            &action,
            service.as_deref(),
            endpoint.as_ref(),
            files.as_deref(),
        )
        .map_err(|it| match it {
            Refused::Arguments(why) => ToolError::arguments(why),
            Refused::Answer(why) => ToolError::refused(why),
        })?;
        let guard = tools.may_write(&model)?;
        let whose = tools
            .checkout(call)
            .and_then(|it| Scope::of_project(&project, &it).title_note())
            .unwrap_or_default();
        let narrowed = service.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
        let title = format!(
            "An agent wants to run compose {action} on “{}”{narrowed}{whose}",
            project.name
        );
        let write = match action.as_str() {
            "down" => Write::Down,
            "stop" => Write::Stop,
            "restart" => Write::Restart,
            _ => Write::Other,
        };
        let question = Self::question(guard.as_ref(), write, title, &command, action == "down");
        let tools = tools.clone();
        Ok(Plan::ask(question, move |call, _| {
            tools.same_engine(&model, &guard)?;
            if matches!(action.as_str(), "up" | "rebuild" | "down") {
                let folder = project.working_dir.as_deref().map(PathBuf::from);
                let (sent, typed) = oneshot::channel();
                let typed_in = Typed { line: command.clone(), folder };
                let _ = tools.docker.asks.unbounded_send(Ask::Type(typed_in, sent));
                if !call.wait(typed)?.unwrap_or(false) {
                    return Err(ToolError::refused("No window to run it in."));
                }
                return Ok(Answer::text(format!(
                    "Running in a terminal tab the user sees: {command}"
                )));
            }
            let verb = ContainerAction::from_word(&action)
                .ok_or_else(|| ToolError::refused("No such action."))?;
            let lasting = project.containers().into_iter().filter(|it| {
                !it.is_one_off()
                    && (service.is_none() || it.compose_service() == service.as_deref())
            });
            for container in lasting {
                model.perform(verb, &container.id).map_err(|it| ToolError::refused(it.message))?;
            }
            let narrowed = service.as_ref().map(|it| format!("/{it}")).unwrap_or_default();
            Ok(Answer::text(format!("{}{narrowed}: {action} done.", project.name)))
        }))
    }

    fn exec(tools: &Arc<Tools>, call: &Call) -> Result<Plan, ToolError> {
        let (model, engine) = tools.docker.ready()?;
        let target = tools.container(&model, call, "docker_exec")?;
        let command: Vec<String> = match call.arguments().get("command") {
            Some(Value::Array(words)) if !words.is_empty() => {
                words.iter().filter_map(Value::as_str).map(str::to_owned).collect()
            }
            _ => match given(call, "command") {
                Some(line) => vec!["sh".into(), "-c".into(), line.to_owned()],
                None => return Err(ToolError::arguments("docker_exec needs “command”.")),
            },
        };
        let guard = tools.may_write(&model)?;
        let quoted: Vec<String> = command.iter().map(|it| commands::quote(it)).collect();
        let title = format!(
            "An agent wants to run this in “{}”{}",
            target.name(),
            tools.note(call, &target)
        );
        let question = Self::question(guard.as_ref(), Write::Exec, title, &quoted.join(" "), false);
        let tools = tools.clone();
        Ok(Plan::ask(question, move |call, _| {
            tools.same_engine(&model, &guard)?;
            // An agent's command may never end, or never stop writing.
            let (ended, deadline) = oneshot::channel::<()>();
            std::thread::spawn(move || {
                std::thread::sleep(EXEC_TIMEOUT);
                let _ = ended.send(());
            });
            let ran = call.wait(async {
                let exec =
                    std::pin::pin!(engine.exec(&target.id, &command, Some(EXEC_LIMIT), false));
                match futures::future::select(exec, deadline).await {
                    futures::future::Either::Left((ran, _)) => ran.map(Some),
                    futures::future::Either::Right(_) => Ok(None),
                }
            })?;
            let result = match ran.map_err(|it| ToolError::refused(it.message))? {
                Some(it) => Executed {
                    stdout: it.stdout,
                    stderr: it.stderr,
                    exit_code: it.exit_code,
                    cut: it.cut,
                    running: it.running,
                },
                None => Executed {
                    running: true,
                    cut: Some("past 2 minutes".into()),
                    ..Executed::default()
                },
            };
            let detail = Self::detail(call, &engine, &target.id)?;
            let names = brief::names(&target, detail.config.image.as_deref());
            let keeping: Vec<&str> = names.iter().map(String::as_str).collect();
            let env = detail.env();
            Ok(Answer::text(tools::exec_text(&result, |it| scrub_env(it, &env, &keeping))))
        }))
    }
}

impl Docker {
    /// An agent's call: the model made, and shown until `held` after the last.
    pub(crate) fn serve_agents(&mut self, held: Duration, cx: &mut gpui::Context<Self>) {
        let Some(model) = self.made(cx).cloned() else { return };
        if self.agent_hold.is_none() {
            model.show();
        }
        self.agent_hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(held).await;
            model.hide();
            let _ = this.update(cx, |it, _| it.agent_hold = None);
        }));
    }

    /// The files a project's compose command reads, as the stacks' store says them.
    pub(crate) fn compose_files(&mut self, project: &ComposeProject) -> Option<Vec<String>> {
        let folder = project.working_dir.as_deref().map(PathBuf::from);
        let checkout = folder
            .as_deref()
            .and_then(|it| port_store::project_folder(it, &crate::compose::dot_env(it)));
        let store = self.ports()?;
        let kept = store.override_of(project, checkout.as_deref()).cloned();
        let base = kept.as_ref().map(|it| it.base_files.clone()).unwrap_or_default();
        Some(store.files_for(project, kept.as_ref(), &base))
    }
}
