//! An image's name as the `docker` CLI reads it (distribution/reference):
//! `nginx` is `docker.io/library/nginx:latest`, `ghcr.io/acme/web:1.2` is
//! itself.

use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageReference {
    /// `docker.io`, `ghcr.io`, `localhost:5000`.
    pub domain: String,
    /// `library/nginx`, `acme/web`.
    pub path: String,
    /// None only when pinned by digest alone (`nginx@sha256:…`).
    pub tag: Option<String>,
    pub digest: Option<String>,
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of our own")
}

static COMPONENT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*$"));
static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$"));
static DIGEST: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[a-z0-9]+(?:[.+_-][a-z0-9]+)*:[0-9a-fA-F]{32,}$"));
static DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:(?:[a-zA-Z0-9]|[a-zA-Z0-9][a-zA-Z0-9-]*[a-zA-Z0-9])(?:\.(?:[a-zA-Z0-9]|[a-zA-Z0-9][a-zA-Z0-9-]*[a-zA-Z0-9]))*|\[[a-fA-F0-9:]+\])(?::[0-9]+)?$",
    )
});

impl ImageReference {
    /// None for what the CLI wouldn't take as a name.
    pub fn parse(text: &str) -> Option<ImageReference> {
        if text.is_empty()
            || text.graphemes(true).count() > 512
            || text.starts_with('-')
            || text.chars().any(char::is_whitespace)
        {
            return None;
        }
        let mut name = text;
        let mut digest = None;
        if let Some(at) = name.find('@') {
            let after = &name[at + 1..];
            if !DIGEST.is_match(after) {
                return None;
            }
            digest = Some(after.to_owned());
            name = &name[..at];
        }
        // The tag is after the last ":" that follows the last "/": a
        // registry's port is before a "/".
        let mut tag = None;
        if let Some(colon) = name.rfind(':')
            && !name[colon + 1..].contains('/')
        {
            let after = &name[colon + 1..];
            if !TAG.is_match(after) {
                return None;
            }
            tag = Some(after.to_owned());
            name = &name[..colon];
        }
        let mut components: Vec<&str> = name.split('/').collect();
        let first = *components.first()?;
        if first.is_empty() {
            return None;
        }
        // A first part with a dot, a port, or upper case — or `localhost` —
        // names a registry, as the CLI decides.
        let domain = if components.len() > 1
            && (first.contains('.')
                || first.contains(':')
                || first == "localhost"
                || first.to_lowercase() != first)
        {
            if !DOMAIN.is_match(first) {
                return None;
            }
            components.remove(0);
            if first == "index.docker.io" { "docker.io" } else { first }
        } else {
            "docker.io"
        };
        if !components.iter().all(|part| COMPONENT.is_match(part)) {
            return None;
        }
        if domain == "docker.io" && components.len() == 1 {
            components.insert(0, "library");
        }
        let path = components.join("/");
        if path.chars().count() > 255 {
            return None;
        }
        if tag.is_none() && digest.is_none() {
            tag = Some("latest".to_owned());
        }
        Some(ImageReference { domain: domain.to_owned(), path, tag, digest })
    }

    /// `docker.io/library/nginx`.
    pub fn repository(&self) -> String {
        format!("{}/{}", self.domain, self.path)
    }

    /// `docker.io/library/nginx:1.27`: what answers are kept by. None when
    /// pinned by digest — it can't move, so there is nothing to ask.
    pub fn key(&self) -> Option<String> {
        self.digest
            .is_none()
            .then(|| format!("{}:{}", self.repository(), self.tag.as_deref().unwrap_or("latest")))
    }

    /// `nginx:1.27`, `bitnami/redis:7`, `ghcr.io/acme/web:1.2`: as a person
    /// writes it, and what the CLI is given.
    pub fn familiar(&self) -> String {
        let mut name = self.repository();
        if self.domain == "docker.io" {
            name = self.path.clone();
            if let Some(rest) = self.path.strip_prefix("library/")
                && !rest.contains('/')
            {
                name = rest.to_owned();
            }
        }
        if let Some(tag) = &self.tag {
            name.push(':');
            name.push_str(tag);
        }
        if let Some(digest) = &self.digest {
            name.push('@');
            name.push_str(digest);
        }
        name
    }

    /// A `RepoDigests` entry (`nginx@sha256:…`): its repository and the
    /// digest the engine recorded for it. None for a bare digest or anything
    /// else.
    pub fn digested(repo_digest: &str) -> Option<(String, String)> {
        if !repo_digest.contains('@') {
            return None;
        }
        let reference = ImageReference::parse(repo_digest)?;
        let digest = reference.digest.clone()?;
        Some((reference.repository(), digest))
    }

    /// `sha256:<64 hex>` and the other algorithms distribution allows.
    pub fn is_digest(text: &str) -> bool {
        DIGEST.is_match(text)
    }
}

/// An image's name and its tag (or digest) as the engine's calls split them
/// (Swift's `DockerEngine.split`): `shop/web:1` → `shop/web`, `1`; no tag is
/// `latest`; a port's colon is no tag's.
pub fn split(image: &str) -> (String, String) {
    if let Some(at) = image.find('@') {
        return (image[..at].to_owned(), image[at + 1..].to_owned());
    }
    if let Some(colon) = image.rfind(':')
        && !image[colon + 1..].contains('/')
    {
        return (image[..colon].to_owned(), image[colon + 1..].to_owned());
    }
    (image.to_owned(), "latest".to_owned())
}
