//! What the app's Docker says when its engine doesn't answer, as Swift's
//! `DockerModel.reason` says it (`Tests/Answers/docker/model-reason`).
//! Whether a socket is on disk is the case's, as Swift's disk said it.

use overterm_answers::{load, text};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::DockerError;
use overterm_docker::model::reason;
use overterm_docker::runtime::Runtime;
use serde_json::json;

fn runtime(key: &str) -> Runtime {
    [
        Runtime::DockerDesktop,
        Runtime::OrbStack,
        Runtime::Colima,
        Runtime::RancherDesktop,
        Runtime::Podman,
        Runtime::Engine,
    ]
    .into_iter()
    .find(|it| it.key() == key)
    .unwrap_or_else(|| panic!("no runtime {key}"))
}

#[test]
fn reasons() {
    load("docker", "model-reason").check(|input| {
        let endpoint = Endpoint {
            address: Endpoint::address_of(text(input, "host")),
            context: None,
            source: "DOCKER_HOST".to_owned(),
        };
        let status = input["status"].as_u64().and_then(|it| u16::try_from(it).ok()).unwrap_or(0);
        let error = DockerError::new(status, text(input, "message"));
        let exists = input["exists"].as_bool().unwrap_or(false);
        json!(reason(
            &error,
            &endpoint,
            runtime(text(input, "runtime")),
            input["refusal"].as_str(),
            |_| exists,
        ))
    });
}
