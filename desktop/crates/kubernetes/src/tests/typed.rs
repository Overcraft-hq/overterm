//! What a bar says of a `kubectl` that somebody typed.

use gpui::{EntityId, TestAppContext};
use overterm_window::WordIs;

use super::*;

impl Stage {
    fn terminal(&mut self) -> EntityId {
        let terminal = self
            .window
            .update(&mut self.cx, |it, _, _| it.front_terminal().unwrap().clone())
            .unwrap();
        self.clusters.update(&mut self.cx, |it, cx| it.hears_of(&terminal, cx));
        terminal.entity_id()
    }

    fn types_line(&mut self, terminal: EntityId, line: &str) {
        let folder = self.kube();
        self.clusters.update(&mut self.cx, |it, cx| it.line_began(terminal, line, &folder, cx));
    }

    fn kube(&self) -> PathBuf {
        let platform = self.clusters.read_with(&self.cx, |it, _| it.platform().clone());
        platform.folders().path(Folder::Home).join(".kube")
    }

    fn warned(&self, terminal: EntityId) -> Option<String> {
        self.clusters
            .read_with(&self.cx, |it, _| it.warns_of(terminal, true))
            .map(|it| it.word.to_string())
    }

    /// Long enough for the files to be looked at.
    fn looked(&mut self) {
        for _ in 0..80 {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[gpui::test]
fn a_line_that_names_a_marked_context_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let it = stage.terminal();
    assert_eq!(stage.warned(it), None);
    stage.types_line(it, "kubectl --context fake-prod get pods");
    assert_eq!(stage.warned(it).unwrap(), "kubectl: fake-prod · PRODUCTION");
    // The name alone is nobody's mark.
    stage.types_line(it, "kubectl --context acme-production get pods");
    assert_eq!(stage.warned(it), None);
    stage.types_line(it, "helm ls --kube-context $CTX");
    assert_eq!(stage.warned(it).unwrap(), "helm: cluster not known");
    stage.types_line(it, "git status");
    assert_eq!(stage.warned(it), None);
    // Nor did any of it ask a cluster, or open a way to one.
    assert!(stage.doors.lock().unwrap().opened.is_empty());
}

#[gpui::test]
fn a_plain_one_follows_the_current_context(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let it = stage.terminal();
    let config = stage.kube().join("config");
    let of = |name: &str| {
        CONFIG.replace("current-context: fake-dev", &format!("current-context: {name}"))
    };
    stage.types_line(it, "kubectl get pods");
    stage.looked();
    assert_eq!(stage.warned(it), None);
    // As `kubectx` does it, in another terminal.
    std::fs::write(&config, of("fake-prod")).unwrap();
    stage.until("it is said", |stage| stage.warned(it).is_some());
    assert_eq!(stage.warned(it).unwrap(), "kubectl: probably fake-prod · PRODUCTION");
    std::fs::write(&config, of("fake-dev")).unwrap();
    stage.until("it is taken back", |stage| stage.warned(it).is_none());

    std::fs::write(stage.kube().join("live"), of("fake-prod")).unwrap();
    stage.types_line(it, "kubectl --kubeconfig live get pods");
    stage.until("its file is read", |stage| stage.warned(it).is_some());
    assert_eq!(stage.warned(it).unwrap(), "kubectl: fake-prod · PRODUCTION");
}

#[gpui::test]
fn what_runs_there_counts_as_what_was_typed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let it = stage.terminal();
    stage.types_line(it, "make deploy");
    let runs = |stage: &mut Stage, words: &[&str]| {
        let words = words.to_vec();
        stage.clusters.update(&mut stage.cx, |all, cx| all.runs_there(it, words.into_iter(), cx));
    };
    runs(&mut stage, &["kubectl --context fake-dev get po", "helm ls --kube-context fake-prod"]);
    assert_eq!(stage.warned(it).unwrap(), "helm: fake-prod · PRODUCTION");
    runs(&mut stage, &[]);
    assert_eq!(stage.warned(it), None);
}

#[gpui::test]
fn a_mark_that_cant_be_read_is_said_as_that(cx: &mut TestAppContext) {
    let unclear = ContextSettings { is_class_unclear: true, ..Default::default() };
    let contexts = [("fake-dev".to_owned(), unclear)].into();
    let mut stage = Stage::with(Options { contexts, ..options() }, cx);
    let it = stage.terminal();
    stage.types_line(it, "kubectl --context fake-dev get pods");
    assert_eq!(stage.warned(it).unwrap(), "kubectl: fake-dev · mark not understood");
    // Nothing of the settings can be read.
    let none = Options { contexts: Default::default(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(none.clone(), cx));
    assert_eq!(stage.warned(it), None);
    let word =
        |stage: &Stage| stage.clusters.read_with(&stage.cx, |all, _| all.warns_of(it, false));
    let said = word(&stage).unwrap();
    assert_eq!((&*said.word, said.is), ("kubectl · marks not read", WordIs::Warns));
    // With the feature off nobody looks.
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(Options { is_on: false, ..none }, cx));
    assert!(word(&stage).is_none());
}

#[gpui::test]
fn a_pane_of_a_context_says_only_its_own(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let it = stage.terminal();
    std::fs::write(
        stage.kube().join("config"),
        CONFIG.replace("current-context: fake-dev", "current-context: fake-prod"),
    )
    .unwrap();
    let terminal =
        stage.window.update(&mut stage.cx, |it, _, _| it.front_terminal().unwrap().clone());
    let pin = overterm_layout::SavedPin { context: "fake-dev".into(), ..Default::default() };
    stage.clusters.update(&mut stage.cx, |all, cx| all.pins(&terminal.unwrap(), pin, cx));
    stage.types_line(it, "kubectl get pods");
    stage.looked();
    assert_eq!(stage.warned(it), None);
    // Its words count for more than the pane's context.
    stage.types_line(it, "kubectl --context fake-prod get pods");
    assert_eq!(stage.warned(it).unwrap(), "kubectl: fake-prod · PRODUCTION");
}
