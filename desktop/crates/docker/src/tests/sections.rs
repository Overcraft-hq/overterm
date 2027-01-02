//! The sections the page reads itself — builds, models, Apple's containers —
//! read only while they show, against stand-ins of the test's own.

use gpui::TestAppContext;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;

use super::Stage;
use crate::rows::{Name, Section};

const DOCKER: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/asked"
case "$*" in
  "buildx history ls --format json") cat "$here/records"; exit 0;;
  "buildx history inspect"*--format*) echo "ERROR: unknown flag: --format" >&2; exit 1;;
  "buildx history inspect"*) cat "$here/plain"; exit 0;;
  "buildx history logs"*) cat "$here/progress" >&2; exit 0;;
esac
echo "unexpected: $*" >&2
exit 64
"#;

const APPLE: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/apple-asked"
case "$*" in
  "list --all --format json") cat "$here/apple.json"; exit 0;;
  "stop web"|"start web"|"delete --force web") exit 0;;
esac
echo "unexpected: $*" >&2
exit 64
"#;

fn output(name: &str) -> String {
    let answers = overterm_answers::load("docker", name);
    let case = answers.cases().iter().find(|it| !it.answer.is_null()).unwrap();
    case.input["output"].as_str().unwrap().to_owned()
}

fn progress() -> String {
    let answers = overterm_answers::load("docker", "build-progress");
    let lines = answers.cases()[0].input["lines"].as_array().unwrap().clone();
    lines.iter().map(|it| it.as_str().unwrap().to_owned()).collect::<Vec<_>>().join("\n") + "\n"
}

struct World {
    stage: Stage,
    folder: tempfile::TempDir,
}

impl World {
    fn asked(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.folder.path().join(file))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn world(cx: &mut TestAppContext) -> World {
    use std::os::unix::fs::PermissionsExt;
    let stage = Stage::shown(cx);
    let folder = tempfile::tempdir().unwrap();
    let put = |name: &str, text: &str, run: bool| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).unwrap();
        if run {
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        }
    };
    put("docker", DOCKER, true);
    put("container", APPLE, true);
    put("records", &output("build-records"), false);
    put("plain", &output("build-detail-plain"), false);
    put("progress", &progress(), false);
    let apple = r#"[{"status":"running","configuration":{"id":"web","image":{"reference":"docker.io/library/nginx:latest"},
        "publishedPorts":[{"hostPort":8080,"containerPort":80,"proto":"tcp"}],"initProcess":{"executable":"nginx","arguments":["-g","daemon off;"]}},
        "networks":[{"address":"192.168.64.3/24","network":"default"}]}]"#;
    put("apple.json", apple, false);
    let mut stage = stage;
    let (docker, tool) = (folder.path().join("docker"), folder.path().join("container"));
    stage.hub.update(&mut stage.cx, |it, _| {
        it.use_cli(docker, Processes::new(Guard::Nobody).unwrap());
        it.apple_stand_in = Some((tool, Processes::new(Guard::Nobody).unwrap()));
    });
    World { stage, folder }
}

#[gpui::test]
fn builds_are_read_while_they_show_and_a_builds_steps_while_its_detail_does(
    cx: &mut TestAppContext,
) {
    let mut world = world(cx);
    assert!(world.asked("asked").is_empty(), "nothing read before Builds shows");
    world.stage.focus();
    world.stage.keys("5");
    assert_eq!(world.stage.update(|it, _, _| it.section), Section::Builds);
    world.stage.until("listed", |it| !it.names().is_empty());
    assert_eq!(world.asked("asked")[0], "buildx history ls --format json");
    let first = world.stage.names()[0].clone();
    world.stage.choose(&first);
    world.stage.keys("enter");
    let reference = world.stage.update(|it, _, _| it.opened.clone());
    assert!(matches!(reference, Some(Name::Build(_))));
    world.stage.until("its log read", |it| {
        it.update(|it, _, _| it.extra.build.as_ref().is_some_and(|it| it.1.ended))
    });
    let steps = world.stage.update(|it, _, _| it.extra.build.as_ref().unwrap().1.steps.len());
    assert!(steps > 0);
    assert!(
        world
            .asked("asked")
            .iter()
            .any(|it| it.starts_with("buildx history logs --progress rawjson"))
    );
    let follow = world.stage.update(|it, _, cx| {
        let verbs = it.verbs(&[reference.clone().unwrap()], cx);
        verbs.into_iter().find(|it| it.title == "Follow Log in a Tab").unwrap()
    });
    world.stage.update(|it, window, cx| it.run(follow.does, window, cx));
    assert!(
        world.stage.typed()[0].line.contains("buildx history logs"),
        "{:?}",
        world.stage.typed()
    );
    // Hidden, nothing is read any more.
    world.stage.keys("1");
    let before = world.asked("asked").len();
    world.stage.cx.executor().advance_clock(std::time::Duration::from_secs(10));
    world.stage.cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(world.asked("asked").len(), before);
}

#[gpui::test]
fn apples_containers_show_only_with_its_tool_and_their_verbs_run_it(cx: &mut TestAppContext) {
    let mut world = world(cx);
    world.stage.focus();
    world.stage.keys("7");
    world.stage.until("listed", |it| it.names() == ["web"]);
    let state = world.stage.cell("web", crate::rows::Col::State);
    assert_eq!(state, "running");
    world.stage.choose("web");
    world.stage.keys("s");
    world.stage.until("stopped", |it| it.asked_apple().contains(&"stop web".to_owned()));
    world.stage.keys("e");
    assert!(world.stage.typed().last().unwrap().line.ends_with("exec -it web sh"));
    world.stage.keys("backspace");
    assert_eq!(world.stage.question(), "Remove “web”?");
    world.stage.answer("say yes");
    world.stage.until("removed", |it| it.asked_apple().contains(&"delete --force web".to_owned()));
}

#[gpui::test]
fn models_say_when_the_engine_has_no_runner(cx: &mut TestAppContext) {
    let mut world = world(cx);
    world.stage.focus();
    world.stage.keys("6");
    world.stage.until("read", |it| it.update(|it, _, _| it.extra.place.is_some()));
    let said = world.stage.update(|it, _, _| it.extra_empty());
    assert_eq!(
        said,
        Some((
            "No model runner".to_owned(),
            "This engine has no Docker Model Runner: docker model install-runner installs one."
                .to_owned()
        ))
    );
}

impl Stage {
    fn asked_apple(&self) -> Vec<String> {
        let tool = self.hub.read_with(&self.cx, |it, _| it.apple_stand_in.clone().unwrap().0);
        std::fs::read_to_string(tool.parent().unwrap().join("apple-asked"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}
