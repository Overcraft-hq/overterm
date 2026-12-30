//! What Docker's tools say of what the app holds in memory: the last Check
//! for Updates, a scan the person ran, Model Runner's models — as Swift's
//! `DockerMCP.describeUpdates`, `describeVulnerabilities` and
//! `describeModels` word them.

use jiff::Timestamp;
use overterm_docker::compose;
use overterm_docker::image_updates::{Check, RegistryDigest, Updates};
use overterm_docker::model_runner::{Contents, Place};
use overterm_docker::models::ContainerSummary;
use overterm_docker::scans::{Scan, State};
use overterm_docker::scout::Failure;
use overterm_docker::tools;
use serde_json::json;

fn container(id: &str, image: &str, project: Option<&str>) -> ContainerSummary {
    let labels = project.map(|it| {
        json!({"com.docker.compose.project": it, "com.docker.compose.service": "web",
               "com.docker.compose.project.working_dir": "/w"})
    });
    serde_json::from_value(json!({
        "Id": id, "Names": [format!("/{id}")], "Image": image, "ImageID": "sha256:1",
        "Created": 1, "State": "running", "Status": "Up", "Labels": labels,
    }))
    .unwrap()
}

fn ago(_: Timestamp) -> String {
    "3 min ago".into()
}

#[test]
fn updates_say_what_was_found_and_who_uses_it() {
    let containers = [container("w1", "nginx:1.27", Some("shop")), container("c", "redis:7", None)];
    let (projects, _) = compose::group(&containers);
    let mut updates = Updates::default();
    let said = tools::describe_updates(&updates, &projects, &containers, None, ago);
    assert!(said.starts_with("Nothing checked yet."), "{said}");
    let at = Timestamp::from_second(1_800_000_000).unwrap();
    let check = Check {
        reference: "nginx:1.27".into(),
        remote: Some(RegistryDigest {
            digest: "sha256:new".into(),
            media_type: None,
            manifests: Vec::new(),
        }),
        failure: None,
        absent: false,
    };
    updates.checks.insert("docker.io/library/nginx:1.27".into(), (check, at));
    let said = tools::describe_updates(&updates, &projects, &containers, Some("shop"), ago);
    assert!(said.contains("- nginx:1.27: "), "{said}");
    assert!(said.ends_with("— checked 3 min ago — used by shop/web"), "{said}");
    let none = tools::describe_updates(&updates, &projects, &containers, Some("other"), ago);
    assert!(none.starts_with("None of other's images was checked."), "{none}");
}

#[test]
fn a_scan_is_said_never_started() {
    let now = Timestamp::from_second(1_800_000_100).unwrap();
    let never = tools::describe_vulnerabilities(None, "nginx:1.27", now, ago, tools::MOST);
    assert!(never.starts_with("nginx:1.27 hasn't been scanned."), "{never}");
    let since = Timestamp::from_second(1_800_000_090).unwrap();
    let scanning = Scan {
        image_id: "sha256:1".into(),
        image: "nginx:1.27".into(),
        state: State::Scanning { since, progress: None },
    };
    let said = tools::describe_vulnerabilities(Some(&scanning), "nginx", now, ago, tools::MOST);
    assert_eq!(said, "Docker Scout is scanning nginx:1.27 now (started 10 s ago).");
    let done =
        Scan { state: State::Done { report: Default::default(), at: since }, ..scanning.clone() };
    let said = tools::describe_vulnerabilities(Some(&done), "nginx", now, ago, tools::MOST);
    assert_eq!(said, "nginx:1.27 — Docker Scout, scanned 3 min ago: No known vulnerabilities.");
    let failed =
        Scan { state: State::Failed { failure: Failure::SignedOut, at: since }, ..scanning };
    let said = tools::describe_vulnerabilities(Some(&failed), "nginx", now, ago, tools::MOST);
    assert!(said.starts_with("The last scan of nginx:1.27 failed: "), "{said}");
}

#[test]
fn models_say_where_they_are_reached() {
    assert_eq!(
        tools::describe_models(&Place::Remote, None),
        "The engine is remote; its Model Runner isn't read from here."
    );
    assert_eq!(
        tools::describe_models(&Place::Desktop, None),
        "Docker Desktop's Model Runner is off. The user can turn it on (docker desktop enable model-runner)."
    );
    let place = Place::Container { id: "r".into(), port: 12434 };
    assert_eq!(
        tools::describe_models(&place, Some(&Contents::default())),
        "OpenAI-compatible API — from a container: http://host.docker.internal:12434/engines/v1; from this Mac: http://localhost:12434/engines/v1\nNo models pulled."
    );
}
