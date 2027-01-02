//! The pure parts of what an agent is told about a container: what an exit
//! code means, the names a brief says anyway, a health check's durations, its
//! last log lines and its compose service, each scrubbed of the env's
//! secrets and bounded. Swift's `DockerAgentText`.

use std::collections::{BTreeMap, BTreeSet};

use overterm_logs::LogLine;
use overterm_masking::arguments::{is_reference, mask_arguments};
use overterm_masking::names::{
    is_secret, mask, mask_urls, masked as masked_value, redact, scrub_env, values,
};
use serde_json::Value;

use crate::attention::Trouble;
use crate::bytes;
use crate::compose::ComposeProject;
use crate::detail::ContainerDetail;
use crate::models::{ContainerState, ContainerSummary};
use crate::settings::PortBinding;
use crate::stats::PublishedPort;

/// The log lines a failure brings.
pub const LOG_LINES: usize = 80;
/// What goes into a prompt typed into a terminal: bounded.
pub const MAX_LOG_BYTES: usize = 12 << 10;
pub const MAX_SERVICE_BYTES: usize = 8 << 10;
pub const MAX_ENV: usize = 50;
pub const MAX_CHECK_OUTPUT: usize = 2_000;

/// Linux's signal numbers: the container's, not the computer's.
const SIGNALS: [&str; 31] = [
    "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "BUS", "FPE", "KILL", "USR1", "SEGV", "USR2",
    "PIPE", "ALRM", "TERM", "STKFLT", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU", "URG",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "IO", "PWR", "SYS",
];

/// What an exit code means, when it says more than "it failed": the shell's
/// 126 and 127, and 128 + a signal's number.
pub fn exit_meaning(code: i64, out_of_memory: bool) -> Option<String> {
    match code {
        126 => Some("the command couldn't be run (not executable)".to_owned()),
        127 => Some("a command wasn't found (its entrypoint, or one its script ran)".to_owned()),
        129..=159 => {
            let number = code - 128;
            let name = usize::try_from(number - 1)
                .ok()
                .and_then(|at| SIGNALS.get(at))
                .map(|it| format!(" (SIG{it})"))
                .unwrap_or_default();
            let mut meaning = format!("killed by signal {number}{name}");
            match number {
                9 if !out_of_memory => meaning.push_str(", not by the kernel for memory: something killed it (docker kill, or a stop that ran out of time)"),
                11 => meaning.push_str(": it crashed, a segmentation fault"),
                15 => meaning.push_str(", as docker stop asks a process to end"),
                _ => {}
            }
            Some(meaning)
        }
        _ => None,
    }
}

/// What a brief names anyway — the project, the service, the container, its
/// image's repository — kept out of what scrubbing takes out.
pub fn names(container: &ContainerSummary, image: Option<&str>) -> BTreeSet<String> {
    let mut names = BTreeSet::from([container.name()]);
    names.extend(container.compose_project().map(str::to_owned));
    names.extend(container.compose_service().map(str::to_owned));
    for reference in image.into_iter().chain([container.image.as_str()]) {
        // `registry:5000/team/postgres:16@sha256:…` → its path's names.
        let mut repository = reference.split('@').find(|it| !it.is_empty()).unwrap_or(reference);
        if let Some(colon) = repository.rfind(':')
            && !repository[colon..].contains('/')
        {
            repository = &repository[..colon];
        }
        names.insert(repository.to_owned());
        names.extend(repository.split('/').filter(|it| !it.is_empty()).map(str::to_owned));
    }
    names
}

/// Nanoseconds, as a person says them: `30s`, `1.5s`, `2m`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn duration(nanoseconds: i64) -> String {
    let seconds = nanoseconds as f64 / 1_000_000_000.0;
    if seconds >= 60.0 && seconds % 60.0 == 0.0 {
        return format!("{}m", (seconds / 60.0) as i64);
    }
    if seconds == seconds.round() {
        return format!("{}s", seconds as i64);
    }
    format!("{seconds:.1}s")
}

/// At most `bytes` of UTF-8, cut between characters.
pub fn cut(text: &str, bytes: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if text.len() <= bytes {
        return text.to_owned();
    }
    let mut end = 0;
    for (at, character) in text.grapheme_indices(true) {
        if at + character.len() > bytes {
            break;
        }
        end = at + character.len();
    }
    text[..end].to_owned()
}

/// Its last lines, newest last, scrubbed (but `keeping`) — the newest that
/// fit in [`MAX_LOG_BYTES`], saying when earlier ones were left out. The
/// newest alone too long is cut, not dropped: it is the crash. None for none.
pub fn logs(
    lines: &[LogLine],
    env: &[(String, String)],
    keeping: &[&str],
) -> Option<(usize, String)> {
    if lines.is_empty() {
        return None;
    }
    let secrets = values(env, keeping);
    let mut kept: Vec<String> = Vec::new();
    let mut size = 0;
    for line in lines.iter().rev() {
        let mut text = mask_urls(&redact(&line.plain(), &secrets));
        let fits = size + text.len() < MAX_LOG_BYTES;
        if !fits {
            if !kept.is_empty() {
                break;
            }
            text = format!("{} … (line cut)", cut(&text, MAX_LOG_BYTES - 64));
        }
        size += text.len() + 1;
        kept.push(text);
        if !fits {
            break;
        }
    }
    let heading = format!(
        "Its last {} log line{} (newest last, secrets taken out):\n",
        kept.len(),
        if kept.len() == 1 { "" } else { "s" }
    );
    let earlier = if kept.len() < lines.len() { "… earlier lines left out\n" } else { "" };
    kept.reverse();
    Some((kept.len(), format!("{heading}{earlier}{}", kept.join("\n"))))
}

/// The keys whose words are a command: a literal password in one is masked
/// as the inspect's is.
const COMMANDS: [&str; 3] = ["command", "entrypoint", "test"];

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(it) => Some(if *it { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn masked(value: &Value, under: Option<&str>) -> Value {
    let commands = under.is_some_and(|it| COMMANDS.contains(&it));
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (inner, item) in map {
                let text = scalar_text(item).filter(|_| is_secret(inner) && !item.is_null());
                out.insert(
                    inner.clone(),
                    match text {
                        Some(text) => {
                            Value::String(if is_reference(&text) { text } else { mask(&text) })
                        }
                        None => masked(item, Some(inner)),
                    },
                );
            }
            Value::Object(out)
        }
        Value::Array(list) => {
            if commands
                && let Some(words) =
                    list.iter().map(|it| it.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()
            {
                return Value::Array(
                    mask_arguments(&words).iter().map(|it| Value::String(mask_urls(it))).collect(),
                );
            }
            let entries = matches!(under, Some("environment" | "args"));
            Value::Array(
                list.iter()
                    .map(|item| {
                        match item
                            .as_str()
                            .and_then(|entry| entry.split_once('='))
                            .filter(|_| entries)
                        {
                            Some((name, value)) => Value::String(format!(
                                "{name}={}",
                                if is_reference(value) {
                                    value.to_owned()
                                } else {
                                    masked_value(name, value)
                                }
                            )),
                            None => masked(item, None),
                        }
                    })
                    .collect(),
            )
        }
        Value::String(text) if commands => {
            Value::String(mask_urls(&mask_arguments(std::slice::from_ref(text))[0]))
        }
        Value::String(text) => Value::String(mask_urls(text)),
        other => other.clone(),
    }
}

/// Its service of `docker compose config --format json`'s model: a
/// secret-looking key's value masked (a `${VAR}` it names kept), an
/// `environment` or `args` entry by its key, every URL's password; then
/// scrubbed and bounded. None when it isn't there.
pub fn service(
    name: &str,
    config: &[u8],
    env: &[(String, String)],
    keeping: &[&str],
) -> Option<String> {
    let model: Value = serde_json::from_slice(config).ok()?;
    let service = model.as_object()?.get("services")?.as_object()?.get(name)?;
    if !service.is_object() {
        return None;
    }
    let bytes = serde_json::to_vec(&masked(service, None)).ok()?;
    let pretty = crate::engine::pretty_json(&bytes).ok()?;
    let mut text = scrub_env(&pretty, env, keeping);
    if text.len() > MAX_SERVICE_BYTES {
        text = format!("{}\n… the rest left out", cut(&text, MAX_SERVICE_BYTES));
    }
    Some(format!(
        "Its service in the compose file, as Compose reads it (variables as written):\n{text}"
    ))
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|it| !it.is_empty())
}

/// What a container's inspect says, for [`about`].
pub struct About<'a> {
    pub container: &'a ContainerSummary,
    pub detail: &'a ContainerDetail,
    pub trouble: Option<&'a Trouble>,
    /// Its published ports, as the list says them while it runs.
    pub ports: &'a [PublishedPort],
    pub project: Option<&'a ComposeProject>,
    /// `Docker Desktop`, `a remote engine at …`.
    pub engine: &'a str,
    /// The engine's memory.
    pub memory_total: Option<i64>,
    /// How many log lines it wrote, when they were read.
    pub logs: Option<usize>,
}

/// What is always sent: what the container is and how it ended, a line
/// each, a line only when there is something to say. Scrubbed where a secret
/// can be — the error, the command, the health check and its output, the
/// env's values; names, paths and states are said as they are.
pub fn about(it: &About<'_>) -> String {
    let (container, detail) = (it.container, it.detail);
    let env = detail.env();
    let kept = names(container, detail.config.image.as_deref());
    let keeping: Vec<&str> = kept.iter().map(String::as_str).collect();
    let secrets = values(&env, &keeping);
    let scrubbed = |text: &str| redact(text, &secrets);
    let mut lines: Vec<String> = Vec::new();
    let mut head = format!("Container {}", container.name());
    if let Some(project) = container.compose_project() {
        head += &format!(" — compose project {project}");
        if let Some(service) = container.compose_service() {
            head += &format!(", service {service}");
        }
    }
    lines.push(head);
    let image = non_empty(detail.config.image.as_deref()).unwrap_or(&container.image);
    lines.push(format!("Image: {image}"));

    let state = &detail.state;
    let kind = container.container_state();
    let code = container.exit_code().or_else(|| {
        matches!(kind, ContainerState::Exited | ContainerState::Dead | ContainerState::Restarting)
            .then_some(state.exit_code)
            .flatten()
    });
    lines.push(format!("State: {}", state_line(container, detail, it.trouble, code)));
    let out_of_memory = state.oom_killed == Some(true);
    if let Some(code) = code
        && code != 0
        && let Some(meaning) = exit_meaning(code, out_of_memory)
    {
        lines.push(format!("Exit {code}: {meaning}."));
    }
    let host = detail.host_config.as_ref();
    let limit = host.and_then(|it| it.memory).unwrap_or(0);
    if out_of_memory {
        let mut line = "Out of memory: the kernel killed it (OOMKilled).".to_owned();
        if limit > 0 {
            line += &format!(" Memory limit {}.", bytes::string(limit, true));
        } else if let Some(total) = it.memory_total.filter(|it| *it > 0) {
            line += &format!(
                " No memory limit of its own; the engine has {}.",
                bytes::string(total, true)
            );
        }
        lines.push(line);
    } else if limit > 0 {
        lines.push(format!("Memory limit {}.", bytes::string(limit, true)));
    }
    let restarts = detail.restart_count.unwrap_or(0);
    let policy = host.and_then(|it| it.restart_policy.as_ref());
    let policy_name = non_empty(policy.and_then(|it| it.name.as_deref())).filter(|it| *it != "no");
    if restarts > 0 || policy_name.is_some() {
        let mut said = format!("Restarts: {restarts}");
        if let Some(name) = policy_name {
            let most = policy.and_then(|it| it.maximum_retry_count).unwrap_or(0);
            let most = if most > 0 { format!(", at most {most}") } else { String::new() };
            said += &format!(" (restart policy {name}{most})");
        }
        lines.push(said);
    }
    if let Some(error) = non_empty(state.error.as_deref().map(str::trim)) {
        lines.push(format!("Error: {}", scrubbed(error)));
    }

    if let Some(health) = &state.health
        && let Some(status) = non_empty(health.status.as_deref())
        && status != "none"
    {
        let streak = health.failing_streak.unwrap_or(0);
        let failing =
            format!("{streak} failed check{} in a row", if streak == 1 { "" } else { "s" });
        if matches!(kind, ContainerState::Running | ContainerState::Paused) {
            let more = if streak > 0 { format!(", {failing}") } else { String::new() };
            lines.push(format!("Health: {status}{more}"));
        } else if streak > 0 {
            // Stopped, the engine says unhealthy whatever the checks said.
            lines.push(format!("Health: {failing} before it stopped"));
        }
    }
    if let Some(check) = &detail.config.healthcheck
        && let Some(test) = check.test.as_ref().filter(|it| !it.is_empty())
        && test.as_slice() != ["NONE"]
    {
        let mut options = Vec::new();
        if let Some(every) = check.interval.filter(|it| *it > 0) {
            options.push(format!("every {}", duration(every)));
        }
        if let Some(timeout) = check.timeout.filter(|it| *it > 0) {
            options.push(format!("timeout {}", duration(timeout)));
        }
        if let Some(retries) = check.retries.filter(|it| *it > 0) {
            options.push(format!("{retries} retr{}", if retries == 1 { "y" } else { "ies" }));
        }
        if let Some(start) = check.start_period.filter(|it| *it > 0) {
            options.push(format!("start period {}", duration(start)));
        }
        let said = mask_arguments(test).join(" ");
        let options =
            if options.is_empty() { String::new() } else { format!(" ({})", options.join(", ")) };
        lines.push(format!("Health check: {}{options}", scrubbed(&said)));
    }
    if let Some(probe) = state.health.as_ref().and_then(|it| it.log.as_ref()?.last())
        && let Some(output) = non_empty(probe.output.as_deref().map(str::trim))
    {
        use unicode_segmentation::UnicodeSegmentation;
        let shown = if output.graphemes(true).count() > MAX_CHECK_OUTPUT {
            format!("{} …", output.graphemes(true).take(MAX_CHECK_OUTPUT).collect::<String>())
        } else {
            output.to_owned()
        };
        let exit = probe.exit_code.map(|it| format!(" (exit {it})")).unwrap_or_default();
        lines.push(format!("Last check{exit}: {}", scrubbed(&shown)));
    }

    let words: Vec<String> = detail
        .config
        .entrypoint
        .iter()
        .flatten()
        .chain(detail.config.cmd.iter().flatten())
        .cloned()
        .collect();
    let command = mask_arguments(&words).join(" ");
    if !command.is_empty() {
        lines.push(format!("Command: {}", scrubbed(&command)));
    }
    if let Some(folder) = non_empty(detail.config.working_dir.as_deref()) {
        lines.push(format!("Working dir: {folder}"));
    }
    if let Some(user) = non_empty(detail.config.user.as_deref()) {
        lines.push(format!("User: {user}"));
    }
    // The list's ports exist only while it runs; stopped, what it publishes
    // is its bindings — the very thing a port conflict is.
    let empty = BTreeMap::new();
    let bindings = host.and_then(|it| it.port_bindings.as_ref()).unwrap_or(&empty);
    if !it.ports.is_empty() {
        let said: Vec<String> = it.ports.iter().map(PublishedPort::spoken).collect();
        lines.push(format!("Ports: {}", said.join(", ")));
    } else {
        let planned: Vec<String> = bindings
            .iter()
            .flat_map(|(key, list)| list.iter().flatten().map(move |it| spoken(it, key)))
            .collect();
        if !planned.is_empty() {
            lines.push(format!("Ports it publishes when it runs: {}", planned.join(", ")));
        }
    }
    let mut published: BTreeSet<String> =
        it.ports.iter().map(|it| format!("{}/{}", it.container_port, it.proto)).collect();
    published.extend(bindings.keys().cloned());
    let exposed: Vec<&String> = detail
        .config
        .exposed_ports
        .iter()
        .flat_map(|it| it.keys())
        .filter(|it| !published.contains(*it))
        .collect();
    if !exposed.is_empty() && host.and_then(|it| it.publish_all_ports) != Some(true) {
        let exposed: Vec<&str> = exposed.iter().map(|it| it.as_str()).collect();
        lines.push(format!("Exposed, not published: {}", exposed.join(", ")));
    }
    let mounts: Vec<String> = detail
        .mounts
        .iter()
        .flatten()
        .map(|mount| {
            let from = mount.name.as_deref().or(mount.source.as_deref()).unwrap_or("?");
            let read_only = if mount.rw == Some(false) { " (read-only)" } else { "" };
            format!("{from} → {}{read_only}", mount.destination)
        })
        .collect();
    if !mounts.is_empty() {
        lines.push(format!("Mounts: {}", mounts.join("; ")));
    }
    if let Some(networks) = detail.network_settings.as_ref().and_then(|it| it.networks.as_ref())
        && !networks.is_empty()
    {
        let said: Vec<String> = networks
            .iter()
            .map(|(name, it)| match non_empty(it.ip_address.as_deref()) {
                Some(address) => format!("{name} ({address})"),
                None => name.clone(),
            })
            .collect();
        lines.push(format!("Networks: {}", said.join(", ")));
    }

    if let Some(project) = it.project {
        let service = project
            .services
            .iter()
            .find(|it| Some(it.name.as_str()) == container.compose_service());
        if let Some(waits) = service.map(|it| &it.depends_on).filter(|it| !it.is_empty()) {
            lines.push(format!("Waits for: {}", waits.join(", ")));
        }
        let others: Vec<String> = project
            .containers()
            .into_iter()
            .filter(|it| !it.is_one_off() && it.id != container.id)
            .map(|it| {
                let name = it.compose_service().map_or_else(|| it.name(), str::to_owned);
                format!("{name} {}", it.status)
            })
            .collect();
        if !others.is_empty() {
            lines.push(format!("Other services: {}", others.join("; ")));
        }
    }
    let files: Vec<String> = match it.project {
        Some(project) => project.config_files.clone(),
        None => container
            .label("com.docker.compose.project.config_files")
            .map(|it| it.split(',').filter(|it| !it.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default(),
    };
    let folder = match it.project {
        Some(project) => project.working_dir.clone(),
        None => container.compose_working_dir().map(str::to_owned),
    };
    if !files.is_empty() {
        let run = folder.map(|it| format!(" — run in {it}")).unwrap_or_default();
        lines.push(format!("Compose files: {}{run}", files.join(", ")));
    } else if let Some(folder) = folder {
        lines.push(format!("Compose folder: {folder}"));
    }
    lines.push(format!("Engine: {}", it.engine));
    if it.logs == Some(0) {
        lines.push("It wrote no log lines.".into());
    }
    if !env.is_empty() {
        let mut said: Vec<String> = env
            .iter()
            .take(MAX_ENV)
            .map(|(key, value)| format!("  {key}={}", scrubbed(&masked_value(key, value))))
            .collect();
        if env.len() > MAX_ENV {
            said.push(format!("  … {} more", env.len() - MAX_ENV));
        }
        lines.push(format!("Env:\n{}", said.join("\n")));
    }
    mask_urls(&lines.join("\n"))
}

/// A binding as `HostIp:HostPort→port`: `3000→3000`, `127.0.0.1:5432→5432`,
/// `a port the engine picks→9229`.
fn spoken(binding: &PortBinding, key: &str) -> String {
    let (port, proto) = match key.split_once('/') {
        Some((port, proto)) if proto != "tcp" => (port, format!("/{proto}")),
        Some((port, _)) => (port, String::new()),
        None => (key, String::new()),
    };
    let address =
        non_empty(binding.host_ip.as_deref()).filter(|it| !matches!(*it, "0.0.0.0" | "::"));
    let host = match non_empty(binding.host_port.as_deref()) {
        Some(port) => format!("{}{port}", address.map(|it| format!("{it}:")).unwrap_or_default()),
        None => format!(
            "{}a port the engine picks",
            address.map(|it| format!("{it}, ")).unwrap_or_default()
        ),
    };
    format!("{host}→{port}{proto}")
}

fn state_line(
    container: &ContainerSummary,
    detail: &ContainerDetail,
    trouble: Option<&Trouble>,
    code: Option<i64>,
) -> String {
    let finished =
        non_empty(detail.state.finished_at.as_deref()).filter(|it| !it.starts_with("0001"));
    match container.container_state() {
        ContainerState::Exited => format!(
            "exited{}{}",
            code.map(|it| format!(" ({it})")).unwrap_or_default(),
            finished.map(|it| format!(" at {it}")).unwrap_or_default()
        ),
        ContainerState::Restarting => match trouble {
            Some(Trouble::Restarting(Some(exit))) => format!("restarting — last exit {exit}"),
            _ => format!(
                "restarting{}",
                code.map(|it| format!(" — last exit {it}")).unwrap_or_default()
            ),
        },
        ContainerState::Running => "running".into(),
        ContainerState::Created => "created, never started".into(),
        ContainerState::Dead => {
            format!("dead{}", code.map(|it| format!(" ({it})")).unwrap_or_default())
        }
        _ => container.state.clone(),
    }
}
