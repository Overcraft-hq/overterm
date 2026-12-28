//! What Docker's tools say to an agent against Swift's answers
//! (`Tests/Answers/docker`, written by `DockerToolsAnswerTests`).

use overterm_answers::{load, text};
use overterm_docker::compose;
use overterm_docker::detail::ContainerDetail;
use overterm_docker::models::ContainerSummary;
use overterm_docker::tools::{self, Executed, Refused, Scope};
use serde_json::{Value, json};

fn summaries(value: &Value) -> Vec<ContainerSummary> {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn whose_a_thing_is() {
    load("docker", "tools-scope").check(|input| {
        let files: Vec<String> = serde_json::from_value(input["configFiles"].clone()).unwrap();
        let scope = Scope::of(text(input, "workingDir"), &files, text(input, "checkout"));
        json!({"listed": scope.listed(), "titleNote": scope.title_note()})
    });
}

#[test]
fn the_containers_and_their_test_runs() {
    load("docker", "tools-containers").check(|input| {
        let containers = summaries(&input["containers"]);
        let listed: Vec<&ContainerSummary> = containers.iter().collect();
        let checkout = input["checkout"].as_str();
        let host = input["remoteHost"].as_str();
        let scope =
            |it: &ContainerSummary| checkout.map(|checkout| Scope::of_container(it, checkout));
        json!(tools::describe_containers(&listed, host, scope))
    });
    load("docker", "tools-test-run")
        .check(|input| json!(tools::test_run(&serde_json::from_value(input.clone()).unwrap())));
}

#[test]
fn the_projects() {
    load("docker", "tools-projects").check(|input| {
        let (projects, _) = compose::group(&summaries(&input["containers"]));
        let checkout = input["checkout"].as_str();
        let scope =
            |it: &compose::ComposeProject| checkout.map(|checkout| Scope::of_project(it, checkout));
        json!(tools::describe_projects(&projects, scope))
    });
}

#[test]
fn a_containers_inspect_its_secrets_out() {
    load("docker", "tools-inspect").check(|input| {
        let container: ContainerSummary =
            serde_json::from_value(input["container"].clone()).unwrap();
        let detail: ContainerDetail = serde_json::from_value(input["detail"].clone()).unwrap();
        json!(tools::describe_inspect(&container, &detail, input["remoteHost"].as_str(), None))
    });
}

#[test]
fn an_execs_output_bounded() {
    load("docker", "tools-exec-text").check(|input| {
        let result = Executed {
            stdout: text(input, "stdout").to_owned(),
            stderr: text(input, "stderr").to_owned(),
            exit_code: input["exitCode"].as_i64().unwrap(),
            cut: input["cut"].as_str().map(str::to_owned),
            running: input["running"].as_bool().unwrap(),
        };
        json!(tools::exec_text(&result, str::to_owned))
    });
    load("docker", "tools-bounded").check(|input| {
        json!(tools::bounded(text(input, "text"), input["max"].as_u64().unwrap() as usize))
    });
}

#[test]
fn what_compose_runs() {
    load("docker", "tools-compose-command").check(|input| {
        let (projects, _) = compose::group(&summaries(&input["containers"]));
        let shop = projects.iter().find(|it| it.name == "shop").unwrap();
        match tools::compose_command(
            shop,
            text(input, "action"),
            input["service"].as_str(),
            None,
            None,
        ) {
            Ok(command) => json!({"command": command}),
            Err(Refused::Arguments(why)) => json!({"error": why, "isResult": false}),
            Err(Refused::Answer(why)) => json!({"error": why, "isResult": true}),
        }
    });
}
