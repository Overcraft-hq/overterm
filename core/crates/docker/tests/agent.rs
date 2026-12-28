//! What an agent is told about a container against Swift's answers
//! (`Tests/Answers/docker`, written by `DockerAgentAnswerTests`): what is
//! wrong with it, whose checkout a project is, and the brief's always-sent
//! part.

use overterm_answers::{load, text};
use overterm_docker::attention::{self, Trouble};
use overterm_docker::brief::{self, About};
use overterm_docker::compose;
use overterm_docker::detail::ContainerDetail;
use overterm_docker::models::ContainerSummary;
use overterm_docker::stats::PublishedPort;
use serde_json::{Value, json};

fn summary(value: &Value) -> ContainerSummary {
    serde_json::from_value(value.clone()).unwrap()
}

fn detail(value: &Value) -> Option<ContainerDetail> {
    (!value.is_null()).then(|| serde_json::from_value(value.clone()).unwrap())
}

fn said(trouble: Option<Trouble>) -> Value {
    trouble.map_or(Value::Null, |it| json!({"detail": it.detail(), "question": it.question("w")}))
}

#[test]
fn what_is_wrong_with_a_container() {
    load("docker", "attention-trouble").check(|input| {
        let detail = detail(&input["detail"]);
        said(attention::trouble(&summary(&input["container"]), detail.as_ref()))
    });
    load("docker", "attention-restarting-exit")
        .check(|input| json!(attention::restarting_exit(input.as_str().unwrap())));
}

#[test]
fn whose_checkout_a_project_is() {
    load("docker", "attention-closeness").check(|input| {
        let (checkout, folder) = (text(input, "checkout"), text(input, "workingDir"));
        let repository = input["isRepository"].as_bool().unwrap();
        json!({
            "belongs": attention::belongs(folder, checkout),
            "closeness": attention::closeness(checkout, folder, repository),
        })
    });
}

#[test]
fn what_an_agent_is_always_told() {
    load("docker", "brief-about").check(|input| {
        let containers: Vec<ContainerSummary> =
            input["containers"].as_array().unwrap().iter().map(summary).collect();
        let (projects, _) = compose::group(&containers);
        let container = containers.iter().find(|it| it.id == text(input, "id")).unwrap();
        let detail = detail(&input["detail"]).unwrap();
        let trouble = attention::trouble(container, Some(&detail));
        let ports = PublishedPort::of(container.ports.as_deref().unwrap_or_default(), None);
        let project =
            projects.iter().find(|it| Some(it.name.as_str()) == container.compose_project());
        json!(brief::about(&About {
            container,
            detail: &detail,
            trouble: trouble.as_ref(),
            ports: &ports,
            project,
            engine: text(input, "engine"),
            memory_total: input["memoryTotal"].as_i64(),
            logs: input["logs"].as_u64().map(|it| usize::try_from(it).unwrap()),
        }))
    });
}

mod briefing {
    use futures::executor::block_on;
    use overterm_docker::briefing::{self, Known, Question};
    use overterm_docker::compose::{self, ComposeProject};
    use overterm_docker::endpoint::Endpoint;
    use overterm_docker::engine::Engine;
    use overterm_docker::fake::{FakeContainer, FakeEngine};
    use overterm_docker::models::ContainerSummary;
    use overterm_net::{Cancel, Net};

    struct World {
        fake: FakeEngine,
        engine: Engine,
        _folder: Option<tempfile::TempDir>,
    }

    fn world(containers: Vec<FakeContainer>) -> World {
        #[cfg(unix)]
        let (fake, folder) = {
            let folder = tempfile::tempdir().unwrap();
            (
                FakeEngine::unix(&folder.path().join("docker.sock"), containers).unwrap(),
                Some(folder),
            )
        };
        #[cfg(not(unix))]
        let (fake, folder) = (FakeEngine::tcp(containers).unwrap(), None);
        let endpoint = Endpoint {
            address: Endpoint::address_of(&fake.host()),
            context: None,
            source: "test".into(),
        };
        let engine = Engine::new(&Net::new().unwrap(), endpoint);
        World { fake, engine, _folder: folder }
    }

    fn shop() -> Vec<FakeContainer> {
        let mut worker = FakeContainer::new("k1", "shop-worker-1", "node:22")
            .service("shop", "worker", "/w/shop");
        worker.state = "exited".into();
        worker.env = vec!["API_TOKEN=s3cr3t-value".into(), "PORT=80".into()];
        worker.log = vec![
            (false, "starting with s3cr3t-value".into()),
            (true, "fatal: could not connect".into()),
        ];
        let db =
            FakeContainer::new("d1", "shop-db-1", "postgres:16").service("shop", "db", "/w/shop");
        vec![worker, db]
    }

    fn listed(world: &World) -> (Vec<ContainerSummary>, Vec<ComposeProject>) {
        let containers = block_on(world.engine.containers(true)).unwrap();
        let (projects, _) = compose::group(&containers);
        (containers, projects)
    }

    #[test]
    fn a_failure_is_told_with_its_log_and_its_service_and_no_secret() {
        let world = world(shop());
        let (containers, projects) = listed(&world);
        let worker = containers.iter().find(|it| it.id == "k1").unwrap().clone();
        let config = br#"{"services":{"worker":{"image":"node:22","environment":{"API_TOKEN":"literal-token"}}}}"#;
        let asked = std::cell::Cell::new(0);
        let compose_config = |project: &ComposeProject| {
            asked.set(asked.get() + 1);
            assert_eq!(project.name, "shop");
            Some(config.to_vec())
        };
        let known = Known {
            engine: &world.engine,
            containers: &containers,
            projects: &projects,
            published_host: None,
            runtime: "Docker Desktop",
            memory_total: Some(8 << 30),
            compose_config: &compose_config,
            cancel: &Cancel::new(),
        };
        let brief = block_on(briefing::brief(&Question::Failure(worker), &known)).unwrap();
        assert_eq!(asked.get(), 1);
        assert_eq!(brief.subject.as_deref(), Some("shop-worker-1 Stopped"));
        assert_eq!(brief.message, "", "an exit 0 asks nothing");
        assert_eq!(brief.folder.as_deref(), Some("/w/shop"));
        assert!(brief.text.starts_with("Container shop-worker-1 — compose project shop"));
        assert!(brief.text.contains("Engine: Docker Desktop"), "{}", brief.text);
        let titles: Vec<&str> = brief.parts.iter().map(|it| it.title.as_str()).collect();
        assert_eq!(titles, ["last 2 log lines", "compose service"]);
        let all = format!(
            "{}{}",
            brief.text,
            brief.parts.iter().map(|it| &it.text[..]).collect::<String>()
        );
        assert!(!all.contains("s3cr3t-value") && !all.contains("literal-token"), "{all}");
        assert!(all.contains("fatal: could not connect"));

        world.fake.remove("k1");
        let gone = containers.iter().find(|it| it.id == "k1").unwrap().clone();
        assert!(block_on(briefing::brief(&Question::Failure(gone), &known)).is_err());
    }

    #[test]
    fn picked_lines_are_scrubbed_by_every_service_of_their_project() {
        let world = world(shop());
        let (containers, projects) = listed(&world);
        let none = |_: &ComposeProject| None;
        let known = Known {
            engine: &world.engine,
            containers: &containers,
            projects: &projects,
            published_host: Some("build.example"),
            runtime: "Docker Desktop",
            memory_total: None,
            compose_config: &none,
            cancel: &Cancel::new(),
        };
        let worker = containers.iter().find(|it| it.id == "k1").unwrap().clone();
        let lines = "worker | token s3cr3t-value\n".to_owned();
        let brief =
            block_on(briefing::brief(&Question::LogLines(lines.clone(), worker), &known)).unwrap();
        assert_eq!(brief.text, "worker | token ••••••\n");
        assert!(brief.parts[0].text.starts_with("They come from this container's log:\n"));
        assert!(brief.parts[0].text.contains("Engine: a remote engine at build.example"));

        let project = projects[0].clone();
        let brief =
            block_on(briefing::brief(&Question::ProjectLogLines(lines, project), &known)).unwrap();
        assert_eq!(brief.text, "worker | token ••••••\n");
        assert_eq!(brief.parts[0].title, "shop");
        assert!(
            brief.parts[0].text.contains("- shop (1/2 running) in /w/shop"),
            "{}",
            brief.parts[0].text
        );
        assert!(brief.parts[0].text.contains("  - worker: shop-worker-1 Exited (0) 1 minute ago"));
    }
}
