//! A container saved as an image (`docker commit`), as Overterm makes one:
//! what it is called, and what of the container is left out of it. The
//! engine only lets a commit override the container's env and labels, never
//! remove them: a secret is blanked (`ENV KEY=""`), a label neutralized
//! (`LABEL key=""`). What a command holds stays, and is said. Swift's
//! `DockerCommit`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::{is_secret, mask_url, mask_urls, values};
use regex::Regex;

use crate::detail::ContainerDetail;
use crate::image_reference::split;
use crate::models::{ContainerState, ContainerSummary};

/// What Compose and Testcontainers find their containers by. In an image,
/// every container run from it would be counted as theirs.
pub const BOOKKEEPING: [&str; 2] = ["com.docker.compose.", "org.testcontainers"];

static SEPARATORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[._-]+").expect("a pattern of our own"));
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").expect("a pattern of our own")
});

/// `ot-shop-web-1` → `ot-shop-web-1:20261028-2321`, the time it is saved on
/// this computer's clock: a second save never writes over the first.
pub fn suggested_name(name: &str, local: jiff::civil::DateTime) -> String {
    let lowered = name.to_lowercase();
    let repository = SEPARATORS.replace_all(&lowered, "-");
    let repository = repository.trim_matches('-');
    let repository = if repository.is_empty() { "snapshot" } else { repository };
    format!("{repository}:{}", local.strftime("%Y%m%d-%H%M"))
}

/// Why the engine would refuse `repository:tag`, said before it is asked;
/// None when it would take it. A registry's host may be in any case, the
/// rest of the name only in lower case.
pub fn problem(reference: &str) -> Option<&'static str> {
    if reference.contains('@') {
        return Some("A tag, not a digest: name:tag.");
    }
    if reference.chars().any(char::is_whitespace) {
        return Some("No spaces in an image's name.");
    }
    let (name, tag) = split(reference);
    let components: Vec<&str> = name.split('/').collect();
    if name.is_empty() || components.contains(&"") {
        return Some("An image's name, then its tag: shop/web:1.");
    }
    let host = components.len() > 1
        && (components[0].contains('.')
            || components[0].contains(':')
            || components[0] == "localhost");
    if components.iter().skip(usize::from(host)).any(|it| *it != it.to_lowercase()) {
        return Some("An image's name is lower-case.");
    }
    if !TAG.is_match(&tag) {
        return Some("A tag is letters, digits, “_”, “.” and “-”, 128 at most.");
    }
    None
}

/// The env keys whose values look like secrets — by their name, or a URL's
/// password in them — and that its image didn't set itself. Sorted, once
/// each.
pub fn secret_keys(env: &[String], image_env: &[String]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for entry in env.iter().filter(|it| !image_env.contains(it)) {
        let Some((key, value)) = entry.split_once('=') else { continue };
        if !value.is_empty() && (is_secret(key) || mask_url(value) != value) {
            keys.insert(key.to_owned());
        }
    }
    keys.into_iter().collect()
}

/// The Dockerfile lines the commit puts over the container's config: its
/// secrets blanked, Compose's and Testcontainers' labels emptied.
pub fn changes(
    env: &[String],
    image_env: &[String],
    labels: &BTreeMap<String, String>,
) -> Vec<String> {
    let blanked = |keys: Vec<String>| {
        keys.iter().map(|it| format!("{it}=\"\"")).collect::<Vec<_>>().join(" ")
    };
    let mut lines = Vec::new();
    let secrets = secret_keys(env, image_env);
    if !secrets.is_empty() {
        lines.push(format!("ENV {}", blanked(secrets)));
    }
    let theirs = bookkeeping_labels(labels);
    if !theirs.is_empty() {
        lines.push(format!("LABEL {}", blanked(theirs)));
    }
    lines
}

/// Compose's and Testcontainers' among `labels`, sorted.
pub fn bookkeeping_labels(labels: &BTreeMap<String, String>) -> Vec<String> {
    labels.keys().filter(|key| BOOKKEEPING.iter().any(|it| key.starts_with(it))).cloned().collect()
}

/// Whether a command's words hold a password — a secret flag's value,
/// `KEY=value`, a URL's, or one of the env's secret values.
pub fn holds_secret(words: &[String], values: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let masked: Vec<String> = mask_arguments(words).iter().map(|it| mask_urls(it)).collect();
    if masked != words {
        return true;
    }
    words.iter().any(|word| values.iter().any(|value| word.contains(value.as_str())))
}

/// What a save leaves out, and what it can't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The env keys blanked ([`secret_keys`]).
    pub secrets: Vec<String>,
    /// Compose's and Testcontainers' labels emptied.
    pub labels: Vec<String>,
    /// The Dockerfile lines put over its config ([`changes`]).
    pub changes: Vec<String>,
    /// Where its volumes and bind mounts are.
    pub volumes: Vec<String>,
    /// What holds a password a commit keeps — `command`, `health check`.
    pub keeps: Vec<String>,
    /// A running one is paused while it is copied.
    pub running: bool,
}

/// Where its volumes and bind mounts are: what a commit doesn't take.
pub fn volumes(container: &ContainerSummary) -> Vec<String> {
    let mounts = container.mounts.as_deref().unwrap_or_default();
    let kept = mounts.iter().filter(|it| matches!(it.kind.as_deref(), Some("volume" | "bind")));
    kept.map(|it| it.destination.clone()).collect()
}

/// What saving `container` leaves out and what it can't, from its inspect
/// and its image's own env (a value the container didn't give stays).
pub fn plan(container: &ContainerSummary, detail: &ContainerDetail, image_env: &[String]) -> Plan {
    let env = detail.config.env.clone().unwrap_or_default();
    let labels = detail.config.labels.clone().unwrap_or_default();
    let secrets = secret_keys(&env, image_env);
    let entrypoint = detail.config.entrypoint.clone().unwrap_or_default();
    let command: Vec<String> =
        entrypoint.into_iter().chain(detail.config.cmd.clone().unwrap_or_default()).collect();
    // A dev stack's password is often a name it says anyway
    // (`POSTGRES_PASSWORD=postgres`, and `postgres` runs): no secret.
    let (image, _) = split(&container.image);
    let last = image.rsplit('/').next().unwrap_or_default().to_owned();
    let mut names: Vec<String> =
        [Some(container.name()), container.compose_project().map(str::to_owned)]
            .into_iter()
            .chain([container.compose_service().map(str::to_owned), Some(last)])
            .flatten()
            .collect();
    names.extend(command.iter().map(|it| it.rsplit('/').next().unwrap_or(it).to_owned()));
    let besides: Vec<&str> = names.iter().map(String::as_str).collect();
    let pairs: Vec<(String, String)> =
        detail.env().into_iter().filter(|(key, _)| secrets.contains(key)).collect();
    let values: Vec<String> = values(&pairs, &besides).into_iter().map(str::to_owned).collect();
    let test =
        detail.config.healthcheck.as_ref().and_then(|it| it.test.clone()).unwrap_or_default();
    let keeps = [
        holds_secret(&command, &values).then(|| "command".to_owned()),
        holds_secret(&test, &values).then(|| "health check".to_owned()),
    ];
    Plan {
        changes: changes(&env, image_env, &labels),
        labels: bookkeeping_labels(&labels),
        secrets,
        volumes: volumes(container),
        keeps: keeps.into_iter().flatten().collect(),
        running: container.container_state() == ContainerState::Running,
    }
}

/// The question's detail: what is in the image, and what isn't.
pub fn explanation(plan: &Plan) -> String {
    let mut listed = plan.volumes.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if plan.volumes.len() > 3 {
        listed.push_str(", …");
    }
    let mut said = vec![format!(
        "Its files as they are now, in a new image — not its volumes{}",
        if plan.volumes.is_empty() { ".".to_owned() } else { format!(" ({listed}).") }
    )];
    let compose = plan.labels.iter().any(|it| it.starts_with("com.docker.compose."));
    let tests = plan.labels.iter().any(|it| it.starts_with("org.testcontainers"));
    let labels = match (compose, tests) {
        (true, true) => Some("Compose's and Testcontainers' labels"),
        (true, false) => Some("Compose's labels"),
        (false, true) => Some("Testcontainers' labels"),
        (false, false) => None,
    };
    let secrets = (!plan.secrets.is_empty())
        .then(|| format!("its env's secrets ({})", plan.secrets.join(", ")));
    let left = [secrets, labels.map(str::to_owned)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" and ");
    if let Some(first) = left.chars().next() {
        said.push(format!("{}{} are left out.", first.to_uppercase(), &left[first.len_utf8()..]));
    }
    if !plan.keeps.is_empty() {
        said.push(format!(
            "A password in its {} stays in the image: a commit keeps what it runs as it is.",
            plan.keeps.join(" and ")
        ));
    }
    if plan.running {
        said.push("It is paused while it is copied.".to_owned());
    }
    said.join(" ")
}

/// What the page says once it is saved.
pub fn note(name: &str, repository: &str, tag: &str, id: &str, plan: &Plan) -> String {
    let short: String = id.replace("sha256:", "").chars().take(12).collect();
    let left: Vec<String> = [
        (!plan.volumes.is_empty()).then(|| "without its volumes".to_owned()),
        (!plan.secrets.is_empty())
            .then(|| format!("its secrets left out ({})", plan.secrets.join(", "))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let kept = if plan.keeps.is_empty() {
        String::new()
    } else {
        format!(" The password in its {} is in it.", plan.keeps.join(" and "))
    };
    let left = if left.is_empty() { ".".to_owned() } else { format!(" — {}.", left.join(", ")) };
    format!("{name} is the image {repository}:{tag} ({short}){left}{kept}")
}
