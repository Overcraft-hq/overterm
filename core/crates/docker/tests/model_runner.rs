//! Docker Model Runner's models: what its API answers, where the runner is
//! found, and Docker Desktop's read over the engine's socket against the
//! fake engine. Never `docker model`. Swift's `ModelRunnerTests`.

use futures::executor::block_on;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::fake::FakeEngine;
use overterm_docker::model_runner::{self, Place, RunnerModel, RunningModel};
use overterm_docker::models::ContainerSummary;
use overterm_docker::runtime::Runtime;
use overterm_net::Net;
use serde_json::json;

const MODELS: &str = r#"[{"id":"sha256:354bf30d0aa3af413d2aa5ae4f23c66d78980072d1e07a5b0d776e9606a2f0b9","tags":["ai/smollm2:latest"],"created":1742816981,
  "config":{"format":"gguf","quantization":"IQ2_XXS/Q4_K_M","parameters":"361.82 M","architecture":"llama","size":"256.35 MiB","context_size":8192}},
 {"id":"sha256:0123456789abcdef0123","created":1742816000,"config":null}]"#;

#[test]
fn the_runners_answers_read() {
    let models: Vec<RunnerModel> = serde_json::from_str(MODELS).unwrap();
    let names: Vec<String> = models.iter().map(RunnerModel::name).collect();
    assert_eq!(names, ["smollm2", "0123456789ab"]);
    assert_eq!(models[0].reference(), "ai/smollm2:latest");
    assert_eq!(models[0].summary(), "361.82 M · IQ2_XXS/Q4_K_M · 256.35 MiB · llama");
    assert_eq!(models[1].summary(), "");
    assert_eq!(RunnerModel::display("hf.co/bartowski/llama:Q4"), "hf.co/bartowski/llama:Q4");
    let loaded: Vec<RunningModel> = serde_json::from_str(
        r#"[{"backend_name":"llama.cpp","model_name":"ai/smollm2","mode":"completion","in_use":true}]"#,
    )
    .unwrap();
    assert!(loaded[0].runs(&models[0]), "a tag without :latest is the same model");
    assert!(!loaded[0].runs(&models[1]));
    assert_eq!(serde_json::from_str::<Option<Vec<RunnerModel>>>("null").unwrap(), None);
}

#[test]
fn where_the_runner_is() {
    let runner: ContainerSummary = serde_json::from_value(json!({
        "Id": "mr", "Names": ["/docker-model-runner"], "Image": "docker/model-runner:latest", "Created": 1,
        "Ports": [{"IP": "127.0.0.1", "PrivatePort": 12434, "PublicPort": 12434, "Type": "tcp"}],
        "State": "running", "Status": "Up",
    }))
    .unwrap();
    assert_eq!(model_runner::place(Runtime::DockerDesktop, false, &[]), Place::Desktop);
    assert_eq!(model_runner::place(Runtime::DockerDesktop, true, &[]), Place::Remote);
    assert_eq!(
        model_runner::place(Runtime::OrbStack, false, &[]),
        Place::Absent { command: Some("docker model install-runner".into()) }
    );
    assert_eq!(
        model_runner::place(Runtime::Colima, false, std::slice::from_ref(&runner)),
        Place::Container { id: "mr".into(), port: 12434 }
    );
    let mut stopped = runner;
    stopped.state = "exited".into();
    assert_eq!(
        model_runner::place(Runtime::Engine, false, &[stopped]),
        Place::Stopped { id: "mr".into(), name: "docker-model-runner".into() }
    );
    let desktop = model_runner::endpoints(&Place::Desktop).unwrap();
    assert_eq!(desktop, ("http://model-runner.docker.internal/engines/v1".to_owned(), None));
    let container = model_runner::endpoints(&Place::Container { id: "mr".into(), port: 12434 });
    assert_eq!(container.unwrap().1.as_deref(), Some("http://localhost:12434/engines/v1"));
    assert_eq!(model_runner::endpoints(&Place::Absent { command: None }), None);
}

#[test]
fn docker_desktops_runner_is_read_over_the_engines_socket() {
    #[cfg(unix)]
    let (fake, _folder) = {
        let folder = tempfile::tempdir().unwrap();
        (FakeEngine::unix(&folder.path().join("docker.sock"), Vec::new()).unwrap(), folder)
    };
    #[cfg(not(unix))]
    let (fake, _folder) = (FakeEngine::tcp(Vec::new()).unwrap(), ());
    let endpoint = Endpoint {
        address: Endpoint::address_of(&fake.host()),
        context: None,
        source: "test".into(),
    };
    let net = Net::new().unwrap();
    let engine = Engine::new(&net, endpoint);
    assert_eq!(
        block_on(model_runner::read(&Place::Desktop, &engine, &net)).unwrap(),
        None,
        "off: 503"
    );
    let models: serde_json::Value = serde_json::from_str(MODELS).unwrap();
    let running = json!([{"backend_name": "llama.cpp", "model_name": "ai/smollm2"}]);
    let usage = json!({"models_disk_usage": 268_000_000, "default_backend_disk_usage": 12});
    fake.set_runner(models, running, usage);
    let read = block_on(model_runner::read(&Place::Desktop, &engine, &net)).unwrap().unwrap();
    let names: Vec<String> = read.models.iter().map(RunnerModel::name).collect();
    assert_eq!(names, ["0123456789ab", "smollm2"], "by name");
    assert_eq!(read.running.len(), 1);
    assert_eq!(read.usage.unwrap().models_disk_usage, 268_000_000);
    let asked: Vec<String> = fake.requests().iter().map(|it| it.path.clone()).collect();
    assert!(asked.contains(&"/exp/vDD4.40/models".to_owned()), "{asked:?}");
    assert_eq!(block_on(model_runner::read(&Place::Remote, &engine, &net)).unwrap(), None);
    // Removed, as `docker model rm` asks: gone from the next read.
    block_on(model_runner::remove(&Place::Desktop, &engine, &net, "ai/smollm2:latest")).unwrap();
    let asked: Vec<String> =
        fake.requests().iter().map(|it| format!("{} {}", it.method, it.path)).collect();
    assert!(
        asked.contains(&"DELETE /exp/vDD4.40/models/ai/smollm2:latest".to_owned()),
        "{asked:?}"
    );
    let read = block_on(model_runner::read(&Place::Desktop, &engine, &net)).unwrap().unwrap();
    assert_eq!(read.models.len(), 1);
    let gone = block_on(model_runner::remove(&Place::Desktop, &engine, &net, "ai/smollm2:latest"));
    assert_eq!(gone.unwrap_err().status, 404);
    // A read-only engine sends nothing.
    engine.set_write_refusal(Some("read-only".into()));
    let refused = block_on(model_runner::remove(&Place::Desktop, &engine, &net, "x"));
    assert!(refused.unwrap_err().message.contains("read-only"));
    assert!(block_on(model_runner::remove(&Place::Remote, &engine, &net, "x")).is_err());
}
