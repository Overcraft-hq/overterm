//! Whether an image's tag names something newer in its registry: what
//! `docker buildx imagetools inspect <ref>` says ([`RegistryDigest`]), where a
//! tag stands against it ([`UpdateState`]), why a registry couldn't be asked
//! ([`UpdateFailure`]) and a compose project's line ([`ProjectUpdates`]).
//! Swift's `DockerImageUpdates`' pure parts; asking is [`crate::cli::Cli`]'s.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::image_reference::ImageReference;

/// What a registry says a tag names now: the tag's own digest (an index's
/// for a multi-platform tag), its media type, and an index's children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryDigest {
    pub digest: String,
    pub media_type: Option<String>,
    /// An index's manifests' digests, one per platform (and attestation).
    pub manifests: Vec<String>,
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|it| !it.is_empty())
}

/// Swift's `.whitespaces`.
fn trim(text: &str) -> &str {
    text.trim_matches(|it: char| it.is_whitespace() && !matches!(it, '\n' | '\r'))
}

impl RegistryDigest {
    /// buildx's text: `Name:`, `MediaType:` and `Digest:` unindented, then
    /// for an index `Manifests:` with each child's `Name: <ref>@<digest>`
    /// indented. None without a top digest — never a child's taken for it.
    pub fn parse(output: &str) -> Option<RegistryDigest> {
        let (mut digest, mut media_type, mut manifests) = (None, None, Vec::new());
        for line in lines(output) {
            let indented = line.chars().next().is_some_and(char::is_whitespace);
            let text = trim(line);
            let Some(colon) = text.find(':') else { continue };
            let (key, value) = (&text[..colon], trim(&text[colon + 1..]));
            if !indented {
                if key == "Digest" && digest.is_none() && ImageReference::is_digest(value) {
                    digest = Some(value.to_owned());
                }
                if key == "MediaType" && media_type.is_none() && !value.is_empty() {
                    media_type = Some(value.to_owned());
                }
            } else if key == "Name"
                && let Some(at) = value.rfind('@')
            {
                let child = &value[at + 1..];
                if ImageReference::is_digest(child) {
                    manifests.push(child.to_owned());
                }
            }
        }
        digest.map(|digest| RegistryDigest { digest, media_type, manifests })
    }

    /// Whether it names one of `digests`: its own, or one of an index's
    /// children — a pull by a platform's digest records that one.
    pub fn names_any(&self, digests: &BTreeSet<String>) -> bool {
        digests.contains(&self.digest) || self.manifests.iter().any(|it| digests.contains(it))
    }
}

/// One tag's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// As the CLI was given it: `nginx:1.27`.
    pub reference: String,
    pub remote: Option<RegistryDigest>,
    /// Why it couldn't be asked, in a sentence.
    pub failure: Option<String>,
    /// The registry has no such image, or wants credentials it was asked for
    /// without: for a tag that may have been built here, not a failure.
    pub absent: bool,
}

/// Where a tag stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Built or tagged here, or pinned by digest: nothing to ask.
    Local,
    Unchecked,
    Checking,
    Current,
    /// Its registry names another image now.
    Available,
    /// Its registry names another image, and nothing here says this one
    /// came from it.
    Differs,
    /// Its registry has no such image — and nothing says this one came from
    /// it: built here.
    NotInRegistry(String),
    Failed(String),
}

impl UpdateState {
    /// `local`: the tag's repo digests, None when it isn't here. `known`:
    /// whether they say it came from its registry.
    pub fn of(
        local: Option<&BTreeSet<String>>,
        check: Option<&Check>,
        checking: bool,
        known: bool,
    ) -> UpdateState {
        if checking {
            return UpdateState::Checking;
        }
        let Some(local) = local.filter(|it| !it.is_empty()) else { return UpdateState::Local };
        let Some(check) = check else { return UpdateState::Unchecked };
        if let Some(failure) = &check.failure {
            return if check.absent && !known {
                UpdateState::NotInRegistry(failure.clone())
            } else {
                UpdateState::Failed(failure.clone())
            };
        }
        let Some(remote) = &check.remote else { return UpdateState::Unchecked };
        if remote.names_any(local) {
            UpdateState::Current
        } else if known {
            UpdateState::Available
        } else {
            UpdateState::Differs
        }
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, UpdateState::Failed(_))
    }
}

/// Why a registry couldn't be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateFailure {
    /// No buildx: the whole check stops.
    NoBuildx,
    /// No such image or tag there, or credentials wanted of a question asked
    /// without any.
    Absent(String),
    /// It didn't answer: the rest of its tags aren't asked.
    Unreachable(String),
    Reason(String),
    Cancelled,
}

static URLS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s"']+"#).expect("a pattern of our own"));
static DIGESTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[a-z0-9]+:[0-9a-f]{32,}").expect("a pattern of our own"));
static HELPER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("docker-credential-[a-z0-9_.-]+").expect("a pattern of our own"));

impl UpdateFailure {
    /// buildx's stderr, in a sentence for `registry` (its domain). The
    /// reference, the URLs and the digests are taken out first: a tag like
    /// `2.401.3` is no status code.
    pub fn of(stderr: &str, reference: &str, registry: &str) -> UpdateFailure {
        let text = UpdateFailure::scrub(stderr, reference);
        let has = |word: &str| text.contains(word);
        let name = if registry == "docker.io" { "Docker Hub" } else { registry };
        if has("'buildx' is not a docker command") || (has("unknown command") && has("buildx")) {
            return UpdateFailure::NoBuildx;
        }
        if has("error getting credentials") || has("docker-credential-") {
            if let Some(helper) = HELPER.find(&text)
                && has("not found")
            {
                return UpdateFailure::Reason(format!(
                    "{} isn't on this Mac — ~/.docker/config.json names it to sign in.",
                    helper.as_str()
                ));
            }
            return UpdateFailure::Reason(
                "docker's credential helper failed — see ~/.docker/config.json's credsStore."
                    .to_owned(),
            );
        }
        if has("name unknown") {
            return UpdateFailure::Absent(format!("{name} has no such image."));
        }
        if has("manifest unknown") || has("not found") {
            return UpdateFailure::Absent(format!("{name} has no such tag."));
        }
        if ["toomanyrequests", "429 too many requests", "too many requests"]
            .iter()
            .any(|it| has(it))
        {
            return UpdateFailure::Reason(if registry == "docker.io" {
                "Docker Hub's pull limit was reached; signed in (docker login), it's higher."
                    .to_owned()
            } else {
                format!("{name} is limiting requests.")
            });
        }
        let refused = [
            "401 unauthorized",
            "403 forbidden",
            "unauthorized:",
            "insufficient_scope",
            "denied:",
            "access to the resource is denied",
            "failed to authorize",
            "authentication required",
        ];
        if refused.iter().any(|it| has(it)) {
            let why = format!(
                "{name} wants credentials, or has no such image: docker login in a terminal tab if it's private."
            );
            // Asked without credentials, a registry says the same of an image
            // it doesn't have.
            return if has("anonymous token") {
                UpdateFailure::Absent(why)
            } else {
                UpdateFailure::Reason(why)
            };
        }
        let unreachable = [
            "no such host",
            "dial tcp",
            "i/o timeout",
            "timed out",
            "connection refused",
            "connection reset",
            "network is unreachable",
            "tls:",
            "tls handshake",
            "x509:",
            "deadline exceeded",
        ];
        if unreachable.iter().any(|it| has(it)) {
            return UpdateFailure::Unreachable(format!("{name} didn't answer."));
        }
        let line = lines(stderr).map(trim).find(|it| !it.is_empty()).unwrap_or("");
        let said = line.strip_prefix("ERROR: ").unwrap_or(line);
        if said.is_empty() {
            return UpdateFailure::Reason(format!("buildx said nothing of {name}."));
        }
        let characters: Vec<&str> = said.graphemes(true).collect();
        UpdateFailure::Reason(if characters.len() > 200 {
            format!("{}…", characters[..199].concat())
        } else {
            said.to_owned()
        })
    }

    /// Lower case, without the reference in any of its spellings, the URLs (a
    /// request's carries the tag) and the digests.
    pub fn scrub(stderr: &str, reference: &str) -> String {
        let mut text = URLS.replace_all(&stderr.to_lowercase(), " ").into_owned();
        let mut forms: Vec<String> = Vec::new();
        if !reference.is_empty() {
            forms.push(reference.to_owned());
        }
        if let Some(parsed) = ImageReference::parse(reference) {
            forms.extend(parsed.key());
            forms.extend([parsed.familiar(), parsed.repository(), parsed.path.clone()]);
        }
        let mut forms: Vec<String> =
            forms.iter().map(|it| it.to_lowercase()).collect::<BTreeSet<_>>().into_iter().collect();
        forms.sort_by_key(|it| std::cmp::Reverse(it.chars().count()));
        for form in forms.iter().filter(|it| it.contains(':') || it.contains('/')) {
            text = text.replace(form.as_str(), " ");
        }
        DIGESTS.replace_all(&text, " ").into_owned()
    }

    /// What a tag's answer says of it.
    pub fn words(&self) -> Option<&str> {
        match self {
            UpdateFailure::Absent(why)
            | UpdateFailure::Unreachable(why)
            | UpdateFailure::Reason(why) => Some(why),
            UpdateFailure::NoBuildx | UpdateFailure::Cancelled => None,
        }
    }
}

/// A service and its image, with why it couldn't be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub service: String,
    pub reference: String,
    pub reason: Option<String>,
}

/// A compose project's services by where their images stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectUpdates {
    pub available: Vec<Entry>,
    pub current: Vec<Entry>,
    pub failed: Vec<Entry>,
    /// Services whose registry names another image, where nothing says theirs
    /// came from it.
    pub differs: Vec<Entry>,
    /// Current services a container of which runs another image than its tag
    /// names now: Up makes it again.
    pub recreate: Vec<String>,
    /// The oldest of its answers, in seconds since 1970.
    pub checked_at: Option<f64>,
}

impl ProjectUpdates {
    /// The detail's words; None while nothing of it was checked.
    pub fn line(&self, ago: impl Fn(f64) -> String) -> Option<String> {
        let entries = |entries: &[Entry]| {
            entries
                .iter()
                .map(|it| format!("{} ({})", it.service, it.reference))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let checked =
            self.checked_at.map(|it| format!(" — checked {}", ago(it))).unwrap_or_default();
        let mut parts = Vec::new();
        if !self.available.is_empty() {
            parts.push(format!("Newer in the registry: {}{checked}", entries(&self.available)));
        }
        if !self.recreate.is_empty() {
            parts.push(format!(
                "Pulled: Up recreates {} on the new image{}",
                list(&self.recreate),
                if self.recreate.len() == 1 { "" } else { "s" }
            ));
        }
        if !self.differs.is_empty() {
            parts.push(format!(
                "Not as in the registry: {} — built here, or pulled before it moved on",
                entries(&self.differs)
            ));
        }
        for entry in &self.failed {
            parts.push(format!(
                "Couldn't check {} ({}): {}",
                entry.service,
                entry.reference,
                entry.reason.as_deref().unwrap_or("")
            ));
        }
        if self.available.is_empty()
            && self.differs.is_empty()
            && !self.current.is_empty()
            && self.failed.is_empty()
            && self.recreate.is_empty()
        {
            parts.push(format!("Its images are current{checked}"));
        }
        (!parts.is_empty()).then(|| parts.join("  ·  "))
    }
}

fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
