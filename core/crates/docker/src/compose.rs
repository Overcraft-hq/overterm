//! Compose projects: as their containers' labels describe them, and as
//! `docker compose config --format json` makes one of a checkout's files
//! before it runs. The files are the repository's: nothing here writes one.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::models::{ContainerState, ContainerSummary, is_blank};

/// A port as the compose file publishes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConfigPort {
    /// The host's port, as Compose writes it (`"8080"`, a range); None when
    /// it publishes none.
    pub published: Option<String>,
    pub target: i64,
    pub proto: String,
    /// The host address it binds, when not every one.
    pub host_ip: Option<String>,
    /// `host`, swarm's; None for Compose's own, `ingress`.
    pub mode: Option<String>,
    pub name: Option<String>,
    pub app_protocol: Option<String>,
}

impl ConfigPort {
    pub fn label(&self) -> String {
        let published = self.published.as_ref().map(|it| format!("{it}→")).unwrap_or_default();
        let proto = if self.proto == "tcp" { String::new() } else { format!("/{}", self.proto) };
        format!("{published}{}{proto}", self.target)
    }

    /// The one host port it publishes; None for a range or none.
    pub fn host_port(&self) -> Option<i64> {
        self.published.as_deref().and_then(swift_int)
    }
}

/// A named volume as Compose resolved it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigVolume {
    pub name: Option<String>,
    pub external: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigService {
    pub name: String,
    /// None when it is built and not tagged.
    pub image: Option<String>,
    /// The folder it is built from, absolute (or a git URL).
    pub build_context: Option<String>,
    pub depends_on: Vec<String>,
    pub profiles: Vec<String>,
    pub ports: Vec<ConfigPort>,
    /// The containers `up` makes of it.
    pub replicas: i64,
    pub container_name: Option<String>,
    /// It has a `develop.watch` of its own.
    pub watched: bool,
}

impl ConfigService {
    /// What it runs, as a row says it: its image, the folder it is built
    /// from, the services it waits for.
    pub fn summary(&self, folder: Option<&str>, home: Option<&str>) -> String {
        let mut parts = Vec::new();
        if let Some(image) = &self.image {
            parts.push(image.clone());
        }
        if let Some(context) = &self.build_context {
            parts.push(format!("built from {}", relative(context, folder, home)));
        }
        if !self.depends_on.is_empty() {
            parts.push(format!("after {}", self.depends_on.join(", ")));
        }
        parts.join(" · ")
    }
}

/// A checkout's compose project as Compose makes it of the files. Only what
/// a list shows and what a stack's own ports need is kept — never
/// `environment`, `env_file`, `secrets`, `configs` or `labels`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeConfig {
    pub name: String,
    /// By name.
    pub services: Vec<ConfigService>,
    /// By their key in the files.
    pub volumes: BTreeMap<String, ConfigVolume>,
}

/// Swift's `Int(text)`: digits, a sign perhaps, nothing else.
pub(crate) fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// What `as? Int` takes from Foundation's JSON: a whole number, a boolean as
/// 0 or 1.
fn as_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            (float.fract() == 0.0 && float.abs() < 9.2e18).then_some(float as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

/// `as? Bool`: a boolean, or the numbers 0 and 1.
fn as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(_) => match as_int(value) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// `number(_:)`: a whole number, or a text that is one.
fn number(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    as_int(value).or_else(|| value.as_str().and_then(swift_int))
}

fn text(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_owned)
}

/// `as? [String]`: every element a string, else nothing.
fn texts(value: Option<&Value>) -> Option<Vec<String>> {
    value?.as_array()?.iter().map(|it| it.as_str().map(str::to_owned)).collect()
}

/// Why Compose's answer wasn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAProject;

impl std::fmt::Display for NotAProject {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Compose's answer isn't a project.")
    }
}

impl std::error::Error for NotAProject {}

impl ComposeConfig {
    /// Leaves env files' contents out of the answer (Compose 2.35 and later).
    pub const NO_ENV_RESOLUTION: &str = "--no-env-resolution";

    /// What `docker compose config` is asked for the list: JSON. Profiles
    /// before the command, as Compose takes them.
    pub fn arguments(profiles: &[String]) -> Vec<String> {
        let mut out = vec!["compose".to_owned()];
        for profile in profiles {
            out.push("--profile".to_owned());
            out.push(profile.clone());
        }
        out.extend(["config", "--format", "json"].map(str::to_owned));
        out
    }

    /// Compose before 2.35 doesn't know the flag: asked again without it.
    pub fn lacks_env_resolution(stderr: &str) -> bool {
        stderr.contains("unknown flag: --no-env-resolution")
    }

    /// The volumes named after the project (`shop_data`), by key.
    pub fn project_volumes(&self) -> Vec<String> {
        self.volumes
            .iter()
            .filter(|(key, volume)| {
                !volume.external && volume.name.as_deref() == Some(&format!("{}_{key}", self.name))
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// What Compose answered, read for what a list shows and nothing else.
    pub fn parse(output: &str) -> Result<ComposeConfig, NotAProject> {
        let start = output.find('{').ok_or(NotAProject)?;
        let json: Map<String, Value> =
            serde_json::from_str(&output[start..]).map_err(|_| NotAProject)?;
        let name = json
            .get("name")
            .and_then(Value::as_str)
            .filter(|it| !it.is_empty())
            .ok_or(NotAProject)?;
        let mut services: Vec<ConfigService> = json
            .get("services")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| {
                value.as_object().map(|service| Self::service(name, service))
            })
            .collect();
        services.sort_by(|a, b| a.name.cmp(&b.name));
        let volumes = json
            .get("volumes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(key, value)| {
                let volume = value.as_object();
                (
                    key.clone(),
                    ConfigVolume {
                        name: text(volume.and_then(|it| it.get("name"))),
                        external: volume
                            .and_then(|it| it.get("external"))
                            .and_then(as_bool)
                            .unwrap_or(false),
                    },
                )
            })
            .collect();
        Ok(ComposeConfig { name: name.to_owned(), services, volumes })
    }

    fn service(name: &str, json: &Map<String, Value>) -> ConfigService {
        let build = match json.get("build") {
            Some(Value::Object(build)) => text(build.get("context")),
            other => text(other),
        };
        let mut depends_on = match json.get("depends_on") {
            Some(Value::Object(map)) => map.keys().cloned().collect(),
            other => texts(other).unwrap_or_default(),
        };
        depends_on.sort();
        let ports = json
            .get("ports")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|value| {
                let port = value.as_object()?;
                let target = number(port.get("target"))?;
                let published = text(port.get("published"))
                    .or_else(|| number(port.get("published")).map(|it| it.to_string()));
                let mode = text(port.get("mode"));
                Some(ConfigPort {
                    published: published.filter(|it| !it.is_empty()),
                    target,
                    proto: text(port.get("protocol")).unwrap_or_else(|| "tcp".to_owned()),
                    host_ip: text(port.get("host_ip")).filter(|it| !it.is_empty()),
                    mode: mode.filter(|it| it != "ingress"),
                    name: text(port.get("name")),
                    app_protocol: text(port.get("app_protocol")),
                })
            })
            .collect();
        let deploy = json.get("deploy").and_then(Value::as_object);
        let watch = json
            .get("develop")
            .and_then(Value::as_object)
            .and_then(|it| it.get("watch"))
            .and_then(Value::as_array);
        ConfigService {
            name: name.to_owned(),
            image: text(json.get("image")),
            build_context: build,
            depends_on,
            profiles: texts(json.get("profiles")).unwrap_or_default(),
            ports,
            replicas: number(deploy.and_then(|it| it.get("replicas")))
                .or_else(|| number(json.get("scale")))
                .unwrap_or(1),
            container_name: text(json.get("container_name")),
            watched: watch.is_some_and(|it| !it.is_empty()),
        }
    }

    /// The project before it runs: its services have no containers.
    pub fn project(&self, folder: &str) -> ComposeProject {
        ComposeProject {
            name: self.name.clone(),
            working_dir: Some(folder.to_owned()),
            config_files: Vec::new(),
            services: self
                .services
                .iter()
                .map(|service| ComposeService {
                    project: self.name.clone(),
                    name: service.name.clone(),
                    containers: Vec::new(),
                    depends_on: service.depends_on.clone(),
                    spec: Some(service.clone()),
                })
                .collect(),
            planned: true,
        }
    }

    /// What Compose said when it couldn't, in its own words: its warnings
    /// left out, `msg="…"` unwrapped, three lines at most. `status` -1 is a
    /// run that didn't answer in time.
    pub fn message(status: i32, stderr: &str) -> String {
        if status == -1 {
            return "docker compose config didn't answer in time.".to_owned();
        }
        let lines: Vec<String> = swift_lines(stderr)
            .filter(|line| !line.contains("level=warning"))
            .filter_map(|line| {
                let mut text = line.to_owned();
                if let Some(at) = text.find("msg=\"") {
                    text = text[at + 5..].to_owned();
                    if text.ends_with('"') {
                        text.pop();
                    }
                    text = text.replace("\\\"", "\"");
                }
                let text = text.trim_matches(is_blank);
                (!text.is_empty()).then(|| text.to_owned())
            })
            .collect();
        if lines.is_empty() {
            return format!("docker compose config failed ({status}).");
        }
        lines.into_iter().take(3).collect::<Vec<_>>().join("\n")
    }

    /// `docker compose config`'s YAML with what it filled in from the
    /// variables taken out again: in `environment` and a build's `args`, a
    /// secret-looking variable's value masked and a URL's password; anywhere
    /// else, each of `secrets` and of the secret values found.
    pub fn masked(yaml: &str, secrets: &[String]) -> String {
        let mut lines: Vec<String> = Vec::new();
        let mut block: Option<usize> = None;
        let mut entry: Option<(usize, bool)> = None;
        let mut found: Vec<String> = Vec::new();
        for line in yaml.split('\n') {
            let indent = line.chars().take_while(|it| *it == ' ').count();
            let body = line[indent..].trim_matches(is_blank);
            if let Some(open) = block
                && !body.is_empty()
                && indent <= open
            {
                block = None;
                entry = None;
            }
            if block.is_some() && !body.is_empty() {
                let pad = " ".repeat(indent);
                if let Some((last, secret)) = entry
                    && indent > last
                {
                    lines.push(if secret {
                        format!("{pad}{}", overterm_masking::names::mask(body))
                    } else {
                        line.to_owned()
                    });
                    continue;
                }
                let (text, secret, value) = masked_entry(body);
                if secret
                    && let Some(value) = value
                    && value.chars().count() >= 4
                {
                    found.push(value);
                }
                entry = Some((indent, secret));
                lines.push(format!("{pad}{text}"));
                continue;
            }
            if body == "environment:" || body == "args:" {
                block = Some(indent);
            }
            lines.push(line.to_owned());
        }
        let mut values: Vec<String> = secrets.to_vec();
        values.extend(found);
        redact(&lines.join("\n"), &values)
    }

    /// The compose files, their overrides and `COMPOSE_FILE`'s, and `.env`.
    pub fn is_compose_input(name: &str) -> bool {
        name == ".env"
            || name.ends_with(".env")
            || name.ends_with(".yaml")
            || name.ends_with(".yml")
    }

    /// Whether FSEvents' paths include the folder itself — a change among
    /// its own entries, not deeper. `/var` and `/tmp` are `/private`'s.
    pub fn touches(paths: &[String], folder: &str) -> bool {
        paths.iter().any(|path| {
            let mut path = path.clone();
            while path.chars().count() > 1 && path.ends_with('/') {
                path.pop();
            }
            if path.starts_with("/var/") || path.starts_with("/tmp/") {
                path = format!("/private{path}");
            }
            path == folder
        })
    }
}

/// Swift's `split(whereSeparator: \.isNewline)`, empty pieces left out:
/// `\r\n` is one separator.
fn swift_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|it| !it.is_empty())
}

/// One `KEY: value` (or `- KEY=value`) of an `environment` or `args`.
fn masked_entry(body: &str) -> (String, bool, Option<String>) {
    use overterm_masking::names::{is_secret, masked};
    if body.starts_with("- ")
        && let Some(equals) = body.find('=')
        && equals >= 2
    {
        let key = body[2..equals].trim_matches(is_blank);
        let value = &body[equals + 1..];
        return (format!("- {key}={}", masked(key, value)), is_secret(key), Some(value.to_owned()));
    }
    let colon = match body.find(": ") {
        Some(at) => Some((at, at + 2)),
        None if body.ends_with(':') => body.rfind(':').map(|at| (at, at + 1)),
        None => None,
    };
    let Some((start, end)) = colon else { return (body.to_owned(), false, None) };
    let mut key = &body[..start];
    if let Some(quote) = key.chars().next()
        && (quote == '"' || quote == '\'')
        && key.chars().count() >= 2
        && key.ends_with(quote)
    {
        key = &key[1..key.len() - 1];
    }
    let secret = is_secret(key);
    let mut value = body[end..].trim_matches(is_blank);
    if value.is_empty()
        || value == "null"
        || value == "~"
        || value.starts_with('|')
        || value.starts_with('>')
    {
        return (body.to_owned(), secret, None);
    }
    let mut quote = "";
    if let Some(first) = value.chars().next()
        && (first == '"' || first == '\'')
        && value.chars().count() >= 2
        && value.ends_with(first)
    {
        quote = &value[..1];
        value = &value[1..value.len() - 1];
    }
    let masked_value = masked(key, value);
    if masked_value == value {
        return (body.to_owned(), secret, Some(value.to_owned()));
    }
    (format!("{}{quote}{masked_value}{quote}", &body[..end]), secret, Some(value.to_owned()))
}

/// Each of `values` taken out of `text` where it stands on its own — not
/// inside a longer word.
pub fn redact(text: &str, values: &[String]) -> String {
    let mut values: Vec<&String> = values.iter().collect();
    values.sort_by_key(|it| std::cmp::Reverse(it.chars().count()));
    let mut text = text.to_owned();
    for value in values {
        let mask = overterm_masking::names::mask(value);
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        let word = |it: char| it.is_ascii_alphanumeric() || it == '_';
        while !value.is_empty()
            && let Some(found) = text[at..].find(value.as_str())
        {
            let start = at + found;
            let end = start + value.len();
            let before = text[..start].chars().next_back();
            let after = text[end..].chars().next();
            if before.is_some_and(word) || after.is_some_and(word) {
                let next = start + text[start..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&text[at..next]);
                at = next;
                continue;
            }
            out.push_str(&text[at..start]);
            out.push_str(&mask);
            at = end;
        }
        out.push_str(&text[at..]);
        text = out;
    }
    text
}

/// A build folder as a row says it: `./api` inside the checkout, the home
/// folder as `~`.
pub fn relative(path: &str, folder: Option<&str>, home: Option<&str>) -> String {
    let tilde = |path: &str| -> String {
        if let Some(home) = home.filter(|it| it.len() > 1) {
            let home = home.trim_end_matches('/');
            if path == home {
                return "~".to_owned();
            }
            if let Some(rest) = path.strip_prefix(home).filter(|rest| rest.starts_with('/')) {
                return format!("~{rest}");
            }
        }
        path.to_owned()
    };
    let Some(folder) = folder.filter(|it| !it.is_empty()) else { return tilde(path) };
    let base = folder.strip_suffix('/').unwrap_or(folder);
    if path == base {
        return "./".to_owned();
    }
    if let Some(rest) = path.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')) {
        return format!("./{rest}");
    }
    tilde(path)
}

/// A compose project as its containers' labels describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeProject {
    pub name: String,
    /// Where `compose up` ran, as Compose resolved it.
    pub working_dir: Option<String>,
    pub config_files: Vec<String>,
    pub services: Vec<ComposeService>,
    /// Made from a checkout's compose files before any of its containers
    /// exist.
    pub planned: bool,
}

/// Every container up, some, none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectStatus {
    Running,
    Partial,
    Stopped,
}

impl ComposeProject {
    pub fn containers(&self) -> Vec<&ContainerSummary> {
        self.services.iter().flat_map(|it| &it.containers).collect()
    }

    pub fn running(&self) -> usize {
        self.containers()
            .iter()
            .filter(|it| it.container_state() == ContainerState::Running)
            .count()
    }

    /// The containers it is made of, one-offs left out — for a project before
    /// it runs, the ones `up` would make.
    pub fn expected(&self) -> i64 {
        if self.planned {
            return self
                .services
                .iter()
                .map(|it| it.spec.as_ref().map_or(1, |spec| spec.replicas))
                .sum();
        }
        self.containers().iter().filter(|it| !it.is_one_off()).count() as i64
    }

    pub fn status(&self) -> ProjectStatus {
        let lasting: Vec<_> = self.containers().into_iter().filter(|it| !it.is_one_off()).collect();
        let up = lasting.iter().filter(|it| it.container_state().is_up()).count();
        if up == 0 {
            ProjectStatus::Stopped
        } else if up == lasting.len() {
            ProjectStatus::Running
        } else {
            ProjectStatus::Partial
        }
    }

    /// Something wrong in it: exited non-zero, unhealthy, dead, or left
    /// `created`.
    pub fn failing(&self) -> Vec<&ContainerSummary> {
        self.containers()
            .into_iter()
            .filter(|it| {
                let state = it.container_state();
                !it.is_one_off()
                    && (it.health_status().as_deref() == Some("unhealthy")
                        || state == ContainerState::Dead
                        || it.exit_code().is_some_and(|code| code != 0)
                        || state == ContainerState::Created)
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeService {
    pub project: String,
    pub name: String,
    /// Its replicas by container number, `compose run`'s one-offs after.
    pub containers: Vec<ContainerSummary>,
    /// The services it waits for (`com.docker.compose.depends_on`).
    pub depends_on: Vec<String>,
    /// What the compose files say of it, for a project before it runs.
    pub spec: Option<ConfigService>,
}

/// The names `docker compose` looks for at a folder's top, in its order.
pub const COMPOSE_FILE_NAMES: [&str; 4] =
    ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"];
/// The override it adds to the first of them found.
pub const OVERRIDE_FILE_NAMES: [&str; 4] = [
    "compose.override.yml",
    "compose.override.yaml",
    "docker-compose.override.yml",
    "docker-compose.override.yaml",
];

/// `db:service_started:false,cache:service_healthy:true` → db, cache.
pub fn dependencies(label: Option<&str>) -> Vec<String> {
    label
        .unwrap_or("")
        .split(',')
        .filter(|it| !it.is_empty())
        .filter_map(|part| part.split(':').find(|it| !it.is_empty()).map(str::to_owned))
        .collect()
}

fn container_number(container: &ContainerSummary) -> i64 {
    container.label("com.docker.compose.container-number").and_then(|it| swift_int(it)).unwrap_or(0)
}

/// The projects among the containers, and the containers in none.
pub fn group(containers: &[ContainerSummary]) -> (Vec<ComposeProject>, Vec<ContainerSummary>) {
    let mut by_project: BTreeMap<String, Vec<ContainerSummary>> = BTreeMap::new();
    let mut loose = Vec::new();
    for container in containers {
        match container.compose_project() {
            Some(project) => {
                by_project.entry(project.to_owned()).or_default().push(container.clone())
            }
            None => loose.push(container.clone()),
        }
    }
    let projects = by_project
        .into_iter()
        .map(|(name, members)| {
            let mut by_service: HashMap<String, Vec<ContainerSummary>> = HashMap::new();
            for member in &members {
                let service =
                    member.compose_service().map(str::to_owned).unwrap_or_else(|| member.name());
                by_service.entry(service).or_default().push(member.clone());
            }
            let mut services: Vec<ComposeService> = by_service
                .into_iter()
                .map(|(service, mut containers)| {
                    containers.sort_by(|a, b| {
                        a.is_one_off()
                            .cmp(&b.is_one_off())
                            .then(container_number(a).cmp(&container_number(b)))
                            .then(a.created.cmp(&b.created))
                    });
                    let depends_on = dependencies(
                        containers
                            .iter()
                            .find_map(|it| it.label("com.docker.compose.depends_on"))
                            .map(String::as_str),
                    );
                    ComposeService {
                        project: name.clone(),
                        name: service,
                        containers,
                        depends_on,
                        spec: None,
                    }
                })
                .collect();
            services.sort_by(|a, b| a.name.cmp(&b.name));
            // The newest container says where the project is now.
            let newest =
                members.iter().reduce(|kept, it| if it.created > kept.created { it } else { kept });
            let files = newest
                .and_then(|it| it.label("com.docker.compose.project.config_files"))
                .map_or("", String::as_str);
            ComposeProject {
                name,
                working_dir: newest.and_then(|it| it.compose_working_dir()).map(str::to_owned),
                config_files: files
                    .split(',')
                    .filter(|it| !it.is_empty())
                    .map(str::to_owned)
                    .collect(),
                services,
                planned: false,
            }
        })
        .collect();
    loose.sort_by_key(|it| it.name());
    (projects, loose)
}

/// Whether a project from labels takes the place of a checkout's project
/// before it runs: it has its name, or it was made from the same compose
/// file under another.
pub fn replaces(project: &ComposeProject, planned: &ComposeProject) -> bool {
    if project.name == planned.name {
        return true;
    }
    let Some(folder) = &planned.working_dir else { return false };
    let base = folder.strip_suffix('/').unwrap_or(folder);
    if project.config_files.is_empty() {
        return project.working_dir.as_deref() == Some(base);
    }
    let files: HashSet<String> =
        COMPOSE_FILE_NAMES.iter().map(|name| format!("{base}/{name}")).collect();
    project.config_files.iter().any(|it| files.contains(it))
}

/// The projects a checkout holds: run in it or below it, or from a compose
/// file in it. `checkout` is a real path.
pub fn projects_in<'a>(projects: &'a [ComposeProject], checkout: &str) -> Vec<&'a ComposeProject> {
    if checkout.chars().count() <= 1 {
        return Vec::new();
    }
    let folder = checkout.strip_suffix('/').unwrap_or(checkout);
    let inside = |path: &str| {
        path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
    };
    projects
        .iter()
        .filter(|project| {
            project.working_dir.as_deref().is_some_and(inside)
                || project.config_files.iter().any(|it| inside(it))
        })
        .collect()
}
