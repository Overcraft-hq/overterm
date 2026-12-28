//! A container saved as an image: what the plan leaves out and what it says
//! stays (Swift's `DockerContainerSettingsTests` cases, one for one), and the
//! commit through the fake engine, never the person's.

use std::collections::BTreeMap;

use futures::executor::block_on;
use overterm_docker::commit::{self, Plan};
use overterm_docker::detail::{Config, ContainerDetail, HealthConfig, StateDetail};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::models::{ContainerSummary, MountPoint};
use overterm_net::Net;
use serde_json::json;

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|it| (*it).to_owned()).collect()
}

fn detail(
    env: &[&str],
    cmd: Option<&[&str]>,
    entrypoint: Option<&[&str]>,
    health: Option<&[&str]>,
    labels: &[(&str, &str)],
) -> ContainerDetail {
    let labels: BTreeMap<String, String> =
        labels.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect();
    ContainerDetail {
        id: "id".into(),
        name: "/web".into(),
        state: StateDetail { status: "running".into(), ..StateDetail::default() },
        config: Config {
            image: Some("nginx".into()),
            env: Some(words(env)),
            cmd: cmd.map(words),
            entrypoint: entrypoint.map(words),
            labels: Some(labels),
            healthcheck: health
                .map(|it| HealthConfig { test: Some(words(it)), ..HealthConfig::default() }),
            ..Config::default()
        },
        ..ContainerDetail::default()
    }
}

const NGINX: &[&str] = &["nginx", "-g", "daemon off;"];

fn summary(image: &str, mounts: Vec<MountPoint>) -> ContainerSummary {
    serde_json::from_value(json!({
        "Id": "id", "Names": ["/web"], "Image": image, "Created": 1, "State": "running",
        "Status": "Up", "Mounts": mounts.iter().map(|it| json!({
            "Type": it.kind, "Name": it.name, "Source": it.source, "Destination": it.destination,
        })).collect::<Vec<_>>(),
    }))
    .unwrap()
}

fn mount(kind: &str, destination: &str) -> MountPoint {
    serde_json::from_value(json!({"Type": kind, "Destination": destination})).unwrap()
}

#[test]
fn what_the_question_and_the_note_say() {
    let container = summary(
        "nginx",
        vec![mount("volume", "/data"), mount("tmpfs", "/tmp"), mount("bind", "/app")],
    );
    let plan = commit::plan(
        &container,
        &detail(
            &["API_TOKEN=s3cr3t", "PORT=80"],
            Some(NGINX),
            None,
            None,
            &[("com.docker.compose.project", "shop")],
        ),
        &[],
    );
    assert_eq!(plan.secrets, ["API_TOKEN"]);
    assert_eq!(plan.labels, ["com.docker.compose.project"]);
    assert_eq!(plan.volumes, ["/data", "/app"]);
    assert!(plan.keeps.is_empty(), "nothing in its command");
    let said = commit::explanation(&plan);
    assert!(said.contains("not its volumes (/data, /app)."), "{said}");
    assert!(
        said.contains("Its env's secrets (API_TOKEN) and Compose's labels are left out."),
        "{said}"
    );
    assert!(said.contains("paused"), "a running one is paused: {said}");
    assert!(!said.contains("A password"), "{said}");
    assert_eq!(
        commit::note("web", "ot/web", "1", "sha256:0123456789abcdef", &plan),
        "web is the image ot/web:1 (0123456789ab) — without its volumes, its secrets left out (API_TOKEN)."
    );
}

#[test]
fn a_password_in_its_command_is_said_to_stay() {
    let redis = commit::plan(
        &summary("redis:7", vec![]),
        &detail(
            &[],
            Some(&["redis-server", "--requirepass", "p4ssw0rd"]),
            None,
            Some(&["CMD", "redis-cli", "-a", "p4ssw0rd", "ping"]),
            &[],
        ),
        &[],
    );
    assert_eq!(redis.keeps, ["command", "health check"]);
    assert!(redis.changes.is_empty(), "nothing a commit can blank");
    let said = commit::explanation(&redis);
    assert!(
        said.contains("A password in its command and health check stays in the image"),
        "{said}"
    );
    assert!(!said.contains("left out"), "{said}");
    let shell = commit::plan(
        &summary("redis:7", vec![]),
        &detail(
            &[],
            Some(&["sh", "-c", r#"redis-server --requirepass "$REDIS_PASSWORD""#]),
            None,
            Some(&["CMD-SHELL", "redis-cli ping"]),
            &[],
        ),
        &[],
    );
    assert!(shell.keeps.is_empty(), "expanded in the container: nothing in it");
    let token = commit::plan(
        &summary("nginx", vec![]),
        &detail(
            &["API_TOKEN=s3cr3t-value"],
            Some(&["app", "--header", "Bearer s3cr3t-value"]),
            None,
            None,
            &[],
        ),
        &[],
    );
    assert_eq!(token.keeps, ["command"], "the env's secret, in its command too");
    let url = commit::plan(
        &summary("nginx", vec![]),
        &detail(
            &[],
            Some(&["--db", "postgres://app:hunter2@db/app"]),
            Some(&["migrate"]),
            None,
            &[],
        ),
        &[],
    );
    assert_eq!(url.keeps, ["command"], "a URL's password");
    let named = commit::plan(
        &summary("postgres:16", vec![]),
        &detail(&["POSTGRES_PASSWORD=postgres"], Some(&["postgres"]), None, None, &[]),
        &[],
    );
    assert!(
        named.keeps.is_empty(),
        "a password that is the program's name is no secret in its command"
    );
    assert_eq!(named.secrets, ["POSTGRES_PASSWORD"], "though the env's is blanked");
    assert_eq!(
        commit::note("web", "ot/web", "1", "abc", &Plan::default()),
        "web is the image ot/web:1 (abc)."
    );
}

struct Fake {
    engine: FakeEngine,
    _folder: Option<tempfile::TempDir>,
}

#[cfg(unix)]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let folder = tempfile::tempdir().expect("a folder");
    let engine = FakeEngine::unix(&folder.path().join("docker.sock"), containers).expect("a fake");
    Fake { engine, _folder: Some(folder) }
}

#[cfg(not(unix))]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let engine = FakeEngine::tcp(containers).expect("a fake");
    Fake { engine, _folder: None }
}

#[test]
fn a_commit_made_anew_leaves_its_helper_nowhere() {
    let mut web = FakeContainer::new("w1", "web", "nginx");
    web.env = vec!["API_TOKEN=s3cr3t".into()];
    let fake = fake(vec![web]);
    let host = fake.engine.host();
    let endpoint =
        Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".into() };
    let engine = Engine::new(&Net::new().unwrap(), endpoint);
    let detail = block_on(engine.container_detail("w1")).unwrap();
    assert_eq!(detail.env(), [("API_TOKEN".to_owned(), "s3cr3t".to_owned())]);
    let changes = words(&["ENV API_TOKEN=\"\""]);
    let id = block_on(engine.commit_anew("w1", "web-saving-1", ("ot/web", "1"), "Saved", &changes))
        .unwrap();
    assert!(id.starts_with("sha256:"));
    let requests = fake.engine.requests();
    let commits: Vec<&str> = requests
        .iter()
        .filter(|it| it.path.contains("/commit"))
        .map(|it| it.path.as_str())
        .collect();
    assert_eq!(commits.len(), 2, "untagged with the changes, then named: {commits:?}");
    assert!(commits[0].contains("changes=") && !commits[0].contains("repo="));
    assert!(
        commits[1].contains("repo=ot%2Fweb") || commits[1].contains("repo=ot/web"),
        "{}",
        commits[1]
    );
    assert!(
        requests.iter().any(|it| it.method == "DELETE" && it.path.contains("/containers/")),
        "the helper removed"
    );
}
