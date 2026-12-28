//! What Docker's tools say to an agent (Swift's `DockerMCP`'s answers and
//! `DockerAgentScope`): the containers and projects as lines, a container's
//! inspect with its secrets out, an exec's output bounded, the compose line a
//! write runs — and whose each thing is to the agent asking. Pure.

use crate::brief;
use crate::bytes;
use crate::commands;
use crate::compose::ComposeProject;
use crate::detail::ContainerDetail;
use crate::endpoint::Endpoint;
use crate::models::ContainerSummary;
use crate::settings::{self, Current};
use crate::stats::PublishedPort;
use crate::testcontainers;
use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::{masked, scrub_env};
use overterm_settings::visible::displayed;

/// Whose a container or a project is to the agent asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Here,
    /// Compose ran elsewhere: the folder it ran in, as its label says it.
    Elsewhere(String),
    /// No compose label says where it came from.
    Unlabelled,
}

impl Scope {
    /// `checkout`: a real path.
    pub fn of_container(container: &ContainerSummary, checkout: &str) -> Scope {
        let Some(folder) = container.compose_working_dir() else { return Scope::Unlabelled };
        let files: Vec<String> = container
            .label("com.docker.compose.project.config_files")
            .map(|it| it.split(',').filter(|it| !it.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        Scope::of(folder, &files, checkout)
    }

    pub fn of_project(project: &ComposeProject, checkout: &str) -> Scope {
        match project.working_dir.as_deref().filter(|it| !it.is_empty()) {
            Some(folder) => Scope::of(folder, &project.config_files, checkout),
            None => Scope::Unlabelled,
        }
    }

    pub fn of(working_dir: &str, config_files: &[String], checkout: &str) -> Scope {
        // `/` holds everything: no checkout is that.
        if checkout.chars().count() <= 1 {
            return Scope::Elsewhere(working_dir.to_owned());
        }
        let folder = checkout.strip_suffix('/').unwrap_or(checkout);
        let inside = |path: &str| {
            path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
        };
        if inside(working_dir) || config_files.iter().any(|it| inside(it)) {
            Scope::Here
        } else {
            Scope::Elsewhere(working_dir.to_owned())
        }
    }

    /// What a line of the agent's list adds.
    pub fn listed(&self) -> String {
        match self {
            Scope::Here => "this checkout's".into(),
            Scope::Elsewhere(folder) => format!("another checkout's ({folder})"),
            Scope::Unlabelled => "not from this checkout (no compose project)".into(),
        }
    }

    /// What a confirmation's title adds; None for the checkout's own.
    pub fn title_note(&self) -> Option<String> {
        match self {
            Scope::Here => None,
            Scope::Elsewhere(folder) => {
                let trimmed = folder.strip_suffix('/').unwrap_or(folder);
                let last = trimmed.split('/').next_back().unwrap_or(folder);
                Some(format!(" — another checkout's ({})", displayed(last)))
            }
            Scope::Unlabelled => Some(" — not from the agent's checkout".into()),
        }
    }
}

/// The test run a container of Testcontainers' is for, as its line says it.
pub fn test_run(container: &ContainerSummary) -> Option<String> {
    let run = testcontainers::group_id(container)?;
    if testcontainers::is_reaper(container) {
        return Some("Testcontainers' reaper (Ryuk)".into());
    }
    if !run.is_empty() {
        return Some(format!("Testcontainers run {}", run.chars().take(8).collect::<String>()));
    }
    Some(if testcontainers::is_reused(container) {
        "Testcontainers, kept for reuse".into()
    } else {
        "Testcontainers, in no run".into()
    })
}

fn spoken(container: &ContainerSummary, remote_host: Option<&str>) -> Vec<String> {
    let ports = container.ports.as_deref().unwrap_or_default();
    PublishedPort::of(ports, remote_host).iter().map(PublishedPort::spoken).collect()
}

/// `docker_containers`: a line each. `scope` says whose each is; None says nothing.
pub fn describe_containers(
    containers: &[&ContainerSummary],
    remote_host: Option<&str>,
    scope: impl Fn(&ContainerSummary) -> Option<Scope>,
) -> String {
    if containers.is_empty() {
        return "No containers.".into();
    }
    let lines = containers.iter().map(|container| {
        let mut line = format!("- {}: {}, {}", container.name(), container.image, container.status);
        if let Some(project) = container.compose_project() {
            let service = container.compose_service().unwrap_or_default();
            line.push_str(&format!(" — compose {project}/{service}"));
        }
        if let Some(run) = test_run(container) {
            line.push_str(&format!(" — {run}"));
        }
        let ports = spoken(container, remote_host);
        if !ports.is_empty() {
            line.push_str(&format!(" — ports {}", ports.join(", ")));
        }
        if let Some(whose) = scope(container) {
            line.push_str(&format!(" — {}", whose.listed()));
        }
        line
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// `docker_projects`: each project, its services and their containers.
pub fn describe_projects(
    projects: &[ComposeProject],
    scope: impl Fn(&ComposeProject) -> Option<Scope>,
) -> String {
    if projects.is_empty() {
        return "No compose projects.".into();
    }
    let mut lines = Vec::new();
    for project in projects {
        let made = project.containers().iter().filter(|it| !it.is_one_off()).count();
        let mut head = format!("- {} ({}/{made} running)", project.name, project.running());
        if let Some(folder) = &project.working_dir {
            head.push_str(&format!(" in {folder}"));
        }
        if let Some(whose) = scope(project) {
            head.push_str(&format!(" — {}", whose.listed()));
        }
        lines.push(head);
        for service in &project.services {
            let containers: Vec<String> = service
                .containers
                .iter()
                .map(|it| format!("{} {}", it.name(), it.status))
                .collect();
            let mut line = format!("  - {}: {}", service.name, containers.join("; "));
            if !service.depends_on.is_empty() {
                line.push_str(&format!(" (after {})", service.depends_on.join(", ")));
            }
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// `docker_inspect`: what an agent needs of it, its secrets masked.
pub fn describe_inspect(
    container: &ContainerSummary,
    detail: &ContainerDetail,
    remote_host: Option<&str>,
    platform: Option<&str>,
) -> String {
    let mut lines = vec![
        format!("{}: {}", container.name(), container.image),
        format!("State: {}", container.status),
    ];
    if let Some(platform) = platform {
        lines.push(format!("Platform: {platform}"));
    }
    let names = brief::names(container, detail.config.image.as_deref());
    let keeping: Vec<&str> = names.iter().map(String::as_str).collect();
    let env = detail.env();
    let scrub = |text: &str| scrub_env(text, &env, &keeping);
    if let Some(error) = detail.state.error.as_deref().filter(|it| !it.is_empty()) {
        lines.push(format!("Error: {}", scrub(error)));
    }
    if detail.state.oom_killed == Some(true) {
        lines.push("Killed: out of memory".into());
    }
    let limits = Current::of(detail.host_config.as_ref());
    let mut said = Vec::new();
    if limits.memory > 0 {
        said.push(format!("memory {}", bytes::string(limits.memory, true)));
    }
    if let Some(cpus) = limits.cpus() {
        let plural = if cpus == 1.0 { "" } else { "s" };
        said.push(format!("{} CPU{plural}", settings::number(cpus)));
    }
    if !said.is_empty() {
        lines.push(format!("Limits: {}", said.join(", ")));
    }
    if limits.restart != "no" {
        let retries =
            if limits.retries > 0 { format!(":{}", limits.retries) } else { String::new() };
        lines.push(format!("Restart: {}{retries}", limits.restart));
    }
    if let Some(health) = &detail.state.health
        && let Some(status) = &health.status
    {
        let last = health.log.as_ref().and_then(|it| it.last()).and_then(|it| it.output.as_deref());
        let last =
            last.map(|it| format!(" — last check: {}", scrub(it.trim()))).unwrap_or_default();
        lines.push(format!("Health: {status}{last}"));
    }
    let config = &detail.config;
    let words: Vec<String> =
        config.entrypoint.iter().flatten().chain(config.cmd.iter().flatten()).cloned().collect();
    lines.push(format!("Command: {}", scrub(&mask_arguments(&words).join(" "))));
    let ports = spoken(container, remote_host);
    if !ports.is_empty() {
        lines.push(format!("Ports: {}", ports.join(", ")));
    }
    for mount in detail.mounts.iter().flatten() {
        let name = mount.name.clone().or_else(|| mount.source.clone()).unwrap_or_default();
        lines.push(format!("Mount: {name} → {}", mount.destination));
    }
    if let Some(networks) = detail.network_settings.as_ref().and_then(|it| it.networks.as_ref()) {
        let said: Vec<String> = networks
            .iter()
            .map(|(name, it)| format!("{name} {}", it.ip_address.clone().unwrap_or_default()))
            .collect();
        lines.push(format!("Networks: {}", said.join(", ")));
    }
    if !env.is_empty() {
        let said: Vec<String> = env
            .iter()
            .map(|(name, value)| format!("  {}", scrub(&format!("{name}={}", masked(name, value)))))
            .collect();
        lines.push(format!("Env:\n{}", said.join("\n")));
    }
    lines.join("\n")
}

/// How an exec ended, read back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Executed {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i64,
    /// Why the output stops short: past the limit, or the deadline.
    pub cut: Option<String>,
    /// Still running when it was no longer read.
    pub running: bool,
}

/// `docker_exec`'s answer: how it ended — or that it hadn't, and why the
/// reading stopped — then its output, scrubbed and bounded.
pub fn exec_text(result: &Executed, scrub: impl Fn(&str) -> String) -> String {
    let head = if result.running {
        "still running".to_owned()
    } else {
        format!("exit {}", result.exit_code)
    };
    let cut = result.cut.as_ref().map(|it| format!(" — {it}")).unwrap_or_default();
    let mut output = result.stdout.clone();
    if !result.stderr.is_empty() {
        output.push_str(&format!("\nstderr:\n{}", result.stderr));
    }
    format!("{head}{cut}\n{}", bounded(&scrub(&output), MOST))
}

/// The most characters of output an agent reads.
pub const MOST: usize = 60_000;

/// Its last `most` characters — as a person counts them, a flag one — said
/// so, where it is longer.
pub fn bounded(text: &str, most: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation as _;
    let count = text.graphemes(true).count();
    if count <= most {
        return text.to_owned();
    }
    let tail: String = text.graphemes(true).skip(count - most).collect();
    format!("{tail}\n… (the last {most} characters)")
}

/// Why a call is refused: its arguments are wrong, or it is the tool's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Arguments(String),
    Answer(String),
}

/// What `docker_compose` runs: up and rebuild in a tab, the rest named for the
/// tab or the question. `service` narrows it; down takes the whole project.
pub fn compose_command(
    project: &ComposeProject,
    action: &str,
    service: Option<&str>,
    endpoint: Option<&Endpoint>,
    files: Option<&[String]>,
) -> Result<String, Refused> {
    const ACTIONS: [&str; 6] = ["up", "rebuild", "down", "restart", "stop", "start"];
    if !ACTIONS.contains(&action) {
        return Err(Refused::Arguments(format!("“action” is one of {}.", ACTIONS.join(", "))));
    }
    if let Some(service) = service {
        if action == "down" {
            return Err(Refused::Arguments(
                "“service” goes with up, rebuild, restart, stop and start; down takes the whole project.".into(),
            ));
        }
        if !project.services.iter().any(|it| it.name == service) {
            let names: Vec<&str> = project.services.iter().map(|it| it.name.as_str()).collect();
            return Err(Refused::Answer(format!("“service” is one of: {}.", names.join(", "))));
        }
    }
    let verb = match action {
        "up" => "up -d",
        "rebuild" => "up -d --build",
        other => other,
    };
    let services: Vec<String> = service.map(str::to_owned).into_iter().collect();
    Ok(commands::compose(project, verb, &services, &[], endpoint, files))
}
