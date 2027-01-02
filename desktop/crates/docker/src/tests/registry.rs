//! What the page asks the `docker` CLI, only when asked — Scout's scan,
//! the registries' answers — against a stand-in of the test's own, never
//! the person's `docker`.

use std::path::PathBuf;

use gpui::TestAppContext;
use overterm_docker::fake::FakeImage;
use overterm_docker::image_updates::UpdateState;
use overterm_docker::scans::State;
use overterm_docker::scout::Failure;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;

use super::Stage;
use crate::page::Tab;
use crate::rows::Name;
use crate::verbs::Does;

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/asked"
case "$*" in
  "scout cves"*local://nginx:1.27) printf 'Indexed 3 packages\n' >&2; cat "$here/report"; exit 0;;
  "scout cves"*) echo "Log in with your Docker ID to use Docker Scout" >&2; exit 1;;
  "buildx imagetools inspect nginx:1.27") printf 'Name: docker.io/library/nginx:1.27\nDigest:    sha256:%s\n' "$(printf 'b%.0s' $(seq 64))"; exit 0;;
  "buildx imagetools inspect postgres:16") printf 'Digest:    sha256:%s\n' "$(printf 'c%.0s' $(seq 64))"; exit 0;;
esac
echo "unexpected: $*" >&2
exit 64
"#;

fn digest(letter: char) -> String {
    format!("sha256:{}", letter.to_string().repeat(64))
}

struct Stand {
    folder: tempfile::TempDir,
}

impl Stand {
    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.folder.path().join("asked"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// The page on Images, `docker` a stand-in, nginx and postgres pulled.
fn stage(cx: &mut TestAppContext) -> (Stage, Stand) {
    use std::os::unix::fs::PermissionsExt;
    let mut stage = Stage::shown(cx);
    let folder = tempfile::tempdir().unwrap();
    let program: PathBuf = folder.path().join("docker");
    std::fs::write(&program, SCRIPT).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let answers = overterm_answers::load("docker", "scout-report");
    let case = answers.cases().iter().find(|it| !it.answer.is_null()).unwrap();
    std::fs::write(folder.path().join("report"), case.input["output"].as_str().unwrap()).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    stage.hub.update(&mut stage.cx, |it, _| it.use_cli(program, processes));
    let nginx = FakeImage::new(&digest('1'), "nginx:1.27", "arm64").pulled(&digest('a'));
    let postgres = FakeImage::new(&digest('2'), "postgres:16", "arm64").pulled(&digest('c'));
    stage.fake.engine.add_image(nginx);
    stage.fake.engine.add_image(postgres);
    stage.focus();
    stage.keys("2");
    stage.until("the images are there", |it| it.names().contains(&"nginx:1.27".to_owned()));
    (stage, Stand { folder })
}

/// What the Kubernetes page asks for: the image by what the cluster ran, else by its name.
#[gpui::test]
fn another_page_shows_an_image_and_scans_nothing(cx: &mut TestAppContext) {
    let (mut stage, stand) = stage(cx);
    let mut shows = |name: &str, digest: Option<String>| {
        let name = name.to_owned();
        stage.cx.update(|window, cx| crate::show_image(name, digest, window, cx));
        stage.cx.run_until_parked();
        let page = stage.page();
        page.read_with(&stage.cx, |it, _| (it.opened.clone(), it.tab, it.said.clone()))
    };
    let (opened, tab, _) = shows("docker.io/library/nginx:1.27", None);
    assert_eq!((opened, tab), (Some(Name::Image(digest('1'))), Tab::Vulnerabilities));
    let (opened, ..) = shows("elsewhere:1", Some(digest('c')));
    assert_eq!(opened, Some(Name::Image(digest('2'))));
    let (_, _, said) = shows("cart:1", None);
    assert!(said.unwrap().contains("isn't on this engine"));
    assert!(stand.asked().is_empty(), "nothing is scanned by itself");
}

#[gpui::test]
fn a_scan_runs_only_when_asked_and_says_what_scout_found(cx: &mut TestAppContext) {
    let (mut stage, stand) = stage(cx);
    stage.choose("nginx:1.27");
    stage.keys("v");
    assert_eq!(stage.opened(), Some(Name::Image(digest('1'))));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Vulnerabilities);
    assert!(stand.asked().is_empty(), "nothing runs because the tab shows");
    let scan = stage.update(|it, _, cx| {
        let verbs = it.verbs(&[Name::Image(digest('1'))], cx);
        verbs.into_iter().find(|it| it.title == "Scan for Vulnerabilities").unwrap()
    });
    stage.update(|it, window, cx| it.run(scan.does, window, cx));
    stage.until("scanned", |it| {
        it.hub.read_with(&it.cx, |hub, _| {
            hub.scans.of(&digest('1')).is_some_and(|it| it.state.report().is_some())
        })
    });
    let asked = stand.asked();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].starts_with("scout cves --format sarif")
            && asked[0].ends_with("local://nginx:1.27")
    );
    let report =
        stage.hub.read_with(&stage.cx, |it, _| it.scans.of(&digest('1')).unwrap().state.clone());
    let State::Done { report, .. } = report else { panic!("done") };
    assert_eq!(report.packages_indexed, Some(3));
    assert_eq!(report.short_summary(), "2C 1M 3L 1?", "what the row's chip says");

    // Another image's scan, signed out.
    stage.update(|it, _, cx| {
        let postgres = it
            .hub
            .read(cx)
            .snapshot
            .images
            .iter()
            .find(|it| it.id == digest('2'))
            .cloned()
            .unwrap();
        it.run_scan(&postgres, cx);
    });
    stage.until("refused", |it| {
        it.hub.read_with(&it.cx, |hub, _| {
            matches!(
                hub.scans.of(&digest('2')).map(|it| &it.state),
                Some(State::Failed { failure: Failure::SignedOut, .. })
            )
        })
    });
}

#[gpui::test]
fn a_containers_v_is_its_images_vulnerabilities(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.keys("v");
    assert_eq!(stage.opened(), Some(Name::Image("sha256:0000".into())));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Vulnerabilities);
    stage.until("on Images", |it| it.names().contains(&"fake:latest".to_owned()));
    assert_eq!(stage.opened(), Some(Name::Image("sha256:0000".into())), "kept while they came");
    // No `docker` this run may start: the scan says why, and runs nothing.
    stage.update(|it, _, cx| {
        let image = it
            .hub
            .read(cx)
            .snapshot
            .images
            .iter()
            .find(|it| it.id == "sha256:0000")
            .cloned()
            .unwrap();
        it.run_scan(&image, cx);
    });
    let state =
        stage.hub.read_with(&stage.cx, |it, _| it.scans.of("sha256:0000").unwrap().state.clone());
    assert!(matches!(state, State::Failed { failure: Failure::Isolated, .. }), "{state:?}");
}

#[gpui::test]
fn updates_are_asked_of_the_registries_only_when_asked(cx: &mut TestAppContext) {
    let (mut stage, stand) = stage(cx);
    let state = |stage: &mut Stage, tag: &str| {
        let tag = tag.to_owned();
        stage.hub.read_with(&stage.cx, move |it, _| it.updates.state(&tag))
    };
    assert_eq!(state(&mut stage, "nginx:1.27"), UpdateState::Unchecked);
    assert!(stand.asked().is_empty());
    stage.focus();
    stage.keys("shift-c");
    stage.until("checked", |it| {
        !it.hub.read_with(&it.cx, |hub, _| hub.is_checking()) && !stand.asked().is_empty()
    });
    let mut asked = stand.asked();
    asked.sort();
    assert_eq!(
        asked,
        ["buildx imagetools inspect nginx:1.27", "buildx imagetools inspect postgres:16"]
    );
    assert_eq!(state(&mut stage, "nginx:1.27"), UpdateState::Available);
    assert_eq!(state(&mut stage, "postgres:16"), UpdateState::Current);
    assert_eq!(state(&mut stage, "fake:latest"), UpdateState::Local, "built or tagged here");
    let line = stage.update(|it, _, cx| crate::updates::registry_line("nginx:1.27", it, cx));
    assert!(line.0.starts_with("Newer in its registry — checked"), "{line:?}");
    assert_eq!(line.1.as_deref(), Some("aaaaaaaaaaaa → bbbbbbbbbbbb"));
    let verbs = stage.update(|it, _, cx| it.verbs(&[Name::Image(digest('1'))], cx));
    let pull = verbs.into_iter().find(|it| it.title == "Pull Update in a Tab").unwrap();
    assert!(matches!(pull.does, Does::PullUpdates(_)));
    stage.update(|it, window, cx| it.run(pull.does, window, cx));
    assert_eq!(stage.typed().last().unwrap().line, "docker pull nginx:1.27");
    let verbs = stage.update(|it, _, cx| it.verbs(&[Name::Image("sha256:0000".into())], cx));
    let check = verbs.iter().find(|it| it.title == "Check for Updates").unwrap();
    assert_eq!(check.refused.as_deref(), Some("Built or tagged here: no registry to ask."));
}
