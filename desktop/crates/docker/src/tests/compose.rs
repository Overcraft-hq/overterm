//! A project's Up looking at the ports first, Up on Free Ports' override in
//! Overterm's folder (the checkout's files never written), what the files
//! say (watch, profiles) and the checkout's stack before it runs — against a
//! stand-in `docker` and the fake engine.

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use overterm_docker::fake::FakeContainer;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;

use super::{Stage, shop};
use crate::rows::Name;

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/asked"
case "$*" in
  "compose version --short") echo "2.30.0"; exit 0;;
  *"--profile * config --format json"*) cat "$here/stack.json"; exit 0;;
  *"config --profiles"*) printf 'debug\n'; exit 0;;
  "compose -p other"*"config --format json"*) cat "$here/stack.json"; exit 0;;
  "compose config --format json"*) cat "$here/plan.json"; exit 0;;
esac
echo "unexpected: $*" >&2
exit 64
"#;

const STACK: &str = r#"{"name":"other","services":{
  "web":{"image":"nginx","ports":[{"mode":"ingress","target":80,"published":"8080","protocol":"tcp"}],
    "develop":{"watch":[{"action":"sync","path":"./src","target":"/app"}]}},
  "debugger":{"image":"busybox","profiles":["debug"]}}}"#;

const PLAN: &str = r#"{"name":"plan","services":{"api":{"image":"node:22"}}}"#;

struct World {
    stage: Stage,
    folder: tempfile::TempDir,
}

impl World {
    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join(name)
    }

    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("bin/asked"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// The shop, and `other` — a checkout's stack run from its compose file,
/// which wants the 8080 shop-web-1 publishes.
fn world(cx: &mut TestAppContext) -> World {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap();
    for made in ["bin", "other", "ports", "plan/.git"] {
        std::fs::create_dir_all(top.join(made)).unwrap();
    }
    let program = top.join("bin/docker");
    std::fs::write(&program, SCRIPT).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(top.join("bin/stack.json"), STACK).unwrap();
    std::fs::write(top.join("bin/plan.json"), PLAN).unwrap();
    std::fs::write(top.join("other/compose.yaml"), "services: {}\n").unwrap();
    std::fs::write(top.join("plan/compose.yaml"), "services: {}\n").unwrap();
    let other = top.join("other").to_string_lossy().into_owned();
    let mut web = FakeContainer::new("o1", "other-web-1", "nginx").service("other", "web", &other);
    web.state = "exited".into();
    web.labels
        .insert("com.docker.compose.project.config_files".into(), format!("{other}/compose.yaml"));
    let mut containers = shop();
    containers.push(web);
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("listed", |it| it.containers().len() == 5);
    let processes = Processes::new(Guard::Nobody).unwrap();
    let ports = top.join("ports");
    stage.hub.update(&mut stage.cx, |it, _| {
        it.use_cli(program, processes);
        it.use_ports(ports);
    });
    World { stage, folder }
}

fn group(name: &str) -> Name {
    Name::Group(format!("project:{name}"))
}

/// A removed worktree's ports are free for the others again.
#[gpui::test]
fn a_deleted_checkouts_ports_are_forgotten(cx: &mut TestAppContext) {
    use overterm_docker::port_store::{Override, PortStore};
    let mut world = world(cx);
    let (there, gone) = (world.path("other"), world.path("removed"));
    let mut store = PortStore::open(&world.path("ports"));
    for folder in [&there, &gone] {
        let kept = Override {
            folder: folder.to_string_lossy().into_owned(),
            project: "shop-2".into(),
            file_name: "shop".into(),
            base_files: Vec::new(),
            moves: Vec::new(),
            made: "2027-01-02T10:00:00Z".into(),
            stamp: None,
        };
        store.save(kept, "services: {}\n").unwrap();
    }
    let hub = world.stage.hub.clone();
    hub.update(&mut world.stage.cx, |it, cx| it.forgets_gone_ports(cx));
    let ports = world.path("ports");
    world.stage.until("forgotten", |_| PortStore::open(&ports).overrides.len() == 1);
    let left = PortStore::open(&ports).overrides;
    assert_eq!(left.into_keys().collect::<Vec<_>>(), [there.to_string_lossy()]);
}

#[gpui::test]
fn an_up_looks_at_the_ports_and_up_on_free_ports_keeps_an_override(cx: &mut TestAppContext) {
    let mut world = world(cx);
    let compose_file = std::fs::read_to_string(world.path("other/compose.yaml")).unwrap();
    world.stage.choose("other");
    world.stage.keys("u");
    assert_eq!(world.stage.question(), "web's port 8080 is taken");
    let lines = world.stage.confirming().unwrap().lines;
    assert!(lines.iter().any(|it| it.contains("shop-web-1 publishes it")), "{lines:?}");
    assert!(world.stage.typed().is_empty(), "nothing runs before the answer");
    world.stage.answer("say yes");
    let typed = world.stage.typed();
    assert_eq!(typed.len(), 1);
    let line = &typed[0].line;
    let other = world.path("other");
    assert!(
        line.starts_with(&format!(
            "docker compose -p other -f {}/compose.yaml -f ",
            other.display()
        )),
        "{line}"
    );
    assert!(line.ends_with(" up -d"), "{line}");
    assert_eq!(typed[0].folder.as_deref(), Some(other.as_path()));
    let ports = world.path("ports");
    let written: Vec<String> = std::fs::read_dir(&ports)
        .unwrap()
        .map(|it| it.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(written.contains(&"index.json".to_owned()), "{written:?}");
    let yaml = written.iter().find(|it| it.ends_with(".yaml")).expect("an override");
    let text = std::fs::read_to_string(ports.join(yaml)).unwrap();
    assert!(text.contains("ports: !override") && text.contains("published: \"18080\""), "{text}");
    assert!(line.contains(yaml.as_str()), "the override after the files: {line}");
    assert_eq!(
        std::fs::read_to_string(other.join("compose.yaml")).unwrap(),
        compose_file,
        "the repository's file is never written"
    );
    let asked = world.asked();
    assert!(asked.contains(&"compose version --short".to_owned()), "{asked:?}");

    // The next Up uses it, asking nothing.
    world.stage.choose("other");
    world.stage.keys("u");
    world.stage.until("typed again", |it| it.typed().len() == 2);
    assert!(world.stage.confirming().is_none());
    assert!(world.stage.typed()[1].line.contains(yaml.as_str()));

    // Back to the file's ports: forgotten, its file gone.
    let back = world.stage.update(|it, _, cx| {
        let verbs = it.verbs(&[group("other")], cx);
        verbs.into_iter().find(|it| it.title == "Back to the File's Ports…").unwrap()
    });
    world.stage.update(|it, window, cx| it.run(back.does, window, cx));
    assert_eq!(world.stage.question(), "Back to the compose file's ports?");
    world.stage.answer("say yes");
    assert!(!ports.join(yaml).exists());
}

#[gpui::test]
fn what_the_files_say_is_asked_when_the_verbs_are_drawn(cx: &mut TestAppContext) {
    let mut world = world(cx);
    let watch = |world: &mut World| {
        world.stage.update(|it, _, cx| {
            let verbs = it.verbs(&[group("other")], cx);
            verbs.into_iter().find(|it| it.title == "Watch in a Tab").unwrap()
        })
    };
    let first = watch(&mut world);
    assert_eq!(first.refused.as_deref(), Some("Compose is being asked what its files say."));
    world.stage.until("read", |it| it.update(|it, _, _| it.facts.contains_key("other")));
    let watch = watch(&mut world);
    assert_eq!(watch.refused, None);
    world.stage.update(|it, window, cx| it.run(watch.does, window, cx));
    let line = &world.stage.typed()[0].line;
    assert!(line.starts_with("docker compose -p other -f ") && line.ends_with(" watch"), "{line}");
    let titles: Vec<String> = world.stage.update(|it, _, cx| {
        it.verbs(&[group("other")], cx).into_iter().map(|it| it.title).collect()
    });
    assert!(titles.contains(&"Up With Profile “debug”".to_owned()), "{titles:?}");
}

#[gpui::test]
fn the_checkouts_stack_before_it_runs_is_listed_first(cx: &mut TestAppContext) {
    let mut world = world(cx);
    let plan = world.path("plan");
    world.stage.update(|it, _, cx| it.look_at_folder(Some(plan.clone()), cx));
    world.stage.until("planned", |it| it.names().first().map(String::as_str) == Some("plan"));
    let said = world.stage.update(|it, _, _| match &it.rows()[0] {
        crate::rows::Row::Group(group) => group.said.clone(),
        _ => String::new(),
    });
    assert!(said.starts_with("not created yet · 1 service · "), "{said}");
    let up = world.stage.update(|it, _, cx| {
        let verbs = it.verbs(&[Name::Group("planned:plan".into())], cx);
        verbs.into_iter().find(|it| it.title == "Up as Written in a Tab").unwrap()
    });
    world.stage.update(|it, window, cx| it.run(up.does, window, cx));
    let typed = world.stage.typed();
    assert_eq!(typed[0].line, "docker compose up -d");
    assert_eq!(typed[0].folder.as_deref(), Some(Path::new(&plan)));
    // Another tab, in no checkout: what was planned there goes.
    world.stage.update(|it, _, cx| it.look_at_folder(Some(std::env::temp_dir()), cx));
    world.stage.until("gone", |it| it.names().first().map(String::as_str) != Some("plan"));
}

#[gpui::test]
fn what_the_files_say_is_read_again_once_they_change(cx: &mut TestAppContext) {
    let mut world = world(cx);
    let read = |world: &mut World| {
        world.stage.update(|it, _, cx| {
            it.verbs(&[group("other")], cx);
        })
    };
    read(&mut world);
    world.stage.until("read", |it| it.update(|it, _, _| it.facts.contains_key("other")));
    let configs = |world: &World| {
        world.asked().iter().filter(|it| it.contains("config --format json")).count()
    };
    let first = configs(&world);
    assert!(first >= 1);
    // Unchanged, drawn again a while later: nothing asked again.
    std::thread::sleep(std::time::Duration::from_millis(3_100));
    read(&mut world);
    world.stage.cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(200));
    world.stage.cx.run_until_parked();
    assert_eq!(configs(&world), first, "the same files say the same");
    // Edited: read again at the next draw a few seconds on.
    std::fs::write(world.path("other/compose.yaml"), "services: {}\n# edited\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3_100));
    read(&mut world);
    let asked = world.path("bin/asked");
    let count = move || {
        let text = std::fs::read_to_string(&asked).unwrap_or_default();
        text.lines().filter(|it| it.contains("config --format json")).count()
    };
    world.stage.until("read again", |_| count() > first);
}
