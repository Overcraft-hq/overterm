//! The previews as a whole, in windows nobody sees.

mod documents;
mod files;
mod hands;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod tables;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Context, Entity, Focusable as _, TestAppContext, VisualTestContext, Window,
};
use overterm_platform::{App, Platform};
use overterm_reader::test_support::{Closing, can_be_closed_off, processes};

use crate::model::Scene;
use crate::{Look, Preview, PreviewPane, Readers};

const APP: App =
    App { id: "io.github.overcraft-hq.overterm.tests", name: "Overterm Tests", folder: "tests" };

/// The programs that read files, where a build of the whole workspace puts
/// them: two folders above a test, or more where cargo keeps each crate's
/// apart.
fn programs() -> Option<PathBuf> {
    let has_all = |folder: &&Path| {
        ["overterm-model", "overterm-page", "overterm-picture"]
            .iter()
            .all(|name| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)).is_file())
    };
    let test = std::env::current_exe().unwrap();
    test.ancestors().skip(1).take(6).find(has_all).map(Path::to_owned)
}

/// Whether a file can be read here at all, for as long as a test has this.
fn can_read() -> Option<Closing> {
    if programs().is_none() {
        // `cargo test --workspace` builds them; this crate alone doesn't.
        eprintln!("not run: overterm-model, overterm-page and overterm-picture aren't built");
        return None;
    }
    can_be_closed_off()
}

fn readers() -> Readers {
    Readers::in_folder(&programs().unwrap_or_default(), &processes())
}

fn pane(path: &Path, window: &mut Window, cx: &mut Context<PreviewPane>) -> PreviewPane {
    pane_with(readers(), path, window, cx)
}

fn pane_with(
    readers: Readers,
    path: &Path,
    window: &mut Window,
    cx: &mut Context<PreviewPane>,
) -> PreviewPane {
    let head = std::fs::read(path).unwrap_or_default();
    let preview = Preview::of(path, &head[..head.len().min(crate::HEAD)]).expect("a preview");
    let platform = Platform::isolated(APP).unwrap();
    PreviewPane::open(path.to_owned(), preview, &platform, readers, Look::default(), window, cx)
}

struct Shown(Entity<PreviewPane>);

impl gpui::Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        gpui::div().size_full().child(self.0.clone())
    }
}

/// One in a window of its own, with the keyboard.
fn open<'a>(
    path: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<PreviewPane>, &'a mut VisualTestContext) {
    // Reading a file is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    cx.update(gpui_base::init);
    cx.update(crate::bind_keys);
    let cx = cx.add_empty_window();
    let pane = cx.update(|window, cx| {
        let pane = cx.new(|cx| pane(path, window, cx));
        let shown = pane.clone();
        window.replace_root(cx, |_, _| Shown(shown));
        window.focus(&pane.focus_handle(cx), cx);
        pane
    });
    cx.run_until_parked();
    (pane, cx)
}

/// Until it is so: other threads take their time.
fn until(
    cx: &mut VisualTestContext,
    what: &str,
    mut is_so: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let started = Instant::now();
    while !is_so(cx) {
        assert!(started.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
    }
}

/// Shows a model that was read in this process.
fn with_model(
    model: overterm_model3d::Model,
    cx: &mut TestAppContext,
) -> (Entity<PreviewPane>, &mut VisualTestContext, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tower.obj");
    // The pane has nothing to read yet.
    let (pane, cx) = open(&path, cx);
    pane.update(cx, |pane, cx| pane.show_scene(Arc::new(Scene::new(model)), cx));
    cx.run_until_parked();
    (pane, cx, folder)
}
