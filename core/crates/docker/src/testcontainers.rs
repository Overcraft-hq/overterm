//! A test run's containers, found by their labels as Ryuk finds them. Every
//! library marks what it starts `org.testcontainers=true`, with its language
//! and version; the session's key is the library's own. Ryuk, the reaper,
//! carries no session where Java and Python start it, and is named after the
//! session instead: `testcontainers-ryuk-<session>`, Go's `reaper_<session>`.

use std::collections::{BTreeMap, HashMap};

use crate::models::{
    ContainerState, ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary,
};

pub const MARKER: &str = "org.testcontainers";
pub const SESSION_LABELS: [&str; 3] = [
    "org.testcontainers.sessionId",
    "org.testcontainers.session-id",
    "org.testcontainers.resource-reaper-session",
];
pub const LANG_LABEL: &str = "org.testcontainers.lang";
pub const VERSION_LABEL: &str = "org.testcontainers.version";
/// What a container kept for reuse carries: Java's, Node's, .NET's.
pub const REUSE_LABELS: [&str; 3] = [
    "org.testcontainers.hash",
    "org.testcontainers.container-hash",
    "org.testcontainers.reuse-hash",
];
pub const REAPER_NAME_PREFIXES: [&str; 2] = ["testcontainers-ryuk-", "reaper_"];

/// `testcontainers/ryuk:0.14.0`, from Docker Hub or a mirror of it, by tag
/// or digest.
pub fn is_ryuk_image(image: &str) -> bool {
    let mut name = image;
    if let Some(at) = name.find('@') {
        name = &name[..at];
    }
    // A tag is after the last slash; a colon before it is a registry's port.
    if let Some(colon) = name.rfind(':')
        && name.rfind('/').is_none_or(|slash| colon > slash)
    {
        name = &name[..colon];
    }
    let lower = name.to_lowercase();
    lower == "testcontainers/ryuk" || lower.ends_with("/testcontainers/ryuk")
}

fn label<'a>(container: &'a ContainerSummary, key: &str) -> Option<&'a str> {
    container.label(key).map(String::as_str)
}

/// Ryuk: by Go's labels, its image, or its name (a custom image).
pub fn is_reaper(container: &ContainerSummary) -> bool {
    label(container, "org.testcontainers.ryuk") == Some("true")
        || label(container, "org.testcontainers.reaper") == Some("true")
        || is_ryuk_image(&container.image)
        || container.name().starts_with("testcontainers-ryuk-")
}

pub fn is_member(container: &ContainerSummary) -> bool {
    label(container, MARKER).is_some_and(|it| it.to_lowercase() == "true") || is_reaper(container)
}

pub fn is_reused(container: &ContainerSummary) -> bool {
    REUSE_LABELS.iter().any(|key| label(container, key).is_some_and(|it| !it.is_empty()))
}

/// The session a container's or a network's labels say.
pub fn session_in(labels: Option<&BTreeMap<String, String>>) -> Option<&str> {
    let labels = labels?;
    SESSION_LABELS
        .iter()
        .find_map(|key| labels.get(*key).filter(|it| !it.is_empty()))
        .map(String::as_str)
}

/// Its labels' session, else, for Ryuk, the one its name says.
pub fn session_of(container: &ContainerSummary) -> Option<String> {
    if let Some(session) = session_in(container.labels.as_ref()) {
        return Some(session.to_owned());
    }
    if !is_reaper(container) {
        return None;
    }
    let name = container.name();
    REAPER_NAME_PREFIXES.iter().find_map(|prefix| {
        name.strip_prefix(prefix).filter(|rest| !rest.is_empty()).map(str::to_owned)
    })
}

/// Which run's block it goes in: its session, "" for one of Testcontainers'
/// in none, None for one that isn't Testcontainers'.
pub fn group_id(container: &ContainerSummary) -> Option<String> {
    is_member(container).then(|| session_of(container).unwrap_or_default())
}

/// One test run's containers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// A UUID from Java, Node, Python and .NET, a hash from Go. Empty for the
    /// containers in no session — kept for reuse.
    pub id: String,
    /// By when they were made, then name; Ryuk last.
    pub containers: Vec<ContainerSummary>,
}

impl Session {
    /// The test's own containers, Ryuk left out.
    pub fn members(&self) -> Vec<&ContainerSummary> {
        self.containers.iter().filter(|it| !is_reaper(it)).collect()
    }

    pub fn reaper(&self) -> Option<&ContainerSummary> {
        self.containers.iter().find(|it| is_reaper(it))
    }

    fn first_label(&self, key: &str) -> Option<&str> {
        self.containers.iter().find_map(|it| label(it, key).filter(|value| !value.is_empty()))
    }

    /// `java`, `go`, `node`, `python`, `dotnet`.
    pub fn lang(&self) -> Option<&str> {
        self.first_label(LANG_LABEL)
    }

    pub fn version(&self) -> Option<&str> {
        self.first_label(VERSION_LABEL)
    }

    /// When its first container was made.
    pub fn started(&self) -> i64 {
        self.containers.iter().map(|it| it.created).min().unwrap_or(0)
    }

    pub fn running(&self) -> usize {
        self.members().iter().filter(|it| it.container_state() == ContainerState::Running).count()
    }

    /// No session, and every one of it kept for reuse.
    pub fn reused(&self) -> bool {
        let members = self.members();
        self.id.is_empty() && !members.is_empty() && members.iter().all(|it| is_reused(it))
    }

    pub fn short_id(&self) -> String {
        self.id.chars().take(8).collect()
    }

    /// What its row says after "Testcontainers": the library, the run.
    pub fn subtitle(&self) -> String {
        let run = if self.reused() {
            "reused".to_owned()
        } else if self.id.is_empty() {
            "no session".to_owned()
        } else {
            self.short_id()
        };
        let mut parts: Vec<String> = self.lang().map(str::to_owned).into_iter().collect();
        parts.push(run);
        parts.join(" · ")
    }
}

fn order(a: &ContainerSummary, b: &ContainerSummary) -> std::cmp::Ordering {
    is_reaper(a)
        .cmp(&is_reaper(b))
        .then(a.created.cmp(&b.created))
        .then_with(|| a.name().cmp(&b.name()))
}

/// Testcontainers' containers taken out, a run each — the newest run first,
/// those in no run last — and the rest as they came.
pub fn sessions(containers: &[ContainerSummary]) -> (Vec<Session>, Vec<ContainerSummary>) {
    let mut by_session: HashMap<String, Vec<ContainerSummary>> = HashMap::new();
    let mut rest = Vec::new();
    for container in containers {
        match group_id(container) {
            Some(id) => by_session.entry(id).or_default().push(container.clone()),
            None => rest.push(container.clone()),
        }
    }
    let mut sessions: Vec<Session> = by_session
        .into_iter()
        .map(|(id, mut containers)| {
            containers.sort_by(order);
            Session { id, containers }
        })
        .collect();
    sessions.sort_by(|a, b| {
        a.id.is_empty()
            .cmp(&b.id.is_empty())
            .then(b.started().cmp(&a.started()))
            .then_with(|| a.id.cmp(&b.id))
    });
    (sessions, rest)
}

fn labelled<'a, T>(
    session: &str,
    resources: &'a [T],
    labels: impl Fn(&T) -> Option<&BTreeMap<String, String>>,
) -> Vec<&'a T> {
    if session.is_empty() {
        return Vec::new();
    }
    resources.iter().filter(|it| session_in(labels(it)) == Some(session)).collect()
}

/// The networks a run made, labelled with its session.
pub fn networks<'a>(session: &str, networks: &'a [NetworkSummary]) -> Vec<&'a NetworkSummary> {
    labelled(session, networks, |it| it.labels.as_ref())
}

/// Its volumes, found the same way.
pub fn volumes<'a>(session: &str, volumes: &'a [VolumeSummary]) -> Vec<&'a VolumeSummary> {
    labelled(session, volumes, |it| it.labels.as_ref())
}

/// The images it built from a Dockerfile.
pub fn images<'a>(session: &str, images: &'a [ImageSummary]) -> Vec<&'a ImageSummary> {
    labelled(session, images, |it| it.labels.as_ref())
}
