//! What Clean Up would remove, listed before anything goes — the engine's
//! own prunes say what they removed only afterwards — and why a new volume's
//! or network's name can't be made. Swift's `DockerPrunePlan` and
//! `DockerNewResource`.
//!
//! The engine's rules: stopped containers; images no container uses (only
//! untagged ones unless every unused one is asked for — an image whose only
//! users are stopped containers that go too is unused by then); volumes no
//! container mounts (only anonymous ones unless named ones are asked for);
//! networks of our own nobody is on; build cache not in use.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::models::{
    BuildCacheEntry, ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary,
};

/// What the person ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub containers: bool,
    pub images: bool,
    /// Tagged images too, not only `<none>`.
    pub all_images: bool,
    pub volumes: bool,
    /// Named volumes too, not only anonymous ones.
    pub named_volumes: bool,
    pub networks: bool,
    pub build_cache: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            containers: true,
            images: true,
            all_images: false,
            volumes: false,
            named_volumes: false,
            networks: true,
            build_cache: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub containers: Vec<ContainerSummary>,
    pub images: Vec<ImageSummary>,
    pub volumes: Vec<VolumeSummary>,
    pub networks: Vec<NetworkSummary>,
    pub build_cache: i64,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.containers.is_empty()
            && self.images.is_empty()
            && self.volumes.is_empty()
            && self.networks.is_empty()
            && self.build_cache == 0
    }

    /// Bytes it frees, as the engine counts them: images' own sizes (a layer
    /// another image shares stays, so this is at most), volumes' data, the
    /// cache.
    pub fn reclaimable(&self) -> i64 {
        let images: i64 = self.images.iter().map(|it| it.size).sum();
        let volumes: i64 =
            self.volumes.iter().map(|it| it.usage_data.as_ref().map_or(0, |it| it.size)).sum();
        images + volumes + self.build_cache
    }

    pub fn make(
        choice: Choice,
        containers: &[ContainerSummary],
        images: &[ImageSummary],
        volumes: &[VolumeSummary],
        networks: &[NetworkSummary],
        build_cache: &[BuildCacheEntry],
    ) -> Plan {
        let mut plan = Plan::default();
        if choice.containers {
            plan.containers =
                containers.iter().filter(|it| !it.container_state().is_up()).cloned().collect();
        }
        // What still exists once the plan's containers are gone.
        let gone: HashSet<&str> = plan.containers.iter().map(|it| it.id.as_str()).collect();
        let left: Vec<&ContainerSummary> =
            containers.iter().filter(|it| !gone.contains(it.id.as_str())).collect();
        if choice.images {
            let used: HashSet<&str> = left.iter().filter_map(|it| it.image_id.as_deref()).collect();
            plan.images = images
                .iter()
                .filter(|it| {
                    !used.contains(it.id.as_str()) && (choice.all_images || it.is_dangling())
                })
                .cloned()
                .collect();
        }
        if choice.volumes {
            let mounted: HashSet<&str> = left
                .iter()
                .flat_map(|it| it.mounts.iter().flatten().filter_map(|it| it.name.as_deref()))
                .collect();
            plan.volumes = volumes
                .iter()
                .filter(|it| {
                    !mounted.contains(it.name.as_str())
                        && (choice.named_volumes || it.is_anonymous())
                })
                .cloned()
                .collect();
        }
        if choice.networks {
            // A container keeps its networks while it exists, stopped too; a
            // network's own record lists only running members.
            let names: HashSet<String> = left.iter().flat_map(|it| it.network_names()).collect();
            let ids: HashSet<&str> = left
                .iter()
                .flat_map(|it| {
                    it.network_settings
                        .iter()
                        .flat_map(|it| it.networks.iter().flatten())
                        .filter_map(|(_, it)| it.network_id.as_deref())
                })
                .collect();
            plan.networks = networks
                .iter()
                .filter(|it| {
                    !it.is_built_in()
                        && !names.contains(&it.name)
                        && !ids.contains(it.id.as_str())
                        && it.containers.as_ref().is_none_or(|it| it.is_empty())
                })
                .cloned()
                .collect();
        }
        if choice.build_cache {
            plan.build_cache = build_cache
                .iter()
                .filter(|it| it.in_use != Some(true) && it.shared != Some(true))
                .map(|it| it.size)
                .sum();
        }
        plan
    }
}

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]+$").expect("a pattern of our own"));

/// Why `name` can't be made as a `kind` (volume, network), None when it can.
pub fn refusal(name: &str, kind: &str, taken: &[String]) -> Option<String> {
    let name = name.trim_matches([' ', '\t']);
    if !NAME.is_match(name) {
        return Some(format!(
            "“{name}” isn't a {kind} name Docker takes: a letter or digit, then letters, digits, _, . or -."
        ));
    }
    taken.iter().any(|it| it == name).then(|| format!("A {kind} called “{name}” is there already."))
}
