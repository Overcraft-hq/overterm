//! What the Engine API answers, as far as Overterm reads it. Every field the
//! engine may leave out (an older API, a container that never started) is
//! optional; a field of the wrong type refuses the whole answer, as Swift's
//! decoder does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::platform::Platform;
use crate::settings::HostConfig;

/// `{}` in Docker's maps (`ExposedPorts`, `Volumes`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EmptyObject {}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Port {
    #[serde(rename = "IP", default)]
    pub ip: Option<String>,
    #[serde(rename = "PrivatePort")]
    pub private_port: i64,
    #[serde(rename = "PublicPort", default)]
    pub public_port: Option<i64>,
    #[serde(rename = "Type")]
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MountPoint {
    #[serde(rename = "Type", default)]
    pub kind: Option<String>,
    #[serde(rename = "Name", default)]
    pub name: Option<String>,
    #[serde(rename = "Source", default)]
    pub source: Option<String>,
    #[serde(rename = "Destination")]
    pub destination: String,
    #[serde(rename = "Mode", default)]
    pub mode: Option<String>,
    #[serde(rename = "RW", default)]
    pub rw: Option<bool>,
}

/// An OCI descriptor, as far as its platform.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ManifestDescriptor {
    #[serde(default)]
    pub platform: Option<DescriptorPlatform>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DescriptorPlatform {
    #[serde(default)]
    pub architecture: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
}

impl ManifestDescriptor {
    pub fn docker_platform(&self) -> Option<Platform> {
        let platform = self.platform.as_ref()?;
        Platform::of_image(
            platform.os.as_deref(),
            platform.architecture.as_deref(),
            platform.variant.as_deref(),
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HealthSummary {
    #[serde(rename = "Status", default)]
    pub status: Option<String>,
    #[serde(rename = "FailingStreak", default)]
    pub failing_streak: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryNetworks {
    #[serde(rename = "Networks", default)]
    pub networks: Option<BTreeMap<String, Attachment>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    #[serde(rename = "NetworkID", default)]
    pub network_id: Option<String>,
    #[serde(rename = "IPAddress", default)]
    pub ip_address: Option<String>,
}

/// A row of `GET /containers/json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerSummary {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Names")]
    pub names: Vec<String>,
    #[serde(rename = "Image")]
    pub image: String,
    #[serde(rename = "ImageID", default)]
    pub image_id: Option<String>,
    #[serde(rename = "Command", default)]
    pub command: Option<String>,
    #[serde(rename = "Created")]
    pub created: i64,
    #[serde(rename = "Ports", default)]
    pub ports: Option<Vec<Port>>,
    #[serde(rename = "Labels", default)]
    pub labels: Option<BTreeMap<String, String>>,
    #[serde(rename = "State")]
    pub state: String,
    #[serde(rename = "Status")]
    pub status: String,
    #[serde(rename = "Mounts", default)]
    pub mounts: Option<Vec<MountPoint>>,
    /// API 1.52+; else read from `Status` ("(healthy)").
    #[serde(rename = "Health", default)]
    pub health: Option<HealthSummary>,
    #[serde(rename = "NetworkSettings", default)]
    pub network_settings: Option<SummaryNetworks>,
    /// API 1.48+, in the containerd image store: the manifest it was made
    /// from, with its platform.
    #[serde(rename = "ImageManifestDescriptor", default)]
    pub image_manifest_descriptor: Option<ManifestDescriptor>,
}

/// A container's state, as the list says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContainerState {
    Created,
    Running,
    Paused,
    Restarting,
    Removing,
    Exited,
    Dead,
    Unknown,
}

impl ContainerState {
    pub fn parse(text: &str) -> ContainerState {
        match text {
            "created" => ContainerState::Created,
            "running" => ContainerState::Running,
            "paused" => ContainerState::Paused,
            "restarting" => ContainerState::Restarting,
            "removing" => ContainerState::Removing,
            "exited" => ContainerState::Exited,
            "dead" => ContainerState::Dead,
            _ => ContainerState::Unknown,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ContainerState::Created => "created",
            ContainerState::Running => "running",
            ContainerState::Paused => "paused",
            ContainerState::Restarting => "restarting",
            ContainerState::Removing => "removing",
            ContainerState::Exited => "exited",
            ContainerState::Dead => "dead",
            ContainerState::Unknown => "unknown",
        }
    }

    pub fn is_up(self) -> bool {
        matches!(
            self,
            ContainerState::Running | ContainerState::Paused | ContainerState::Restarting
        )
    }

    /// Running or paused: the engine has stats for it.
    pub fn has_stats(self) -> bool {
        matches!(self, ContainerState::Running | ContainerState::Paused)
    }
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|value| !value.is_empty())
}

impl ContainerSummary {
    /// What it runs, as it says itself.
    pub fn own_platform(&self) -> Option<Platform> {
        self.image_manifest_descriptor.as_ref()?.docker_platform()
    }

    /// The networks' names, sorted.
    pub fn network_names(&self) -> Vec<String> {
        self.network_settings
            .as_ref()
            .and_then(|settings| settings.networks.as_ref())
            .map(|networks| networks.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// `/web-1` → `web-1`.
    pub fn name(&self) -> String {
        self.names.first().unwrap_or(&self.id).trim_matches('/').to_owned()
    }

    pub fn short_id(&self) -> String {
        self.id.chars().take(12).collect()
    }

    pub fn label(&self, name: &str) -> Option<&String> {
        self.labels.as_ref()?.get(name)
    }

    pub fn container_state(&self) -> ContainerState {
        ContainerState::parse(&self.state)
    }

    /// healthy, unhealthy, starting — or None without a healthcheck.
    pub fn health_status(&self) -> Option<String> {
        if let Some(status) = self.health.as_ref().and_then(|health| health.status.as_ref())
            && status != "none"
            && !status.is_empty()
        {
            return Some(status.clone());
        }
        for word in ["unhealthy", "healthy", "health: starting"] {
            if self.status.contains(&format!("({word})")) {
                return Some(if word == "health: starting" { "starting" } else { word }.to_owned());
            }
        }
        None
    }

    /// `Exited (137) 2 minutes ago` → 137.
    pub fn exit_code(&self) -> Option<i64> {
        if self.container_state() != ContainerState::Exited {
            return None;
        }
        let open = self.status.find('(')?;
        let close = self.status.find(')')?;
        if close <= open {
            return None;
        }
        self.status[open + 1..close].parse().ok()
    }

    /// None for an empty label too: an image Overterm saved empties
    /// Compose's labels, and a container run from it is no service of a
    /// project called "".
    pub fn compose_project(&self) -> Option<&str> {
        non_empty(self.label("com.docker.compose.project"))
    }

    pub fn compose_service(&self) -> Option<&str> {
        non_empty(self.label("com.docker.compose.service"))
    }

    pub fn compose_working_dir(&self) -> Option<&str> {
        non_empty(self.label("com.docker.compose.project.working_dir"))
    }

    pub fn is_one_off(&self) -> bool {
        self.label("com.docker.compose.oneoff").is_some_and(|value| value.to_lowercase() == "true")
    }

    /// One Overterm made for itself: never listed.
    pub fn is_helper(&self) -> bool {
        self.label("overterm.helper").is_some_and(|value| value == "1")
    }

    /// Its image's name names another image now: once the tag it was made
    /// from moved, the engine lists it by its image's ID.
    pub fn image_moved_on(&self) -> bool {
        self.image_id.as_ref().is_some_and(|id| *id == self.image)
    }

    /// Listed by its image's ID rather than a name.
    pub fn lists_image_by_id(&self) -> bool {
        self.image.starts_with("sha256:") || self.image_id.as_ref() == Some(&self.image)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSummary {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "RepoTags", default)]
    pub repo_tags: Option<Vec<String>>,
    #[serde(rename = "RepoDigests", default)]
    pub repo_digests: Option<Vec<String>>,
    #[serde(rename = "Created")]
    pub created: i64,
    #[serde(rename = "Size")]
    pub size: i64,
    /// -1 when the engine wasn't asked to count.
    #[serde(rename = "Containers", default)]
    pub containers: Option<i64>,
    #[serde(rename = "Labels", default)]
    pub labels: Option<BTreeMap<String, String>>,
}

impl ImageSummary {
    pub fn short_id(&self) -> String {
        self.id.replace("sha256:", "").chars().take(12).collect()
    }

    pub fn tags(&self) -> Vec<String> {
        self.repo_tags.iter().flatten().filter(|tag| *tag != "<none>:<none>").cloned().collect()
    }

    pub fn is_dangling(&self) -> bool {
        self.tags().is_empty()
    }
}

/// A layer, from `GET /images/{name}/history`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageLayer {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Created")]
    pub created: i64,
    #[serde(rename = "CreatedBy")]
    pub created_by: String,
    #[serde(rename = "Tags", default)]
    pub tags: Option<Vec<String>>,
    #[serde(rename = "Size")]
    pub size: i64,
    #[serde(rename = "Comment", default)]
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeList {
    #[serde(rename = "Volumes", default)]
    pub volumes: Option<Vec<VolumeSummary>>,
    #[serde(rename = "Warnings", default)]
    pub warnings: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeUsage {
    #[serde(rename = "Size")]
    pub size: i64,
    #[serde(rename = "RefCount")]
    pub ref_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeSummary {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Driver")]
    pub driver: String,
    #[serde(rename = "Mountpoint")]
    pub mountpoint: String,
    #[serde(rename = "CreatedAt", default)]
    pub created_at: Option<String>,
    #[serde(rename = "Labels", default)]
    pub labels: Option<BTreeMap<String, String>>,
    #[serde(rename = "Scope", default)]
    pub scope: Option<String>,
    #[serde(rename = "UsageData", default)]
    pub usage_data: Option<VolumeUsage>,
}

impl VolumeSummary {
    /// Compose's own: `project_name`.
    pub fn compose_project(&self) -> Option<&str> {
        self.labels.as_ref()?.get("com.docker.compose.project").map(String::as_str)
    }

    /// Made for one container's `VOLUME`, unnamed.
    pub fn is_anonymous(&self) -> bool {
        self.labels
            .as_ref()
            .is_some_and(|labels| labels.contains_key("com.docker.volume.anonymous"))
    }

    /// A hash for a name says nothing; its start does as well.
    pub fn short_name(&self) -> String {
        let hash =
            self.name.chars().count() == 64 && self.name.chars().all(|it| it.is_ascii_hexdigit());
        if self.is_anonymous() || hash {
            self.name.chars().take(12).collect()
        } else {
            self.name.clone()
        }
    }
}

/// A container's writable layer, as `/system/df` says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerUsage {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "SizeRw", default)]
    pub size_rw: Option<i64>,
}

/// A build cache record, as `/system/df` says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildCacheEntry {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Size")]
    pub size: i64,
    #[serde(rename = "InUse", default)]
    pub in_use: Option<bool>,
    #[serde(rename = "Shared", default)]
    pub shared: Option<bool>,
}

/// `GET /system/df`: what the images, volumes, containers and build cache
/// take — and each volume's size and users, which `/volumes` doesn't say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskUsage {
    #[serde(rename = "LayersSize", default)]
    pub layers_size: Option<i64>,
    #[serde(rename = "Images", default)]
    pub images: Option<Vec<ImageSummary>>,
    #[serde(rename = "Containers", default)]
    pub containers: Option<Vec<ContainerUsage>>,
    #[serde(rename = "Volumes", default)]
    pub volumes: Option<Vec<VolumeSummary>>,
    #[serde(rename = "BuildCache", default)]
    pub build_cache: Option<Vec<BuildCacheEntry>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkMember {
    #[serde(rename = "Name", default)]
    pub name: Option<String>,
    #[serde(rename = "IPv4Address", default)]
    pub ipv4_address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressPool {
    #[serde(rename = "Subnet", default)]
    pub subnet: Option<String>,
    #[serde(rename = "Gateway", default)]
    pub gateway: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addressing {
    #[serde(rename = "Driver", default)]
    pub driver: Option<String>,
    #[serde(rename = "Config", default)]
    pub config: Option<Vec<AddressPool>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSummary {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Driver", default)]
    pub driver: Option<String>,
    #[serde(rename = "Scope", default)]
    pub scope: Option<String>,
    #[serde(rename = "Internal", default)]
    pub internal: Option<bool>,
    #[serde(rename = "Attachable", default)]
    pub attachable: Option<bool>,
    #[serde(rename = "Created", default)]
    pub created: Option<String>,
    #[serde(rename = "Containers", default)]
    pub containers: Option<BTreeMap<String, NetworkMember>>,
    #[serde(rename = "Labels", default)]
    pub labels: Option<BTreeMap<String, String>>,
    #[serde(rename = "IPAM", default)]
    pub ipam: Option<Addressing>,
}

impl NetworkSummary {
    pub fn subnet(&self) -> Option<&str> {
        self.ipam.as_ref()?.config.as_ref()?.first()?.subnet.as_deref()
    }

    /// The ones Docker makes and keeps: never offered for removal.
    pub fn is_built_in(&self) -> bool {
        matches!(self.name.as_str(), "bridge" | "host" | "none")
    }
}

/// `GET /info`, the little of it Overterm says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineInfo {
    #[serde(rename = "Name", default)]
    pub name: Option<String>,
    #[serde(rename = "OperatingSystem", default)]
    pub operating_system: Option<String>,
    #[serde(rename = "ServerVersion", default)]
    pub server_version: Option<String>,
    #[serde(rename = "NCPU", default)]
    pub ncpu: Option<i64>,
    #[serde(rename = "MemTotal", default)]
    pub mem_total: Option<i64>,
    #[serde(rename = "Containers", default)]
    pub containers: Option<i64>,
    #[serde(rename = "ContainersRunning", default)]
    pub containers_running: Option<i64>,
    #[serde(rename = "Images", default)]
    pub images: Option<i64>,
    /// The host's `uname -m`: aarch64 on Apple silicon, x86_64.
    #[serde(rename = "Architecture", default)]
    pub architecture: Option<String>,
    /// Go's: linux, windows.
    #[serde(rename = "OSType", default)]
    pub os_type: Option<String>,
    #[serde(rename = "DriverStatus", default)]
    pub driver_status: Option<Vec<Vec<String>>>,
}

impl EngineInfo {
    /// The containerd image store: an image keeps nothing of the container
    /// it was committed from.
    pub fn containerd_store(&self) -> bool {
        self.driver_status
            .iter()
            .flatten()
            .flatten()
            .any(|it| it.starts_with("io.containerd.snapshotter"))
    }

    pub fn platform(&self) -> Option<Platform> {
        Platform::of_engine(self.architecture.as_deref(), self.os_type.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventActor {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Attributes", default)]
    pub attributes: Option<BTreeMap<String, String>>,
}

/// One line of `GET /events`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(rename = "Action")]
    pub action: String,
    #[serde(rename = "Actor")]
    pub actor: EventActor,
    #[serde(default)]
    pub time: Option<i64>,
    #[serde(rename = "timeNano", default)]
    pub time_nano: Option<i64>,
}

impl Event {
    /// The events that change what a list shows; healthchecks' `exec`s, our
    /// own `archive` reads, mounts and connects are left out.
    pub const LISTED: [&'static str; 21] = [
        "create",
        "start",
        "restart",
        "die",
        "stop",
        "kill",
        "pause",
        "unpause",
        "destroy",
        "rename",
        "health_status",
        "oom",
        "update",
        "pull",
        "delete",
        "tag",
        "untag",
        "import",
        "load",
        "remove",
        "prune",
    ];

    /// The kinds of thing whose events are read.
    pub const TYPES: [&'static str; 4] = ["container", "image", "volume", "network"];

    /// `health_status: healthy` → `health_status`.
    pub fn verb(&self) -> String {
        let first = self.action.split(':').find(|part| !part.is_empty()).unwrap_or(&self.action);
        first.trim_matches(is_blank).to_owned()
    }

    pub fn is_listed(&self) -> bool {
        Self::LISTED.contains(&self.verb().as_str())
    }
}

/// Foundation's `.whitespaces`: a space or a tab of any kind, never a line's end.
pub(crate) fn is_blank(it: char) -> bool {
    it.is_whitespace()
        && !matches!(it, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What a prune freed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneReport {
    #[serde(rename = "SpaceReclaimed", default)]
    pub space_reclaimed: Option<i64>,
    #[serde(rename = "ContainersDeleted", default)]
    pub containers_deleted: Option<Vec<String>>,
    #[serde(rename = "ImagesDeleted", default)]
    pub images_deleted: Option<Vec<ImageDeleted>>,
    #[serde(rename = "VolumesDeleted", default)]
    pub volumes_deleted: Option<Vec<String>>,
    #[serde(rename = "NetworksDeleted", default)]
    pub networks_deleted: Option<Vec<String>>,
    #[serde(rename = "CachesDeleted", default)]
    pub caches_deleted: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageDeleted {
    #[serde(rename = "Untagged", default)]
    pub untagged: Option<String>,
    #[serde(rename = "Deleted", default)]
    pub deleted: Option<String>,
}

/// `GET /containers/{id}/json`, as far as a database's connection and its
/// own client read it: how the server was started, what it exposes, its env
/// — whose values go no further than the guess — and its network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ContainerDetail {
    #[serde(rename = "Id", default)]
    pub id: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Config", default)]
    pub config: DetailConfig,
    #[serde(rename = "HostConfig", default)]
    pub host_config: Option<HostConfig>,
}

/// Inspect's `Config`, as far as it is read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct DetailConfig {
    /// The image's name it was made from, even once the list names it by ID.
    #[serde(rename = "Image", default)]
    pub image: Option<String>,
    #[serde(rename = "Env", default)]
    pub env: Option<Vec<String>>,
    #[serde(rename = "Cmd", default)]
    pub cmd: Option<Vec<String>>,
    #[serde(rename = "Entrypoint", default)]
    pub entrypoint: Option<Vec<String>>,
    #[serde(rename = "ExposedPorts", default)]
    pub exposed_ports: Option<BTreeMap<String, EmptyObject>>,
}

impl ContainerDetail {
    /// `NAME=value` as name and value; an entry without `=` a name with none.
    pub fn env(&self) -> Vec<(String, String)> {
        let entries = self.config.env.iter().flatten();
        entries
            .map(|entry| match entry.split_once('=') {
                Some((name, value)) => (name.to_owned(), value.to_owned()),
                None => (entry.clone(), String::new()),
            })
            .collect()
    }
}
