//! The commands typed into a terminal tab, as Swift writes them
//! (`Tests/Answers/docker`).

use overterm_answers::{load, text, texts};
use overterm_docker::builds::BuildRecord;
use overterm_docker::commands;
use overterm_docker::compose::ComposeProject;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::models::ContainerSummary;
use overterm_docker::platform::Platform;
use serde_json::{Map, Value, json};

fn endpoint(value: &Value) -> Option<Endpoint> {
    let value = value.as_object()?;
    Some(Endpoint {
        address: Endpoint::address_of(value.get("host")?.as_str()?),
        context: value.get("context").and_then(Value::as_str).map(str::to_owned),
        source: value.get("source")?.as_str()?.to_owned(),
    })
}

fn project(planned: bool) -> ComposeProject {
    ComposeProject {
        name: "shop".to_owned(),
        working_dir: Some("/w/shop".to_owned()),
        config_files: vec![
            "/w/shop/compose.yaml".to_owned(),
            "/w/shop/my override.yaml".to_owned(),
        ],
        services: Vec::new(),
        planned,
    }
}

#[test]
fn commands() {
    load("docker", "commands").check(|input| {
        let endpoint = endpoint(&input["endpoint"]);
        let endpoint = endpoint.as_ref();
        if let Some(verb) = input["verb"].as_str() {
            let (services, profiles) = (texts(input, "services"), texts(input, "profiles"));
            let files = ["/o/x.yaml".to_owned()];
            return json!({
                "labelled": commands::compose(&project(false), verb, &services, &profiles, endpoint, None),
                "withFiles": commands::compose(&project(false), verb, &services, &profiles, endpoint, Some(&files)),
                "planned": commands::compose(&project(true), verb, &services, &profiles, endpoint, None),
                "needsFiles": commands::needs_files(verb, &profiles),
            });
        }
        let container: ContainerSummary = serde_json::from_str(text(input, "container")).expect("a container");
        let arm = Platform::new("arm64", None, "linux");
        let index = ["a1", "b2", "c3"].iter().position(|it| *it == container.id).expect("a known container");
        let files = ["/w/shop/compose.yaml".to_owned(), "/support/ports.yaml".to_owned()];
        let shop = project(false);
        let mut answer = Map::new();
        answer.insert("prefix".into(), json!(commands::prefix(endpoint)));
        answer.insert("shell".into(), json!(commands::shell(&container, endpoint)));
        answer.insert("embeddedShell".into(), json!(commands::embedded_shell(&container, endpoint)));
        answer.insert("exec".into(), json!(commands::exec("echo 'hi' && ls", &container, endpoint)));
        answer.insert("debugShell".into(), json!(commands::debug_shell(&container, "nicolaka/netshoot", endpoint)));
        answer.insert("scout".into(), json!(commands::scout("quickview", &container.image, endpoint)));
        answer.insert("followLogs".into(), json!(commands::follow_logs(&container, endpoint)));
        answer.insert("push".into(), json!(commands::push(&container.image, endpoint)));
        answer.insert("pull".into(), json!(commands::pull_for(&container.image, &arm, endpoint)));
        answer.insert("pulls".into(), json!(commands::pull(&[container.image.clone(), "busybox".to_owned()], endpoint)));
        for (key, built) in [("native-true", Some(true)), ("native-false", Some(false)), ("native-nil", None)] {
            answer.insert(
                key.into(),
                json!(commands::native(
                    &container,
                    (index == 1).then_some("web:dev"),
                    (index == 0).then_some(&shop),
                    &arm,
                    built,
                    endpoint,
                    (index == 0).then_some(&files[..]),
                )),
            );
        }
        Value::Object(answer)
    });
    let tcp = Endpoint {
        address: Endpoint::address_of("tcp://10.0.0.5:2376"),
        context: None,
        source: "docker.endpoint".to_owned(),
    };
    load("docker", "commands-build-log").check(|input| {
        let record =
            BuildRecord::parse(&format!(r#"{{"ref":"{}","created_at":"x"}}"#, text(input, "ref")))
                .remove(0);
        json!(commands::build_log(&record, Some(&tcp)))
    });
    load("docker", "quote").check(|input| json!(commands::quote(text(input, "word"))));
}
