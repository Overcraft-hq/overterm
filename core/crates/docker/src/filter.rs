//! What a page's filter field says, Swift's `ResourceFilter`: words that must
//! all match, some of them `key:value`, any of them negated with a leading
//! `-`, a `|` inside a value for either. What a term means for a resource is
//! the page's; Docker's keys and their meaning are [`DockerKey`].

use unicode_segmentation::UnicodeSegmentation;

use crate::compose::ComposeService;
use crate::models::{ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary};
use crate::testcontainers;

/// The keys a page's filter knows.
pub trait FilterKey: Copy + Eq {
    /// A word with no known key: free text.
    const TEXT: Self;
    /// The key a name (lowercased) goes by, aliases included.
    fn named(name: &str) -> Option<Self>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term<K> {
    pub key: K,
    /// The value lowercased, for matching.
    pub value: String,
    pub negated: bool,
    /// The value as typed: what a case-sensitive key reads.
    pub raw: String,
}

impl<K: FilterKey> Term<K> {
    /// The value's `|`-separated choices, any of which may hold.
    pub fn alternatives(&self) -> Vec<String> {
        let parts: Vec<String> =
            self.value.split('|').filter(|it| !it.is_empty()).map(str::to_owned).collect();
        if parts.is_empty() { vec![self.value.clone()] } else { parts }
    }

    /// The term once for each choice, value and raw alike.
    pub fn choices(&self) -> Vec<Term<K>> {
        if !self.value.contains('|') {
            return vec![self.clone()];
        }
        let raws: Vec<&str> = self.raw.split('|').filter(|it| !it.is_empty()).collect();
        let values = self.alternatives();
        if raws.len() != values.len() {
            return values
                .into_iter()
                .map(|value| Term {
                    key: self.key,
                    raw: value.clone(),
                    value,
                    negated: self.negated,
                })
                .collect();
        }
        values
            .into_iter()
            .zip(raws)
            .map(|(value, raw)| Term {
                key: self.key,
                value,
                negated: self.negated,
                raw: raw.to_owned(),
            })
            .collect()
    }

    /// Whether `number` passes the value as a comparison (`>3`, `<=3`, `3`).
    pub fn compare(&self, number: i64) -> bool {
        Comparison::parse(&self.value).is_some_and(|it| it.holds(number))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter<K> {
    pub terms: Vec<Term<K>>,
}

impl<K: FilterKey> Filter<K> {
    pub fn parse(text: &str) -> Filter<K> {
        let terms = text
            .split(char::is_whitespace)
            .filter(|word| !word.is_empty())
            .filter_map(|word| {
                let negated = word.starts_with('-') && word.graphemes(true).count() > 1;
                let word = if negated { &word[1..] } else { word };
                if let Some(colon) = word.find(':')
                    && colon != 0
                {
                    let name = word[..colon].to_lowercase();
                    let raw = &word[colon + 1..];
                    if let Some(key) = K::named(&name) {
                        return (!raw.is_empty()).then(|| Term {
                            key,
                            value: raw.to_lowercase(),
                            negated,
                            raw: raw.to_owned(),
                        });
                    }
                }
                Some(Term {
                    key: K::TEXT,
                    value: word.to_lowercase(),
                    negated,
                    raw: word.to_owned(),
                })
            })
            .collect();
        Filter { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Every term holds — a negated one when it doesn't.
    pub fn matches_by(&self, matches: impl Fn(&Term<K>) -> bool) -> bool {
        self.terms.iter().all(|term| matches(term) != term.negated)
    }

    /// Every term holds, a term with `|` when any of its choices does.
    pub fn matches_any(&self, matches: impl Fn(&Term<K>) -> bool) -> bool {
        self.matches_by(|term| term.choices().iter().any(&matches))
    }
}

/// A value read as a number compared: `restarts:>3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub op: &'static str,
    pub number: i64,
}

impl Comparison {
    pub fn parse(text: &str) -> Option<Comparison> {
        // Two-character operators first: `>=` is not `>` then `=3`.
        let op =
            ["<=", ">=", "<", ">", "="].into_iter().find(|op| text.starts_with(op)).unwrap_or("=");
        let digits = text.strip_prefix(op).unwrap_or(text);
        if digits.is_empty() || !digits.chars().all(|it| it.is_ascii_digit()) {
            return None;
        }
        Some(Comparison { op, number: digits.parse().ok()? })
    }

    pub fn holds(&self, value: i64) -> bool {
        match self.op {
            "<" => value < self.number,
            "<=" => value <= self.number,
            ">=" => value >= self.number,
            ">" => value > self.number,
            _ => value == self.number,
        }
    }
}

/// The Docker lists' keys, and every name they go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockerKey {
    Text,
    Name,
    Status,
    Project,
    Service,
    Image,
    Port,
    Session,
}

impl FilterKey for DockerKey {
    const TEXT: DockerKey = DockerKey::Text;

    fn named(name: &str) -> Option<DockerKey> {
        Some(match name {
            "name" | "n" => DockerKey::Name,
            "status" | "state" | "is" => DockerKey::Status,
            "project" | "p" | "stack" => DockerKey::Project,
            "service" | "s" => DockerKey::Service,
            "image" | "i" => DockerKey::Image,
            "port" => DockerKey::Port,
            "session" | "tc" => DockerKey::Session,
            _ => return None,
        })
    }
}

pub type DockerFilter = Filter<DockerKey>;

fn holds(text: Option<&str>, value: &str) -> bool {
    text.is_some_and(|text| text.to_lowercase().contains(value))
}

impl Term<DockerKey> {
    pub fn matches_container(&self, container: &ContainerSummary) -> bool {
        let value = self.value.as_str();
        match self.key {
            DockerKey::Text => {
                [
                    container.name(),
                    container.image.clone(),
                    container.compose_project().unwrap_or("").to_owned(),
                    container.compose_service().unwrap_or("").to_owned(),
                ]
                .iter()
                .any(|it| it.to_lowercase().contains(value))
                    || container.id.starts_with(value)
            }
            DockerKey::Name => container.name().to_lowercase().contains(value),
            DockerKey::Status => match value {
                "up" => container.container_state().is_up(),
                "stopped" | "down" => !container.container_state().is_up(),
                "healthy" | "unhealthy" | "starting" => {
                    container.health_status().as_deref() == Some(value)
                }
                "test" | "tests" | "tc" | "testcontainers" => testcontainers::is_member(container),
                _ => container.state.to_lowercase() == value,
            },
            DockerKey::Project => holds(container.compose_project(), value),
            DockerKey::Service => holds(container.compose_service(), value),
            DockerKey::Image => container.image.to_lowercase().contains(value),
            DockerKey::Port => container.ports.iter().flatten().any(|port| {
                port.private_port.to_string() == value
                    || port.public_port.is_some_and(|it| it.to_string() == value)
            }),
            DockerKey::Session => testcontainers::session_of(container)
                .is_some_and(|it| it.to_lowercase().starts_with(value)),
        }
    }

    /// A service before it runs: only `stopped` (`down`) is its status.
    pub fn matches_service(&self, service: &ComposeService) -> bool {
        let value = self.value.as_str();
        let image = service.spec.as_ref().and_then(|spec| spec.image.as_deref()).unwrap_or("");
        match self.key {
            DockerKey::Text => [service.name.as_str(), service.project.as_str(), image]
                .iter()
                .any(|it| it.to_lowercase().contains(value)),
            DockerKey::Name | DockerKey::Service => service.name.to_lowercase().contains(value),
            DockerKey::Status => value == "stopped" || value == "down",
            DockerKey::Project => service.project.to_lowercase().contains(value),
            DockerKey::Image => image.to_lowercase().contains(value),
            DockerKey::Port => service.spec.iter().flat_map(|spec| &spec.ports).any(|port| {
                port.target.to_string() == value || port.published.as_deref() == Some(value)
            }),
            DockerKey::Session => false,
        }
    }

    /// What `is:` means for something containers use: whether any does,
    /// else a word of its own, else one of its users' status.
    fn used(&self, users: &[ContainerSummary], own: impl Fn(&str) -> Option<bool>) -> bool {
        match self.value.as_str() {
            "unused" => users.is_empty(),
            "used" | "inuse" => !users.is_empty(),
            word => {
                own(word).unwrap_or_else(|| users.iter().any(|user| self.matches_container(user)))
            }
        }
    }

    fn project_of(
        &self,
        users: &[ContainerSummary],
        labels: Option<&std::collections::BTreeMap<String, String>>,
    ) -> bool {
        holds(
            labels.and_then(|labels| labels.get("com.docker.compose.project")).map(String::as_str),
            &self.value,
        ) || users.iter().any(|user| holds(user.compose_project(), &self.value))
    }

    fn users_match(&self, users: &[ContainerSummary]) -> bool {
        users.iter().any(|user| self.matches_container(user))
    }

    pub fn matches_image(&self, image: &ImageSummary, users: &[ContainerSummary]) -> bool {
        let value = self.value.as_str();
        let names: Vec<String> = image.tags().iter().map(|it| it.to_lowercase()).collect();
        match self.key {
            DockerKey::Text => {
                names.iter().any(|it| it.contains(value)) || image.id.to_lowercase().contains(value)
            }
            DockerKey::Name | DockerKey::Image => {
                names.iter().any(|it| it.contains(value))
                    || (image.is_dangling() && "<none>".contains(value))
            }
            DockerKey::Status => {
                self.used(users, |word| (word == "dangling").then(|| image.is_dangling()))
            }
            DockerKey::Project => self.project_of(users, image.labels.as_ref()),
            DockerKey::Service => users.iter().any(|user| holds(user.compose_service(), value)),
            DockerKey::Port | DockerKey::Session => self.users_match(users),
        }
    }

    pub fn matches_volume(&self, volume: &VolumeSummary, users: &[ContainerSummary]) -> bool {
        let value = self.value.as_str();
        let name = volume.name.to_lowercase();
        match self.key {
            DockerKey::Text => {
                name.contains(value)
                    || holds(volume.compose_project(), value)
                    || volume.driver.to_lowercase() == value
            }
            DockerKey::Name => name.contains(value),
            DockerKey::Status => {
                self.used(users, |word| (word == "anonymous").then(|| volume.is_anonymous()))
            }
            DockerKey::Project => self.project_of(users, volume.labels.as_ref()),
            DockerKey::Service | DockerKey::Image | DockerKey::Port | DockerKey::Session => {
                self.users_match(users)
            }
        }
    }

    pub fn matches_network(&self, network: &NetworkSummary, members: &[ContainerSummary]) -> bool {
        let value = self.value.as_str();
        let name = network.name.to_lowercase();
        match self.key {
            DockerKey::Text => {
                name.contains(value)
                    || holds(network.driver.as_deref(), value)
                    || network.subnet().is_some_and(|it| it.contains(value))
            }
            DockerKey::Name => name.contains(value),
            DockerKey::Status => self.used(members, |word| match word {
                "builtin" | "own" => Some(network.is_built_in()),
                "empty" => Some(members.is_empty()),
                "internal" => Some(network.internal == Some(true)),
                _ => None,
            }),
            DockerKey::Project => self.project_of(members, network.labels.as_ref()),
            DockerKey::Service | DockerKey::Image | DockerKey::Port | DockerKey::Session => {
                self.users_match(members)
            }
        }
    }
}

impl Filter<DockerKey> {
    pub fn matches_container(&self, container: &ContainerSummary) -> bool {
        self.matches_any(|term| term.matches_container(container))
    }

    pub fn matches_service(&self, service: &ComposeService) -> bool {
        self.matches_any(|term| term.matches_service(service))
    }

    pub fn matches_image(&self, image: &ImageSummary, users: &[ContainerSummary]) -> bool {
        self.matches_any(|term| term.matches_image(image, users))
    }

    pub fn matches_volume(&self, volume: &VolumeSummary, users: &[ContainerSummary]) -> bool {
        self.matches_any(|term| term.matches_volume(volume, users))
    }

    pub fn matches_network(&self, network: &NetworkSummary, members: &[ContainerSummary]) -> bool {
        self.matches_any(|term| term.matches_network(network, members))
    }
}
