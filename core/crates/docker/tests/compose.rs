//! The page's lists read as Swift reads them (`Tests/Answers/docker`): the
//! filter field, Testcontainers' runs, Compose's projects.

use overterm_answers::{load, text, texts};
use overterm_docker::compose::{self, ComposeConfig, ComposeProject, ProjectStatus};
use overterm_docker::filter::{DockerFilter, DockerKey};
use overterm_docker::models::{ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary};
use overterm_docker::testcontainers;
use serde_json::{Value, json};

fn rows(input: &Value, field: &str) -> Vec<ContainerSummary> {
    texts(input, field).iter().filter_map(|it| serde_json::from_str(it).ok()).collect()
}

/// The containers every filter case is asked about: the first project case's.
fn containers() -> Vec<ContainerSummary> {
    let answers = load("docker", "compose-projects");
    rows(&answers.cases()[0].input, "containers")
}

fn key(key: DockerKey) -> &'static str {
    match key {
        DockerKey::Text => "text",
        DockerKey::Name => "name",
        DockerKey::Status => "status",
        DockerKey::Project => "project",
        DockerKey::Service => "service",
        DockerKey::Image => "image",
        DockerKey::Port => "port",
        DockerKey::Session => "session",
    }
}

#[test]
fn the_filter() {
    let rows = containers();
    let answers = load("docker", "filter-containers");
    answers.check(|input| {
        let filter = DockerFilter::parse(text(input, "filter"));
        json!({
            "terms": filter.terms.iter().map(|it| json!({"key": key(it.key), "value": it.value, "negated": it.negated, "raw": it.raw})).collect::<Vec<_>>(),
            "matches": rows.iter().filter(|it| filter.matches_container(it)).map(|it| it.name()).collect::<Vec<_>>(),
        })
    });
    answers.survives("filter", 256, |text| {
        let filter = DockerFilter::parse(text);
        rows.iter().filter(|it| filter.matches_container(it)).count()
    });
}

#[test]
fn the_filter_on_images_volumes_and_networks() {
    let rows = containers();
    let parse =
        |items: &[&str]| -> Vec<String> { items.iter().map(|it| (*it).to_owned()).collect() };
    let images: Vec<ImageSummary> = parse(&[
        r#"{"Id":"sha256:aaaa","RepoTags":["nginx:1.27"],"Created":1,"Size":1,"Labels":{"com.docker.compose.project":"shop"}}"#,
        r#"{"Id":"sha256:dddd","RepoTags":["<none>:<none>"],"Created":1,"Size":1}"#,
        r#"{"Id":"sha256:eeee","RepoTags":["redis:7"],"Created":1,"Size":1}"#,
    ])
    .iter()
    .map(|it| serde_json::from_str(it).expect("an image"))
    .collect();
    let volumes: Vec<VolumeSummary> = parse(&[
        r#"{"Name":"shop_data","Driver":"local","Mountpoint":"/m","Labels":{"com.docker.compose.project":"shop"}}"#,
        r#"{"Name":"abcdef","Driver":"nfs","Mountpoint":"/m","Labels":{"com.docker.volume.anonymous":""}}"#,
    ])
    .iter()
    .map(|it| serde_json::from_str(it).expect("a volume"))
    .collect();
    let networks: Vec<NetworkSummary> = parse(&[
        r#"{"Name":"bridge","Id":"n1","Driver":"bridge","IPAM":{"Config":[{"Subnet":"172.17.0.0/16"}]}}"#,
        r#"{"Name":"shop_default","Id":"n2","Driver":"bridge","Internal":true,"Labels":{"com.docker.compose.project":"shop"}}"#,
        r#"{"Name":"empty_net","Id":"n3"}"#,
    ])
    .iter()
    .map(|it| serde_json::from_str(it).expect("a network"))
    .collect();
    let users = |indices: &[usize]| -> Vec<ContainerSummary> {
        indices.iter().map(|it| rows[*it].clone()).collect()
    };
    let image_users = [users(&[0, 1]), users(&[]), users(&[5])];
    let volume_users = [users(&[2]), users(&[])];
    let network_users = [users(&[8]), users(&[0, 2]), users(&[])];
    load("docker", "filter-resources").check(|input| {
        let filter = DockerFilter::parse(text(input, "filter"));
        json!({
            "images": images.iter().zip(&image_users).filter(|(it, users)| filter.matches_image(it, users)).map(|(it, _)| &it.id).collect::<Vec<_>>(),
            "volumes": volumes.iter().zip(&volume_users).filter(|(it, users)| filter.matches_volume(it, users)).map(|(it, _)| &it.name).collect::<Vec<_>>(),
            "networks": networks.iter().zip(&network_users).filter(|(it, users)| filter.matches_network(it, users)).map(|(it, _)| &it.name).collect::<Vec<_>>(),
        })
    });
}

fn config(config: &ComposeConfig) -> Value {
    json!({
        "name": config.name,
        "services": config.services.iter().map(|service| json!({
            "name": service.name, "image": service.image, "buildContext": service.build_context,
            "dependsOn": service.depends_on, "profiles": service.profiles, "replicas": service.replicas,
            "containerName": service.container_name, "watched": service.watched, "summary": service.summary(Some("/w/shop"), None),
            "ports": service.ports.iter().map(|port| json!({
                "published": port.published, "target": port.target, "proto": port.proto, "hostIP": port.host_ip,
                "mode": port.mode, "name": port.name, "appProtocol": port.app_protocol, "label": port.label(), "hostPort": port.host_port(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "volumes": config.volumes.iter().map(|(key, it)| (key.clone(), json!({"name": it.name, "external": it.external}))).collect::<serde_json::Map<_, _>>(),
        "projectVolumes": config.project_volumes(),
    })
}

#[test]
fn compose_config() {
    let answers = load("docker", "compose-config");
    answers.check(|input| {
        ComposeConfig::parse(text(input, "output")).map_or(Value::Null, |it| config(&it))
    });
    answers.survives("output", 256, ComposeConfig::parse);
    load("docker", "compose-arguments")
        .check(|input| json!(ComposeConfig::arguments(&texts(input, "profiles"))));
}

#[test]
fn compose_messages() {
    let answers = load("docker", "compose-message");
    answers.check(|input| {
        json!(ComposeConfig::message(
            input["status"].as_i64().expect("a status") as i32,
            text(input, "stderr")
        ))
    });
    answers.survives("stderr", 128, |text| ComposeConfig::message(1, text));
}

#[test]
fn compose_masked() {
    let answers = load("docker", "compose-masked");
    answers
        .check(|input| json!(ComposeConfig::masked(text(input, "yaml"), &texts(input, "secrets"))));
    answers.survives("yaml", 128, |text| ComposeConfig::masked(text, &[]));
    load("docker", "compose-redact")
        .check(|input| json!(compose::redact(text(input, "text"), &texts(input, "values"))));
}

#[test]
fn compose_words() {
    load("docker", "compose-relative").check(|input| {
        json!(compose::relative(text(input, "path"), input["folder"].as_str(), None))
    });
    load("docker", "compose-input")
        .check(|input| json!(ComposeConfig::is_compose_input(text(input, "name"))));
    load("docker", "compose-touches").check(|input| {
        json!(ComposeConfig::touches(&texts(input, "paths"), text(input, "folder")))
    });
    load("docker", "compose-dependencies")
        .check(|input| json!(compose::dependencies(input["label"].as_str())));
}

fn project(project: &ComposeProject) -> Value {
    let status = match project.status() {
        ProjectStatus::Running => "running",
        ProjectStatus::Partial => "partial",
        ProjectStatus::Stopped => "stopped",
    };
    json!({
        "name": project.name, "workingDir": project.working_dir, "configFiles": project.config_files, "planned": project.planned,
        "services": project.services.iter().map(|it| json!({
            "name": it.name, "containers": it.containers.iter().map(ContainerSummary::name).collect::<Vec<_>>(), "dependsOn": it.depends_on,
        })).collect::<Vec<_>>(),
        "status": status, "running": project.running(), "expected": project.expected(),
        "failing": project.failing().iter().map(|it| it.name()).collect::<Vec<_>>(),
    })
}

fn names(projects: Vec<&ComposeProject>) -> Vec<String> {
    projects.iter().map(|it| it.name.clone()).collect()
}

#[test]
fn compose_projects() {
    load("docker", "compose-projects").check(|input| {
        let (projects, loose) = compose::group(&rows(input, "containers"));
        json!({
            "projects": projects.iter().map(project).collect::<Vec<_>>(),
            "loose": loose.iter().map(ContainerSummary::name).collect::<Vec<_>>(),
            "inShop": names(compose::projects_in(&projects, "/w/shop")),
            "inShopSlash": names(compose::projects_in(&projects, "/w/shop/")),
            "inRoot": names(compose::projects_in(&projects, "/")),
            "inOld": names(compose::projects_in(&projects, "/w/old-shop")),
        })
    });
    load("docker", "compose-planned").check(|input| {
        let config = ComposeConfig::parse(text(input, "output")).expect("a project");
        project(&config.project(text(input, "folder")))
    });
    let labelled = |value: &Value| ComposeProject {
        name: text(value, "name").to_owned(),
        working_dir: value["workingDir"].as_str().map(str::to_owned),
        config_files: value
            .get("configFiles")
            .map(|_| texts(value, "configFiles"))
            .unwrap_or_default(),
        services: Vec::new(),
        planned: false,
    };
    load("docker", "compose-replaces").check(|input| {
        json!(compose::replaces(&labelled(&input["project"]), &labelled(&input["planned"])))
    });
}

#[test]
fn testcontainers_runs() {
    load("docker", "ryuk-image")
        .check(|input| json!(testcontainers::is_ryuk_image(text(input, "image"))));
    let networks: Vec<NetworkSummary> = [
        r#"{"Name":"tc-net","Id":"n1","Labels":{"org.testcontainers.sessionId":"3f2a9b1c-0000"}}"#,
        r#"{"Name":"other","Id":"n2","Labels":{"org.testcontainers.session-id":"zzz"}}"#,
        r#"{"Name":"bare","Id":"n3"}"#,
    ]
    .iter()
    .map(|it| serde_json::from_str(it).expect("a network"))
    .collect();
    load("docker", "testcontainers-sessions").check(|input| {
        let rows = rows(input, "containers");
        let (sessions, rest) = testcontainers::sessions(&rows);
        json!({
            "sessions": sessions.iter().map(|session| json!({
                "id": session.id, "containers": session.containers.iter().map(ContainerSummary::name).collect::<Vec<_>>(),
                "members": session.members().iter().map(|it| it.name()).collect::<Vec<_>>(),
                "reaper": session.reaper().map(ContainerSummary::name), "lang": session.lang(), "version": session.version(),
                "started": session.started(), "running": session.running(), "reused": session.reused(), "shortID": session.short_id(),
                "subtitle": session.subtitle(),
                "networks": testcontainers::networks(&session.id, &networks).iter().map(|it| &it.name).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "rest": rest.iter().map(ContainerSummary::name).collect::<Vec<_>>(),
            "groups": rows.iter().map(testcontainers::group_id).collect::<Vec<_>>(),
            "reused": rows.iter().map(testcontainers::is_reused).collect::<Vec<_>>(),
        })
    });
}
