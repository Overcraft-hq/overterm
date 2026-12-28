//! What an agent is handed about a container — its inspect, its last log
//! lines, its compose service — read once, when asked (Ask Why, Ask an Agent
//! about picked log lines). A brief that can't be scrubbed — no engine, no
//! inspect, so no env to take out — isn't made. Swift's
//! `DockerAgentBriefing`.

use std::collections::BTreeSet;

use overterm_logs::LogLine;
use overterm_masking::names::scrub_env;
use overterm_net::Cancel;

use crate::attention;
use crate::brief::{self, About};
use crate::compose::ComposeProject;
use crate::detail::ContainerDetail;
use crate::engine::{DockerError, Engine, LogOptions};
use crate::models::{ContainerState, ContainerSummary};
use crate::stats::PublishedPort;

/// One part of what is handed over, with its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub title: String,
    pub text: String,
}

/// What an agent is started with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    /// The question, when the brief asks one.
    pub message: String,
    /// What it is about, a line.
    pub subject: Option<String>,
    pub text: String,
    pub parts: Vec<Part>,
    /// Where its agent works: the project's folder.
    pub folder: Option<String>,
}

/// What is asked.
#[derive(Clone, Debug)]
pub enum Question {
    /// Ask Why: what went wrong with it.
    Failure(ContainerSummary),
    /// Lines of its log the person picked.
    LogLines(String, ContainerSummary),
    /// Lines of a project's merged logs.
    ProjectLogLines(String, ComposeProject),
}

/// What the app knows that the brief says with it.
pub struct Known<'a> {
    pub engine: &'a Engine,
    /// The containers as listed last: a newer row of the one asked about.
    pub containers: &'a [ContainerSummary],
    pub projects: &'a [ComposeProject],
    /// A remote engine's host.
    pub published_host: Option<&'a str>,
    /// The runtime's name: `Docker Desktop`, `OrbStack`.
    pub runtime: &'a str,
    pub memory_total: Option<i64>,
    /// `docker compose config --no-interpolate --format json` of a project,
    /// when it can be asked here.
    pub compose_config: &'a dyn Fn(&ComposeProject) -> Option<Vec<u8>>,
    pub cancel: &'a Cancel,
}

/// A state's word, as a row's dot says it.
pub fn status_word(container: &ContainerSummary) -> String {
    let health = container.health_status();
    if health.as_deref() == Some("unhealthy") {
        return "Unhealthy".into();
    }
    let state = container.container_state();
    if state == ContainerState::Dead {
        return "Dead".into();
    }
    if let Some(code) = container.exit_code().filter(|it| *it != 0) {
        return format!("Exited with code {code}");
    }
    match state {
        ContainerState::Running if health.as_deref() == Some("starting") => "Starting",
        ContainerState::Running => "Running",
        ContainerState::Paused => "Paused",
        ContainerState::Restarting => "Restarting",
        ContainerState::Created => "Created",
        ContainerState::Removing => "Removing",
        _ => "Stopped",
    }
    .into()
}

async fn detail(engine: &Engine, id: &str) -> Result<ContainerDetail, DockerError> {
    let value = engine.container(id).await?;
    serde_json::from_value(value).map_err(|it| DockerError::new(0, it.to_string()))
}

/// Its last [`brief::LOG_LINES`] lines; None when they couldn't be read.
async fn last_lines(engine: &Engine, id: &str, tty: bool, cancel: &Cancel) -> Option<Vec<LogLine>> {
    let tail = u32::try_from(brief::LOG_LINES).unwrap_or(u32::MAX);
    let options =
        LogOptions { tty, tail, follow: false, timestamps: true, ..LogOptions::default() };
    let mut stream = engine.logs(id, &options, cancel).await.ok()?;
    let mut lines = Vec::new();
    while let Some(chunks) = stream.next().await {
        let chunks = chunks.ok()?;
        lines.extend(chunks.iter().flat_map(|it| it.lines(true, None, None)));
    }
    Some(lines)
}

fn keeping(names: &BTreeSet<String>) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

/// The brief for `question`, read through the engine.
pub async fn brief(question: &Question, known: &Known<'_>) -> Result<Brief, DockerError> {
    let engine_name = known
        .published_host
        .map_or_else(|| known.runtime.to_owned(), |it| format!("a remote engine at {it}"));
    let newest = |asked: &ContainerSummary| {
        known
            .containers
            .iter()
            .find(|it| it.id == asked.id)
            .cloned()
            .unwrap_or_else(|| asked.clone())
    };
    let project_of = |container: &ContainerSummary| {
        known.projects.iter().find(|it| Some(it.name.as_str()) == container.compose_project())
    };
    match question {
        Question::Failure(asked) => {
            let container = newest(asked);
            let detail = detail(known.engine, &container.id).await?;
            let env = detail.env();
            let tty = detail.config.tty.unwrap_or(false);
            // A log that can't be read drops its part, not the brief.
            let lines = last_lines(known.engine, &container.id, tty, known.cancel).await;
            let project = project_of(&container);
            let trouble = attention::trouble(&container, Some(&detail));
            let names = brief::names(&container, detail.config.image.as_deref());
            let mut parts = Vec::new();
            if let Some((count, text)) =
                lines.as_deref().and_then(|it| brief::logs(it, &env, &keeping(&names)))
            {
                let title = if count == 1 {
                    "last log line".to_owned()
                } else {
                    format!("last {count} log lines")
                };
                parts.push(Part { title, text });
            }
            if let (Some(service), Some(project)) = (container.compose_service(), project)
                && let Some(json) = (known.compose_config)(project)
                && let Some(text) = brief::service(service, &json, &env, &keeping(&names))
            {
                parts.push(Part { title: "compose service".into(), text });
            }
            let ports = ports(&container, known.published_host);
            let text = brief::about(&About {
                container: &container,
                detail: &detail,
                trouble: trouble.as_ref(),
                ports: &ports,
                project,
                engine: &engine_name,
                memory_total: known.memory_total,
                logs: lines.as_ref().map(Vec::len),
            });
            let name = container.name();
            let said = trouble.as_ref().map_or_else(|| status_word(&container), |it| it.detail());
            Ok(Brief {
                message: trouble.as_ref().map(|it| it.question(&name)).unwrap_or_default(),
                subject: Some(format!("{name} {said}")),
                text,
                parts,
                folder: container.compose_working_dir().map(str::to_owned),
            })
        }
        Question::LogLines(picked, asked) => {
            let container = newest(asked);
            let detail = detail(known.engine, &container.id).await?;
            let ports = ports(&container, known.published_host);
            let trouble = attention::trouble(&container, Some(&detail));
            let about = brief::about(&About {
                container: &container,
                detail: &detail,
                trouble: trouble.as_ref(),
                ports: &ports,
                project: project_of(&container),
                engine: &engine_name,
                memory_total: known.memory_total,
                logs: None,
            });
            let names = brief::names(&container, detail.config.image.as_deref());
            Ok(Brief {
                message: String::new(),
                subject: None,
                text: scrub_env(picked, &detail.env(), &keeping(&names)),
                parts: vec![Part {
                    title: container.name(),
                    text: format!("They come from this container's log:\n{about}"),
                }],
                folder: container.compose_working_dir().map(str::to_owned),
            })
        }
        Question::ProjectLogLines(picked, asked) => {
            let project =
                known.projects.iter().find(|it| it.name == asked.name).unwrap_or(asked).clone();
            // Every service's secrets: a line can come from any of them.
            let mut env = Vec::new();
            let mut names = BTreeSet::from([project.name.clone()]);
            for container in project.containers().into_iter().filter(|it| !it.is_one_off()) {
                let detail = detail(known.engine, &container.id).await?;
                env.extend(detail.env());
                names.extend(brief::names(container, detail.config.image.as_deref()));
            }
            let mut about = format!(
                "They come from compose project {}'s logs, each line after its service:\n{}",
                project.name,
                describe_projects(std::slice::from_ref(&project))
            );
            if !project.config_files.is_empty() {
                about += &format!("\nCompose files: {}", project.config_files.join(", "));
            }
            about += &format!("\nEngine: {engine_name}");
            let keeping = keeping(&names);
            Ok(Brief {
                message: String::new(),
                subject: None,
                text: scrub_env(picked, &env, &keeping),
                parts: vec![Part {
                    title: project.name.clone(),
                    text: scrub_env(&about, &env, &keeping),
                }],
                folder: project.working_dir.clone(),
            })
        }
    }
}

fn ports(container: &ContainerSummary, remote_host: Option<&str>) -> Vec<PublishedPort> {
    PublishedPort::of(container.ports.as_deref().unwrap_or_default(), remote_host)
}

/// Each project, its services and their containers, as an agent reads them.
pub fn describe_projects(projects: &[ComposeProject]) -> String {
    if projects.is_empty() {
        return "No compose projects.".into();
    }
    let described: Vec<String> = projects
        .iter()
        .map(|project| {
            let lasting = project.containers().iter().filter(|it| !it.is_one_off()).count();
            let folder =
                project.working_dir.as_ref().map(|it| format!(" in {it}")).unwrap_or_default();
            let mut lines = vec![format!(
                "- {} ({}/{lasting} running){folder}",
                project.name,
                project.running()
            )];
            for service in &project.services {
                let containers: Vec<String> = service
                    .containers
                    .iter()
                    .map(|it| format!("{} {}", it.name(), it.status))
                    .collect();
                let after = if service.depends_on.is_empty() {
                    String::new()
                } else {
                    format!(" (after {})", service.depends_on.join(", "))
                };
                lines.push(format!("  - {}: {}{after}", service.name, containers.join("; ")));
            }
            lines.join("\n")
        })
        .collect();
    described.join("\n")
}
