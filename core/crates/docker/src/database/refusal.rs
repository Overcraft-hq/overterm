//! Why a container gives no connection (`DatabaseRefusal`): one sentence
//! that names the container and what to do, with the steps the page can take
//! itself; and where a server listens inside, as it was started
//! (`DatabasePort`).

use overterm_database::connection::Kind as DatabaseKind;

use super::and_list;
use super::client::ClientKind;
use super::guess::{spoken, title};
use crate::models::{ContainerState, ContainerSummary};

/// The flags each kind's server takes its port by.
fn flags(kind: DatabaseKind) -> &'static [&'static str] {
    match kind {
        DatabaseKind::Postgres => &["-p", "--port"],
        DatabaseKind::Mysql | DatabaseKind::Mariadb => &["-P", "--port"],
        DatabaseKind::Redis | DatabaseKind::Mongodb => &["--port"],
        DatabaseKind::Prometheus => &["--web.listen-address"],
        DatabaseKind::S3 => &["--address"],
        _ => &[],
    }
}

/// The port its command names — `-p 5433`, `--port=5433`, `-c port=5433`,
/// `--address :9100`, within `sh -c "…"` too — or None.
pub fn started_port(kind: DatabaseKind, command: &[String]) -> Option<i64> {
    let words: Vec<&str> = command.iter().flat_map(|it| it.split_whitespace()).collect();
    let mut found = None;
    for (index, word) in words.iter().enumerate() {
        for flag in flags(kind) {
            if word == flag && index + 1 < words.len() {
                found = number(words[index + 1]).or(found);
            } else if let Some(value) = word.strip_prefix(&format!("{flag}=")) {
                found = number(value).or(found);
            }
        }
        if kind == DatabaseKind::Postgres
            && (word.starts_with("port=") || word.starts_with("-cport="))
        {
            found = word.split('=').rfind(|it| !it.is_empty()).and_then(number).or(found);
        }
    }
    found
}

/// `5433`, `:9100`, `0.0.0.0:9090` → its port.
fn number(text: &str) -> Option<i64> {
    let last = text.split(':').rfind(|it| !it.is_empty())?;
    let digits = last.strip_prefix(['+', '-']).unwrap_or(last);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    last.parse::<i64>().ok().filter(|it| (1..=65_535).contains(it))
}

/// What a port a database's image serves besides the client's speaks, and
/// what the client speaks instead.
pub fn other_port(kind: DatabaseKind, port: i64) -> Option<String> {
    Some(match (kind, port) {
        (DatabaseKind::Clickhouse, 9000 | 9440) => {
            format!("{port} is its native protocol's, and Overterm speaks its HTTP.")
        }
        (DatabaseKind::Neo4j, 7687) => "7687 is Bolt's, and Overterm speaks its HTTP API.".into(),
        (DatabaseKind::Rabbitmq, 5672 | 5671) => {
            format!("{port} is AMQP's, and Overterm speaks its management API.")
        }
        (DatabaseKind::Mysql, 33060) => "33060 is its X Protocol's.".into(),
        (DatabaseKind::S3, 9001) => "9001 is its console's, a web page.".into(),
        _ => return None,
    })
}

/// Why a container gives no connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No kind the panel speaks — with the client it has all the same
    /// (Cassandra, SQL Server).
    NotADatabase(Option<ClientKind>),
    NotRunning(ContainerState),
    /// Its port inside isn't published; `instead`: those that are.
    NotPublished {
        kind: DatabaseKind,
        port: i64,
        instead: Vec<i64>,
    },
    /// On a network that publishes no port: the host's, another container's, none.
    Network {
        mode: String,
        kind: DatabaseKind,
        port: i64,
    },
    /// Published on a remote host's own loopback only.
    HostLoopback {
        kind: DatabaseKind,
        port: i64,
        host: String,
    },
}

/// What can be done about it from where it is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    Unpause,
    /// Its own client, in the container.
    Client(ClientKind),
    /// A line for its service in the compose file, to the clipboard: that
    /// file is the repository's, and never written here.
    CopyPorts(String),
}

impl Step {
    pub fn title(&self) -> String {
        match self {
            Step::Start => "Start".into(),
            Step::Unpause => "Unpause".into(),
            Step::Client(kind) => format!("Open {}", kind.program()),
            Step::CopyPorts(_) => "Copy ports: Line".into(),
        }
    }
}

impl Refusal {
    /// The sentence. `place`: where a published port would be — this Mac, or
    /// a remote engine's host. `keys`: said on Docker's own page or panel,
    /// whose keys it may name.
    pub fn said(
        &self,
        container: &ContainerSummary,
        client: Option<ClientKind>,
        place: &str,
        keys: bool,
    ) -> String {
        let name = container.name();
        let inside = client
            .map(|it| format!(" Or press q: {} runs in the container itself.", it.program()))
            .unwrap_or_default();
        match self {
            Refusal::NotADatabase(other) => {
                let running = container.container_state() == ContainerState::Running;
                let own = other
                    .filter(|_| running)
                    .map(|it| format!(" {} opens in its container with q.", it.program()))
                    .unwrap_or_default();
                let spoken: Vec<String> = spoken().into_iter().map(str::to_owned).collect();
                format!(
                    "{name} isn't a database the Database client speaks.{own} It knows a container of these by its image: {}.",
                    and_list(&spoken)
                )
            }
            Refusal::NotRunning(state) => match (state, keys) {
                (ContainerState::Paused, false) => {
                    format!("{name} is paused, so its database doesn't answer.")
                }
                (ContainerState::Restarting, false) => format!(
                    "{name} keeps restarting, so its database can't be reached: its log says why."
                ),
                (ContainerState::Removing, _) => format!("Docker is removing {name}."),
                (_, false) => format!("{name} isn't running, so its database can't be reached."),
                (ContainerState::Paused, true) => format!(
                    "{name} is paused, so its database doesn't answer: unpause it (p), then open it again."
                ),
                (ContainerState::Restarting, true) => format!(
                    "{name} keeps restarting, so its database can't be reached: its log says why (l)."
                ),
                (_, true) => format!(
                    "{name} isn't running, so its database can't be reached: start it (s), then open it again."
                ),
            },
            Refusal::NotPublished { kind, port, instead } => {
                let mut said = format!(
                    "{} listens on {port} in {name}, and that port isn't published on {place}",
                    title(*kind)
                );
                if !instead.is_empty() {
                    let numbers: Vec<String> = instead.iter().map(i64::to_string).collect();
                    let verb = if instead.len() == 1 { "is" } else { "are" };
                    said += &format!(" — only {} {verb}", and_list(&numbers));
                }
                said += ".";
                if let Some(other) = instead.iter().find_map(|it| other_port(*kind, *it)) {
                    let mut chars = other.chars();
                    let first = chars.next().map(|it| it.to_uppercase().collect::<String>());
                    said += &format!(" {}{}", first.unwrap_or_default(), chars.as_str());
                }
                // Only the images that have the plugin turned on answer there.
                if *kind == DatabaseKind::Rabbitmq {
                    said += " The official image has that API only with a -management tag.";
                }
                if let Some(line) = line(container, *port, instead) {
                    let place =
                        if instead.is_empty() { line } else { format!("{line} under its ports:") };
                    said += &format!(
                        " In its compose file, give the service {} {place}, then up again.",
                        container.compose_service().unwrap_or("")
                    );
                } else {
                    said += &format!(" Run it again with -p {port}:{port}.");
                }
                said + &inside
            }
            Refusal::Network { mode, kind, port } => {
                let title = title(*kind);
                match mode.as_str() {
                    "host" => format!(
                        "{name} is on the host's own network, where Docker publishes no port: connect to {title} on the host's port {port} with New Connection… in the Database panel.{inside}"
                    ),
                    "none" => format!(
                        "{name} has no network, so its {title} can't be reached from outside it.{inside}"
                    ),
                    _ => format!(
                        "{name} shares another container's network: {title}'s port, {port}, is published by that container, not by this one.{inside}"
                    ),
                }
            }
            Refusal::HostLoopback { kind, port, host } => {
                let how = if kind.uses_server() {
                    "publish it on every address, or reach the engine over ssh"
                } else {
                    "publish it on every address"
                };
                format!(
                    "{name} publishes {} only to {host} itself (127.0.0.1:{port} there), out of this Mac's reach: {how}.{inside}",
                    title(*kind)
                )
            }
        }
    }

    pub fn steps(&self, container: &ContainerSummary, client: Option<ClientKind>) -> Vec<Step> {
        let inside: Vec<Step> = client.map(Step::Client).into_iter().collect();
        match self {
            Refusal::NotRunning(ContainerState::Paused) => vec![Step::Unpause],
            Refusal::NotRunning(ContainerState::Exited | ContainerState::Created) => {
                vec![Step::Start]
            }
            Refusal::NotRunning(_) => Vec::new(),
            Refusal::NotADatabase(other) => other
                .filter(|_| container.container_state() == ContainerState::Running)
                .map(Step::Client)
                .into_iter()
                .collect(),
            Refusal::NotPublished { port, instead, .. } => {
                let mut steps = inside;
                steps.extend(line(container, *port, instead).map(Step::CopyPorts));
                steps
            }
            Refusal::Network { .. } | Refusal::HostLoopback { .. } => inside,
        }
    }
}

/// The compose file's line that publishes `port` — one more entry for a
/// service with ports already; None for a container that is no compose
/// service.
fn line(container: &ContainerSummary, port: i64, instead: &[i64]) -> Option<String> {
    if container.compose_project().is_none()
        || container.compose_service().is_none()
        || container.is_one_off()
    {
        return None;
    }
    Some(if instead.is_empty() {
        format!("ports: [\"{port}:{port}\"]")
    } else {
        format!("- \"{port}:{port}\"")
    })
}
