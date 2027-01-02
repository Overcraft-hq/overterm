//! Each worktree's stack on ports of its own: what an Up of a checkout's
//! stack would run into, and what Up on Free Ports does about it — which
//! ports go where, under which name, written as an override file in
//! Overterm's folder (never the repository's).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::compose::{ComposeConfig, ComposeProject, relative};
use crate::models::ContainerSummary;
use crate::stats::PublishedPort;

/// A host port by protocol: what one bind takes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PortKey {
    pub port: i64,
    pub proto: String,
}

/// A host port Up on Free Ports moved.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PortMove {
    pub service: String,
    pub target: i64,
    pub proto: String,
    pub from: i64,
    pub to: i64,
}

impl PortMove {
    /// `web 8080 → 18080`, `/udp` when it isn't TCP.
    pub fn label(&self) -> String {
        let proto = if self.proto == "tcp" { String::new() } else { format!("/{}", self.proto) };
        format!("{} {} → {}{proto}", self.service, self.from, self.to)
    }
}

/// Who holds a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Another container publishes it.
    Container {
        id: String,
        name: String,
        project: Option<String>,
        folder: Option<String>,
    },
    /// A process in one of the window's tabs listens on it.
    Tab {
        title: String,
        process: String,
    },
    /// Something else on this computer does.
    Process {
        pid: i32,
        command: String,
    },
    Unknown,
}

impl Holder {
    /// As the question says it; `home` written as `~`.
    pub fn text(&self, home: Option<&str>) -> String {
        match self {
            Holder::Container { name, project, folder, .. } => {
                let whose = project
                    .as_ref()
                    .map(|project| {
                        let place = folder
                            .as_ref()
                            .map(|it| format!(" in {}", relative(it, None, home)))
                            .unwrap_or_default();
                        format!(" — compose project {project}{place}")
                    })
                    .unwrap_or_default();
                format!("{name} publishes it{whose}.")
            }
            Holder::Tab { title, process } => {
                format!("{process} listens on it, in the tab “{title}”.")
            }
            Holder::Process { pid, command } => {
                format!("{command} (pid {pid}) listens on it, outside Overterm's tabs.")
            }
            Holder::Unknown => "Something else holds it.".to_owned(),
        }
    }
}

/// A port a stack wants that something holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub service: String,
    pub port: i64,
    pub proto: String,
    pub holder: Holder,
}

/// What an Up would run into, and what Up on Free Ports would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortPlan {
    /// The name the files give the project…
    pub file_name: String,
    /// …and the one it would run as.
    pub name: String,
    /// Another checkout's folder, when its stack has the files' name.
    pub name_holder: Option<String>,
    pub moves: Vec<PortMove>,
    /// Taken ports of services this Up starts: what makes it ask.
    pub blocking: Vec<Conflict>,
    /// Taken ports with no free one near.
    pub unmovable: Vec<Conflict>,
    /// The project's own volumes, new (empty) under another name.
    pub own_volumes: Vec<String>,
    /// Services with a `container_name`.
    pub fixed_names: Vec<String>,
}

/// What the plan is made from, besides the files.
pub struct PlanInput<'a> {
    pub active: &'a HashSet<String>,
    pub taken: &'a HashMap<PortKey, Holder>,
    pub is_free: &'a dyn Fn(i64, &str) -> bool,
    pub reserved: &'a HashSet<i64>,
    pub keep: &'a [PortMove],
    pub name: &'a str,
    pub name_holder: Option<&'a str>,
}

fn starts(profiles: &[String], active: &HashSet<String>) -> bool {
    profiles.is_empty() || active.contains("*") || profiles.iter().any(|it| active.contains(it))
}

impl PortPlan {
    pub fn needs_asking(&self) -> bool {
        !self.blocking.is_empty() || self.name_holder.is_some()
    }

    /// Whether an override would change anything.
    pub fn changes(&self) -> bool {
        !self.moves.is_empty() || self.name != self.file_name
    }

    /// Every host port of every service: the move already made while its
    /// `to` is free and no other override has it, else as written while it
    /// isn't taken, else the first free candidate no other override has and
    /// the files don't want themselves.
    pub fn make(config: &ComposeConfig, input: &PlanInput<'_>) -> PortPlan {
        let mut wanted: HashSet<PortKey> = HashSet::new();
        for service in &config.services {
            for port in &service.ports {
                if let Some(host) = port.host_port() {
                    wanted.insert(PortKey { port: host, proto: port.proto.clone() });
                }
            }
        }
        let mut chosen: HashMap<PortKey, i64> = HashMap::new();
        let mut stays: HashSet<PortKey> = HashSet::new();
        let mut used: HashSet<PortKey> = HashSet::new();
        let mut moves = Vec::new();
        let mut blocking = Vec::new();
        let mut unmovable = Vec::new();
        for service in &config.services {
            let starts = starts(&service.profiles, input.active);
            let mut seen: HashSet<PortKey> = HashSet::new();
            for port in &service.ports {
                let Some(from) = port.host_port() else { continue };
                let key = PortKey { port: from, proto: port.proto.clone() };
                if !seen.insert(key.clone()) {
                    continue;
                }
                let made = |to: i64| PortMove {
                    service: service.name.clone(),
                    target: port.target,
                    proto: port.proto.clone(),
                    from,
                    to,
                };
                let conflict = |holder: &Holder| Conflict {
                    service: service.name.clone(),
                    port: from,
                    proto: port.proto.clone(),
                    holder: holder.clone(),
                };
                if let Some(to) = chosen.get(&key) {
                    moves.push(made(*to));
                    if let Some(holder) = input.taken.get(&key)
                        && starts
                    {
                        blocking.push(conflict(holder));
                    }
                    continue;
                }
                let available = |to: i64, used: &HashSet<PortKey>| {
                    let candidate = PortKey { port: to, proto: port.proto.clone() };
                    !wanted.contains(&candidate)
                        && !used.contains(&candidate)
                        && (input.is_free)(to, &port.proto)
                };
                if !stays.contains(&key)
                    && let Some(kept) = input.keep.iter().find(|it| {
                        it.service == service.name
                            && it.proto == port.proto
                            && it.from == from
                            && it.target == port.target
                    })
                    && !input.reserved.contains(&kept.to)
                    && available(kept.to, &used)
                {
                    chosen.insert(key.clone(), kept.to);
                    used.insert(PortKey { port: kept.to, proto: port.proto.clone() });
                    moves.push(made(kept.to));
                    continue;
                }
                let Some(holder) = input.taken.get(&key) else {
                    stays.insert(key);
                    continue;
                };
                if starts {
                    blocking.push(conflict(holder));
                }
                if stays.contains(&key) {
                    continue;
                }
                match candidates(from)
                    .into_iter()
                    .find(|it| !input.reserved.contains(it) && available(*it, &used))
                {
                    Some(to) => {
                        chosen.insert(key.clone(), to);
                        used.insert(PortKey { port: to, proto: port.proto.clone() });
                        moves.push(made(to));
                    }
                    None => {
                        stays.insert(key);
                        unmovable.push(conflict(holder));
                    }
                }
            }
        }
        let fixed_names = config
            .services
            .iter()
            .filter(|it| it.container_name.is_some() && starts(&it.profiles, input.active))
            .map(|it| it.name.clone())
            .collect();
        PortPlan {
            file_name: config.name.clone(),
            name: input.name.to_owned(),
            name_holder: input.name_holder.map(str::to_owned),
            moves,
            blocking,
            unmovable,
            own_volumes: if input.name == config.name {
                Vec::new()
            } else {
                config.project_volumes()
            },
            fixed_names,
        }
    }

    /// A kept override against the files as they are now, nothing looked at.
    pub fn refreshed(project: &str, moves: &[PortMove], config: &ComposeConfig) -> PortPlan {
        let free = |_: i64, _: &str| true;
        PortPlan::make(
            config,
            &PlanInput {
                active: &HashSet::new(),
                taken: &HashMap::new(),
                is_free: &free,
                reserved: &HashSet::new(),
                keep: moves,
                name: project,
                name_holder: None,
            },
        )
    }
}

/// Where a taken port may go: 10,000 up at a time below the ephemeral range,
/// then the next hundred.
pub fn candidates(port: i64) -> Vec<i64> {
    let mut list: Vec<i64> =
        (1..=4).map(|step| port + step * 10_000).filter(|it| *it <= 49_151).collect();
    let top = (port + 100).min(65_535);
    if port < top {
        list.extend(port + 1..=top);
    }
    list
}

/// A project name as Compose makes one.
pub fn slug(text: &str) -> String {
    let mut result = String::new();
    for character in text.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            result.push(character);
        } else if !result.ends_with('-') {
            result.push('-');
        }
    }
    result.trim_start_matches(['-', '_']).to_owned()
}

fn last_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// The name it runs as: the one it runs as already, else its files' —
/// unless another checkout's stack has that; then the worktree folder's.
pub fn project_name(
    file_name: &str,
    folder: &str,
    running: Option<&str>,
    projects: &[ComposeProject],
    reserved: &BTreeMap<String, String>,
) -> (String, Option<String>) {
    if let Some(running) = running {
        return (running.to_owned(), None);
    }
    let holding = |name: &str| -> Option<String> {
        if let Some(other) =
            projects.iter().find(|it| it.name == name && it.working_dir.as_deref() != Some(folder))
        {
            return Some(
                other
                    .working_dir
                    .clone()
                    .unwrap_or_else(|| "a folder Compose didn't say".to_owned()),
            );
        }
        reserved.get(name).cloned()
    };
    let Some(holder) = holding(file_name) else { return (file_name.to_owned(), None) };
    let last = slug(last_component(folder));
    let base = if last.starts_with(file_name) { last } else { format!("{file_name}-{last}") };
    let mut name = base.clone();
    let mut number = 2;
    while (holding(&name).is_some() || name == file_name) && number <= 100 {
        name = format!("{base}-{number}");
        number += 1;
    }
    (name, Some(holder))
}

/// `!override` came in Docker Compose 2.24.4.
pub fn supports_override(version: &str) -> bool {
    let text = version.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let leading: String = text.chars().take_while(|it| it.is_ascii_digit() || *it == '.').collect();
    let parts: Vec<i64> =
        leading.split('.').filter(|it| !it.is_empty()).map(|it| it.parse().unwrap_or(0)).collect();
    if parts.is_empty() {
        return false;
    }
    let mut three = parts;
    three.extend([0, 0, 0]);
    three.truncate(3);
    three.as_slice() >= [2, 24, 4].as_slice()
}

/// The profiles that start: `.env`'s `COMPOSE_PROFILES` and the ones given.
pub fn active_profiles(dot_env: &BTreeMap<String, String>, extra: &[String]) -> HashSet<String> {
    let listed = dot_env.get("COMPOSE_PROFILES").map_or("", String::as_str);
    listed
        .split(',')
        .filter(|it| !it.is_empty())
        .map(|it| it.trim_matches([' ', '\t']).to_owned())
        .filter(|it| !it.is_empty())
        .chain(extra.iter().cloned())
        .collect()
}

/// JSON-quoted (YAML's double quotes), `$` doubled.
fn quoted(text: &str) -> String {
    serde_json::to_string(&text.replace('$', "$$")).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The override file: the name, and each moved service's ports in full
/// under `!override`.
pub fn override_yaml(plan: &PortPlan, config: &ComposeConfig, folder: &str) -> String {
    let place = folder
        .split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .collect::<Vec<_>>()
        .join(" ");
    let mut lines = vec![
        format!("# Overterm: {place}'s stack on ports of its own (Up on Free Ports)."),
        "# Written again before each Up from Overterm; the project's “Back to the File's Ports” removes it.".to_owned(),
        "# Nothing of it is in the repository.".to_owned(),
        format!("name: {}", quoted(&plan.name)),
    ];
    let moved: HashSet<&str> = plan.moves.iter().map(|it| it.service.as_str()).collect();
    if !moved.is_empty() {
        lines.push("services:".to_owned());
    }
    let mut services: Vec<_> =
        config.services.iter().filter(|it| moved.contains(it.name.as_str())).collect();
    services.sort_by(|a, b| a.name.cmp(&b.name));
    for service in services {
        lines.push(format!("  {}:", quoted(&service.name)));
        lines.push("    ports: !override".to_owned());
        for port in &service.ports {
            let moved_to = plan
                .moves
                .iter()
                .find(|it| {
                    it.service == service.name
                        && it.proto == port.proto
                        && Some(it.from) == port.host_port()
                })
                .map(|it| it.to.to_string());
            lines.push(format!("      - target: {}", port.target));
            if let Some(published) = moved_to.or_else(|| port.published.clone()) {
                lines.push(format!("        published: {}", quoted(&published)));
            }
            if let Some(host_ip) = &port.host_ip {
                lines.push(format!("        host_ip: {}", quoted(host_ip)));
            }
            lines.push(format!("        protocol: {}", quoted(&port.proto)));
            if let Some(mode) = &port.mode {
                lines.push(format!("        mode: {}", quoted(mode)));
            }
            if let Some(name) = &port.name {
                lines.push(format!("        name: {}", quoted(name)));
            }
            if let Some(app) = &port.app_protocol {
                lines.push(format!("        app_protocol: {}", quoted(app)));
            }
        }
    }
    lines.join("\n") + "\n"
}

fn port_text(number: i64, proto: &str) -> String {
    if proto == "tcp" { number.to_string() } else { format!("{number}/{proto}") }
}

/// What an Up changed of the ports kept for a stack, a phrase each.
pub fn changes(kept: &[PortMove], now: &[PortMove], config: &ComposeConfig) -> Vec<String> {
    let same = |a: &PortMove, b: &PortMove| {
        a.service == b.service && a.target == b.target && a.proto == b.proto && a.from == b.from
    };
    let mut said = Vec::new();
    for moved in now {
        let before = kept.iter().find(|it| same(it, moved));
        if before.map(|it| it.to) == Some(moved.to) {
            continue;
        }
        said.push(format!(
            "{} {} was taken — it is on {} now",
            moved.service,
            port_text(before.map_or(moved.from, |it| it.to), &moved.proto),
            moved.to
        ));
    }
    for old in kept {
        if now.iter().any(|it| same(it, old)) {
            continue;
        }
        let asked = config.services.iter().any(|service| {
            service.name == old.service
                && service.ports.iter().any(|it| {
                    it.host_port() == Some(old.from)
                        && it.target == old.target
                        && it.proto == old.proto
                })
        });
        if asked {
            said.push(format!(
                "{} is back on {}: {} is taken",
                old.service,
                port_text(old.from, &old.proto),
                old.to
            ));
        }
    }
    said
}

/// What the sheet asks before an Up that would run into another checkout's
/// stack.
pub fn question(plan: &PortPlan, home: Option<&str>) -> (String, String) {
    let title = match (plan.blocking.len(), &plan.name_holder) {
        (0, _) => format!("“{}” is another checkout's stack", plan.file_name),
        (1, None) => {
            format!("{}'s port {} is taken", plan.blocking[0].service, plan.blocking[0].port)
        }
        (count, None) => format!("{count} of the stack's ports are taken"),
        _ => "This stack would run into another checkout's".to_owned(),
    };
    let port = |conflict: &Conflict| port_text(conflict.port, &conflict.proto);
    let mut lines: Vec<String> = plan
        .blocking
        .iter()
        .map(|it| format!("{} ({}): {}", port(it), it.service, it.holder.text(home)))
        .collect();
    if let Some(holder) = &plan.name_holder {
        lines.push(format!(
            "“{}” runs in {}: up as written would replace its containers with this checkout's.",
            plan.file_name,
            relative(holder, None, home)
        ));
    }
    if !plan.fixed_names.is_empty() {
        let names = plan.fixed_names.join(", ");
        lines.push(if plan.fixed_names.len() == 1 {
            format!("{names} keeps container_name, so it can't run beside the other stack's either way.")
        } else {
            format!("{names} keep container_name, so they can't run beside the other stack's either way.")
        });
    }
    lines.push(String::new());
    let mut offer = "Up on Free Ports runs it".to_owned();
    if plan.name != plan.file_name {
        offer.push_str(&format!(" as “{}”", plan.name));
    }
    if !plan.moves.is_empty() {
        offer.push_str(&format!(
            " on {}",
            plan.moves.iter().map(PortMove::label).collect::<Vec<_>>().join(", ")
        ));
    }
    lines.push(format!(
        "{offer} — an override in Overterm's folder, not in the repository, which every Up from Overterm uses until you take it back."
    ));
    if !plan.own_volumes.is_empty() {
        lines.push(format!(
            "Its volumes are its own under that name ({}): their data starts empty.",
            plan.own_volumes.join(", ")
        ));
    }
    for conflict in &plan.unmovable {
        lines.push(format!(
            "No free port near {} for {}: it stays as written.",
            port(conflict),
            conflict.service
        ));
    }
    (title, lines.join("\n"))
}

fn publishes(container: &ContainerSummary, key: &PortKey) -> bool {
    PublishedPort::of(container.ports.as_deref().unwrap_or_default(), None)
        .iter()
        .any(|it| it.host_port == key.port && it.proto == key.proto)
}

/// Who holds the ports a stack wants: the other stacks' containers, then
/// this computer (`is_bound`, the bind probe).
pub fn taken(
    wanted: &[PortKey],
    containers: &[ContainerSummary],
    own: impl Fn(&ContainerSummary) -> bool,
    is_bound: impl Fn(i64, &str) -> bool,
) -> HashMap<PortKey, Holder> {
    let mut taken = HashMap::new();
    for key in wanted {
        if taken.contains_key(key) {
            continue;
        }
        let publishing: Vec<&ContainerSummary> = containers
            .iter()
            .filter(|it| it.container_state().is_up() && publishes(it, key))
            .collect();
        if let Some(other) = publishing.iter().find(|it| !own(it)) {
            taken.insert(
                key.clone(),
                Holder::Container {
                    id: other.id.clone(),
                    name: other.name(),
                    project: other.compose_project().map(str::to_owned),
                    folder: other.compose_working_dir().map(str::to_owned),
                },
            );
        } else if publishing.is_empty() && is_bound(key.port, &key.proto) {
            taken.insert(key.clone(), Holder::Unknown);
        }
    }
    taken
}

/// Whether a port can be given to the stack.
pub fn is_free(
    port: i64,
    proto: &str,
    containers: &[ContainerSummary],
    own: impl Fn(&ContainerSummary) -> bool,
    is_bound: impl Fn(i64, &str) -> bool,
) -> bool {
    let key = PortKey { port, proto: proto.to_owned() };
    let publishing: Vec<&ContainerSummary> = containers
        .iter()
        .filter(|it| it.container_state().is_up() && publishes(it, &key))
        .collect();
    if publishing.iter().any(|it| !own(it)) {
        return false;
    }
    !publishing.is_empty() || !is_bound(port, proto)
}

/// Whether something on this computer holds `port`: a bind of it refused on
/// the wildcard or loopback address of either family. The probe's socket
/// is closed at once.
pub fn is_bound(port: i64, proto: &str) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
    let Ok(port) = u16::try_from(port) else { return false };
    if port == 0 {
        return false;
    }
    let addresses: [SocketAddr; 4] = [
        (Ipv4Addr::UNSPECIFIED, port).into(),
        (Ipv4Addr::LOCALHOST, port).into(),
        (Ipv6Addr::UNSPECIFIED, port).into(),
        (Ipv6Addr::LOCALHOST, port).into(),
    ];
    addresses.iter().any(|address| {
        let refused = |error: std::io::Error| error.kind() == std::io::ErrorKind::AddrInUse;
        if proto == "udp" {
            UdpSocket::bind(address).err().is_some_and(refused)
        } else {
            TcpListener::bind(address).err().is_some_and(refused)
        }
    })
}

/// `compose -f <base>… --profile * config --format json`: what a stack
/// would publish, every profile's, as Compose reads the checkout's files.
pub fn config_arguments(base: &[String]) -> Vec<String> {
    let mut words = vec!["compose".to_owned()];
    for file in base {
        words.extend(["-f".to_owned(), file.clone()]);
    }
    words.extend(["--profile", "*", "config", "--format", "json"].map(str::to_owned));
    words
}
