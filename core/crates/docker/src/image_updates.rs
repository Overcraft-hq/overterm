//! Whether an image's tag names something newer in its registry: what
//! `docker buildx imagetools inspect <ref>` says ([`RegistryDigest`]), where a
//! tag stands against it ([`UpdateState`]), why a registry couldn't be asked
//! ([`UpdateFailure`]) and a compose project's line ([`ProjectUpdates`]).
//! Swift's `DockerImageUpdates`' pure parts; asking is [`crate::cli::Cli`]'s.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use jiff::Timestamp;
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::image_reference::ImageReference;
use crate::models::ImageSummary;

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

/// What the header counts, an image once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub available: usize,
    pub differs: usize,
    pub failed: usize,
    /// Not asked yet, or being asked: "Up to date" waits for them.
    pub unchecked: usize,
}

/// `1 update`, `3 updates`, `No updates`, then ` · 1 differs`,
/// ` · 1 couldn't be checked`, ` · 28 not checked`. "Up to date" only when
/// every image there was to ask is current.
pub fn headline(counts: Counts) -> String {
    let settled = counts.differs == 0 && counts.failed == 0 && counts.unchecked == 0;
    let mut parts = vec![match counts.available {
        0 if settled => "Up to date".to_owned(),
        0 => "No updates".to_owned(),
        1 => "1 update".to_owned(),
        many => format!("{many} updates"),
    }];
    if counts.differs > 0 {
        let verb = if counts.differs == 1 { "differs" } else { "differ" };
        parts.push(format!("{} {verb}", counts.differs));
    }
    if counts.failed > 0 {
        parts.push(format!("{} couldn't be checked", counts.failed));
    }
    if counts.unchecked > 0 {
        parts.push(format!("{} not checked", counts.unchecked));
    }
    parts.join(" · ")
}

/// For every tag of a named image, the digests its `RepoDigests` record for
/// the tag's own repository: what it named when it came from its registry —
/// none for one built or tagged here (classic store).
pub fn local_digests(images: &[ImageSummary]) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for image in images.iter().filter(|it| !it.is_dangling()) {
        let digests: Vec<(String, String)> = image
            .repo_digests
            .iter()
            .flatten()
            .filter_map(|it| ImageReference::digested(it))
            .collect();
        for tag in image.tags() {
            let Some(reference) = ImageReference::parse(&tag) else { continue };
            let Some(key) = reference.key() else { continue };
            let repository = reference.repository();
            let entry = found.entry(key).or_default();
            entry.extend(digests.iter().filter(|it| it.0 == repository).map(|it| it.1.clone()));
        }
    }
    found
}

/// The tags whose repo digests don't say they were pulled: all of them in
/// the containerd store, and any image's whose repo digest is its own ID.
pub fn unproven_tags(images: &[ImageSummary], containerd: bool) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for image in images.iter().filter(|it| !it.is_dangling()) {
        let own = image
            .repo_digests
            .iter()
            .flatten()
            .any(|it| ImageReference::digested(it).is_some_and(|it| it.1 == image.id));
        if !containerd && !own {
            continue;
        }
        found.extend(image.tags().iter().filter_map(|it| ImageReference::parse(it)?.key()));
    }
    found
}

/// Which image each tag names, by key.
pub fn tagged_images(images: &[ImageSummary]) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for image in images {
        for tag in image.tags() {
            if let Some(key) = ImageReference::parse(&tag).and_then(|it| it.key()) {
                found.insert(key, image.id.clone());
            }
        }
    }
    found
}

/// One tag to ask about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub key: String,
    /// As the CLI is given it.
    pub reference: String,
    pub registry: String,
}

/// What the person is told at a check's end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Tags whose registries were asked.
    pub asked: usize,
    /// Names with nothing to ask: built or tagged here, not here, pinned.
    pub skipped: usize,
    /// What stopped the whole check.
    pub failure: Option<String>,
    pub cancelled: bool,
}

/// buildx's absence, said once for the whole check.
pub const NO_BUILDX: &str = "Check for Updates needs docker buildx (imagetools). Docker Desktop and OrbStack ship it; elsewhere: brew install docker-buildx.";

/// `docker buildx imagetools inspect <ref>`: its default output — a
/// `--format` makes buildx fetch every platform's manifest and config.
pub fn arguments(reference: &str) -> Vec<String> {
    ["buildx", "imagetools", "inspect", reference].map(str::to_owned).to_vec()
}

/// What a check knows: each tag's answer and the local side, by
/// [`ImageReference::key`]. Asked only when someone asks — every answer is a
/// GET of the registry's manifest — through the person's own buildx, so the
/// CLI's credential helpers sign in. Kept in memory for the app's run.
/// Swift's `DockerImageUpdates` but its tasks and its projects.
#[derive(Clone, Debug, Default)]
pub struct Updates {
    pub checks: BTreeMap<String, (Check, Timestamp)>,
    /// Each local tag's repo digests in its own repository.
    pub local: BTreeMap<String, BTreeSet<String>>,
    /// The image each local tag names.
    pub image_ids: BTreeMap<String, String>,
    pub unproven: BTreeSet<String>,
    /// Each tag's repo digests that a registry's answer named, this run.
    pub confirmed: BTreeMap<String, BTreeSet<String>>,
    /// Tags a project's files build: not the registry's, never asked.
    pub built_keys: BTreeSet<String>,
    /// Tags a project's files pull.
    pub pulled_keys: BTreeSet<String>,
    pub checking: BTreeSet<String>,
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// When a check last asked a registry something.
    pub last_run: Option<Timestamp>,
}

impl Updates {
    /// The engine's images now.
    pub fn set_local(&mut self, images: &[ImageSummary], containerd: bool) {
        self.local = local_digests(images);
        self.image_ids = tagged_images(images);
        self.unproven = unproven_tags(images, containerd);
        let keys: Vec<String> = self.checks.keys().cloned().collect();
        self.confirm(&keys);
    }

    /// Another engine: its images aren't these. The answers stay.
    pub fn forget_local(&mut self) {
        self.local.clear();
        self.image_ids.clear();
        self.unproven.clear();
    }

    fn key(reference: &str) -> Option<String> {
        ImageReference::parse(reference)?.key()
    }

    /// Where a tag stands; a name that doesn't parse, one pinned by digest,
    /// or one a project's files build is `Local`.
    pub fn state(&self, reference: &str) -> UpdateState {
        let Some(key) = Self::key(reference).filter(|it| !self.built_keys.contains(it)) else {
            return UpdateState::Local;
        };
        UpdateState::of(
            self.local.get(&key),
            self.checks.get(&key).map(|it| &it.0),
            self.checking.contains(&key),
            self.is_known(&key),
        )
    }

    pub fn is_built(&self, reference: &str) -> bool {
        Self::key(reference).is_some_and(|it| self.built_keys.contains(&it))
    }

    fn is_known(&self, key: &str) -> bool {
        let local = self.local.get(key);
        !self.unproven.contains(key)
            || self.pulled_keys.contains(key)
            || self
                .confirmed
                .get(key)
                .is_some_and(|it| local.is_some_and(|here| !it.is_disjoint(here)))
    }

    /// Why an image has nothing to ask its registry; None when it has.
    pub fn uncheckable(&self, image: &ImageSummary) -> Option<&'static str> {
        let digests = local_digests(std::slice::from_ref(image));
        let tags = image.tags();
        let has = tags.iter().any(|tag| {
            let key = Self::key(tag).unwrap_or_default();
            digests.get(&key).is_some_and(|it| !it.is_empty()) && !self.is_built(tag)
        });
        if has {
            return None;
        }
        Some(if tags.iter().any(|it| self.is_built(it)) {
            "Its project's files build it: no registry to ask."
        } else {
            "Built or tagged here: no registry to ask."
        })
    }

    /// The answer for a tag, if it was asked.
    pub fn check_of(&self, reference: &str) -> Option<&(Check, Timestamp)> {
        self.checks.get(&Self::key(reference)?)
    }

    /// The images a tag of which has a newer image in its registry.
    pub fn with_updates<'a>(&self, images: &'a [ImageSummary]) -> Vec<&'a ImageSummary> {
        images
            .iter()
            .filter(|it| it.tags().iter().any(|tag| self.state(tag) == UpdateState::Available))
            .collect()
    }

    /// An update, else a registry with another image, else a failure, else
    /// not asked yet.
    pub fn counts(&self, images: &[ImageSummary]) -> Counts {
        let mut counts = Counts::default();
        for image in images {
            let states: Vec<UpdateState> = image.tags().iter().map(|it| self.state(it)).collect();
            if states.contains(&UpdateState::Available) {
                counts.available += 1;
            } else if states.contains(&UpdateState::Differs) {
                counts.differs += 1;
            } else if states.iter().any(UpdateState::is_failure) {
                counts.failed += 1;
            } else if states
                .iter()
                .any(|it| matches!(it, UpdateState::Unchecked | UpdateState::Checking))
            {
                counts.unchecked += 1;
            }
        }
        counts
    }

    /// What `references` come to: each tag once, those with nothing to ask
    /// counted; and the check begun for the rest.
    pub fn begin(&mut self, references: &[String]) -> (Vec<Target>, usize) {
        let mut seen = BTreeSet::new();
        let (mut targets, mut skipped) = (Vec::new(), 0);
        for text in references {
            let Some(reference) = ImageReference::parse(text) else {
                skipped += 1;
                continue;
            };
            let Some(key) = reference.key() else {
                skipped += 1;
                continue;
            };
            if !seen.insert(key.clone()) {
                continue;
            }
            if self.local.get(&key).is_none_or(BTreeSet::is_empty) || self.built_keys.contains(&key)
            {
                skipped += 1;
                continue;
            }
            targets.push(Target {
                key,
                reference: reference.familiar(),
                registry: reference.domain.clone(),
            });
        }
        self.checking = targets.iter().map(|it| it.key.clone()).collect();
        (self.total, self.done) = (targets.len(), 0);
        (targets, skipped)
    }

    /// One tag's answer.
    pub fn answered(&mut self, target: &Target, remote: RegistryDigest, now: Timestamp) {
        self.checking.remove(&target.key);
        let check =
            Check { reference: target.reference.clone(), remote: Some(remote), ..Check::default() };
        self.checks.insert(target.key.clone(), (check, now));
        self.confirm(std::slice::from_ref(&target.key));
    }

    /// Why one tag couldn't be asked.
    pub fn failed(&mut self, target: &Target, failure: &str, absent: bool, now: Timestamp) {
        self.checking.remove(&target.key);
        let check = Check {
            reference: target.reference.clone(),
            failure: Some(failure.to_owned()),
            absent,
            remote: None,
        };
        self.checks.insert(target.key.clone(), (check, now));
    }

    /// The check over: nothing is being asked.
    pub fn end(&mut self, outcome: &Outcome, now: Timestamp) {
        self.checking.clear();
        self.running = false;
        if outcome.asked > 0 {
            self.last_run = Some(now);
        }
    }

    /// The repo digests an answer names, kept: they are the registry's.
    fn confirm(&mut self, keys: &[String]) {
        for key in keys {
            let Some((check, _)) = self.checks.get(key) else { continue };
            let (Some(remote), Some(here)) = (&check.remote, self.local.get(key)) else {
                continue;
            };
            let named: Vec<String> = here
                .iter()
                .filter(|it| remote.names_any(&BTreeSet::from([(*it).clone()])))
                .cloned()
                .collect();
            if !named.is_empty() {
                self.confirmed.entry(key.clone()).or_default().extend(named);
            }
        }
    }
}

/// What one question came to, as [`ask_all`] hands it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Named(RegistryDigest),
    /// Why not; `absent` when the registry has no such image.
    Failed {
        why: String,
        absent: bool,
    },
}

/// Asks each target's registry, `parallel` at a time, one more as one ends,
/// until all are asked, `cancel`, or buildx isn't there. A registry that
/// didn't answer isn't asked again: its other tags get its answer. `heard`
/// gets each answer as it comes. Blocks.
pub fn ask_all(
    targets: Vec<Target>,
    parallel: usize,
    cancel: &overterm_platform::process::Cancel,
    ask: &(dyn Fn(&Target) -> Result<RegistryDigest, UpdateFailure> + Sync),
    heard: &(dyn Fn(&Target, Answer) + Sync),
) -> Outcome {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Mutex, PoisonError};

    struct Shared {
        pending: VecDeque<Target>,
        silent: HashMap<String, String>,
        asked: usize,
        failure: Option<String>,
    }
    let shared = Mutex::new(Shared {
        pending: targets.into(),
        silent: HashMap::new(),
        asked: 0,
        failure: None,
    });
    let lock = || shared.lock().unwrap_or_else(PoisonError::into_inner);
    // The next worth asking: one of a registry that didn't answer gets the
    // same answer — behind a firewall each would wait out its 30 s.
    let next = || loop {
        let mut it = lock();
        if it.failure.is_some() || cancel.is_cancelled() {
            return None;
        }
        let target = it.pending.pop_front()?;
        match it.silent.get(&target.registry).cloned() {
            None => return Some(target),
            Some(why) => {
                drop(it);
                heard(&target, Answer::Failed { why, absent: false });
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..parallel.max(1) {
            scope.spawn(|| {
                while let Some(target) = next() {
                    let result = ask(&target);
                    if lock().failure.is_some() || cancel.is_cancelled() {
                        return;
                    }
                    let answer = match result {
                        Ok(remote) => Answer::Named(remote),
                        Err(UpdateFailure::Absent(why)) => Answer::Failed { why, absent: true },
                        Err(UpdateFailure::Unreachable(why)) => {
                            lock().silent.insert(target.registry.clone(), why.clone());
                            Answer::Failed { why, absent: false }
                        }
                        Err(UpdateFailure::Reason(why)) => Answer::Failed { why, absent: false },
                        Err(UpdateFailure::Cancelled) => continue,
                        Err(UpdateFailure::NoBuildx) => {
                            lock().failure = Some(NO_BUILDX.to_owned());
                            return;
                        }
                    };
                    lock().asked += 1;
                    heard(&target, answer);
                }
            });
        }
    });
    let it = lock();
    Outcome {
        asked: it.asked,
        skipped: 0,
        failure: it.failure.clone(),
        cancelled: cancel.is_cancelled(),
    }
}
