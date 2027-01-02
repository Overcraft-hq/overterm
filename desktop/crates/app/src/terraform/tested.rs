//! What `terraform test` found wrong, at its lines: of any test of the app's session, an
//! agent's and another window's too. It reads what is on the disk, so a file that was written
//! since it began shows none of it, and neither does a text with something unsaved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{Context, Entity, Task};
use overterm_editor::{EditorPane, Found};
use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform_run::session::{How, TestRun};

use super::{Terraforms, is_validated, marked};

const TEST: &str = "terraform test";

/// What stands in a pane's text, as long as it is that one.
#[derive(Default)]
pub struct Laid {
    version: u64,
    pub validated: Vec<Found>,
    tested: Vec<Found>,
    looking: Option<Task<()>>,
}

/// The last test of a root.
pub struct Tested {
    pub began: SystemTime,
    /// By where the files really are.
    found: BTreeMap<PathBuf, Vec<Diagnostic>>,
}

impl Tested {
    fn of(run: &TestRun) -> Self {
        let now = run.now();
        // One that was stopped has told a part of it.
        let is_whole = now.end.is_some_and(|it| matches!(it.how, How::Passed | How::Failed(_)));
        let folder = folder_of(run);
        let mut found: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
        for wrong in now.report.diagnostics.into_iter().filter(|_| is_whole) {
            let file = wrong.diagnostic.file.as_ref();
            if let Some(file) = file.and_then(|it| folder.join(it).canonicalize().ok()) {
                found.entry(file).or_default().push(wrong.diagnostic);
            }
        }
        Self { began: run.began(), found }
    }

    /// What it has against a file that is as it was then.
    fn has(&self, file: &Path, written: SystemTime) -> &[Diagnostic] {
        let found = self.found.get(file).filter(|_| written <= self.began);
        found.map(Vec::as_slice).unwrap_or_default()
    }
}

fn folder_of(run: &TestRun) -> PathBuf {
    let place = run.place();
    place
        .root
        .split('/')
        .filter(|it| !it.is_empty())
        .fold(place.checkout.clone(), |at, it| at.join(it))
}

impl Terraforms {
    /// Shows a pane what was found in its text. What belongs to another text is gone.
    pub(super) fn lay(
        &mut self,
        pane: &Entity<EditorPane>,
        set: impl FnOnce(&mut Laid),
        cx: &mut Context<Self>,
    ) {
        let version = pane.read(cx).version();
        let laid = self.laid.entry(pane.entity_id()).or_default();
        if laid.version != version {
            laid.version = version;
            laid.validated.clear();
            laid.tested.clear();
        }
        set(laid);
        let found = [&laid.validated[..], &laid.tested[..]].concat();
        pane.update(cx, |pane, cx| pane.set_found(found, cx));
    }

    /// Its failures take the place of those of the same root's last one.
    pub(super) fn test_ended(&mut self, run: &TestRun, cx: &mut Context<Self>) -> Task<()> {
        let (folder, run) = (folder_of(run), run.clone());
        let reads = cx.background_executor().spawn(async move { Tested::of(&run) });
        cx.spawn(async move |this, cx| {
            let tested = reads.await;
            let _ = this.update(cx, |it, cx| {
                // One that was begun before it may end after it.
                if it.tested.get(&folder).is_some_and(|last| last.began > tested.began) {
                    return;
                }
                it.tested.insert(folder, Arc::new(tested));
                let panes: Vec<_> = it.panes.iter().filter_map(|it| it.upgrade()).collect();
                panes.iter().for_each(|pane| it.look_for_tests(pane, cx));
            });
        })
    }

    /// What the last tests found in the file of a pane, if it is still the one they read.
    pub(super) fn look_for_tests(&mut self, pane: &Entity<EditorPane>, cx: &mut Context<Self>) {
        let it = pane.read(cx);
        let Some(file) = it.file().filter(|file| is_validated(file)).map(Path::to_owned) else {
            return;
        };
        if self.tested.is_empty() || it.is_unsaved() || it.is_reading() || !self.is_on(cx) {
            return;
        }
        let (version, text) = (it.version(), it.text().clone());
        let tests: Vec<_> = self.tested.values().cloned().collect();
        let finds = cx.background_executor().spawn(async move {
            let file = file.canonicalize().ok()?;
            let written = file.metadata().and_then(|it| it.modified()).ok()?;
            let text = text.to_string();
            let all = tests.iter().flat_map(|it| it.has(&file, written));
            Some(all.filter_map(|it| marked(it, &text, TEST)).collect::<Vec<_>>())
        });
        let of = pane.downgrade();
        let looking = cx.spawn(async move |this, cx| {
            let found = finds.await.unwrap_or_default();
            let _ = this.update(cx, |it, cx| {
                let Some(pane) = of.upgrade() else { return };
                let now = pane.read(cx);
                if now.version() == version && !now.is_unsaved() {
                    it.lay(&pane, |it| it.tested = found, cx);
                }
            });
        });
        self.laid.entry(pane.entity_id()).or_default().looking = Some(looking);
    }
}
