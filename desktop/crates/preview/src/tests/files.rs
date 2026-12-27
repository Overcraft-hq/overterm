//! Files that are read, written again, damaged and gone.

use std::path::Path;

use gpui::TestAppContext;
use image::{Rgba, RgbaImage};

#[cfg(unix)]
use super::{Readers, processes};
use super::{can_read, open, until};

fn write(path: &Path, size: (u32, u32), color: [u8; 4]) {
    // At once, as an editor of pictures would.
    let new = path.with_extension("new");
    RgbaImage::from_pixel(size.0, size.1, Rgba(color))
        .save_with_format(&new, image::ImageFormat::Png)
        .unwrap();
    std::fs::rename(new, path).unwrap();
}

#[gpui::test]
fn a_picture_that_is_written_again_is_shown_again(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.png");
    write(&path, (40, 30), [255, 0, 0, 255]);
    let (pane, cx) = open(&path, cx);
    let color = |pane: &gpui::Entity<crate::PreviewPane>, cx: &mut gpui::VisualTestContext| {
        pane.read_with(cx, |pane, cx| {
            pane.picture().map(|view| view.read(cx).pixels().levels[0].rgba[0])
        })
    };
    until(cx, "it is read", |cx| color(&pane, cx) == Some([255, 0, 0, 255]));

    // Looked at closely, it still is.
    let view = pane.read_with(cx, |pane, _| pane.picture().unwrap().clone());
    view.update(cx, |view, _| view.place().zoom(4.0, [10.0, 10.0]));
    let place = view.update(cx, |view, _| *view.place());
    write(&path, (40, 30), [0, 255, 0, 255]);
    until(cx, "the new one", |cx| color(&pane, cx) == Some([0, 255, 0, 255]));
    assert_eq!(view.update(cx, |view, _| *view.place()), place);

    // Half of one: what was there stays, and it is said.
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
    until(cx, "it says so", |cx| pane.read_with(cx, |pane, _| pane.stale().is_some()));
    let stale = pane.read_with(cx, |pane, _| pane.stale().unwrap().to_owned());
    assert_eq!(
        stale,
        "The file as it is now can't be shown: This image can't be shown. \
         This is the last version that could."
    );
    assert_eq!(color(&pane, cx), Some([0, 255, 0, 255]));

    write(&path, (40, 30), [0, 0, 255, 255]);
    until(cx, "whole again", |cx| color(&pane, cx) == Some([0, 0, 255, 255]));
    assert!(pane.read_with(cx, |pane, _| pane.stale().is_none()));
}

#[gpui::test]
fn hidden_it_reads_nothing(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.png");
    write(&path, (40, 30), [255, 0, 0, 255]);
    let (pane, cx) = open(&path, cx);
    until(cx, "it is read", |cx| pane.read_with(cx, |pane, _| pane.is_ready()));
    pane.update(cx, |pane, cx| pane.set_hidden(true, cx));
    write(&path, (41, 30), [0, 255, 0, 255]);
    let size = |cx: &mut gpui::VisualTestContext| {
        pane.read_with(cx, |pane, cx| pane.picture().unwrap().read(cx).pixels().size())
    };
    // As long as the other test needs to see one, and more.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    assert_eq!(size(cx), (40, 30));
    pane.update(cx, |pane, cx| pane.set_hidden(false, cx));
    until(cx, "seen again", |cx| size(cx) == (41, 30));
}

#[gpui::test]
fn what_cannot_be_read_is_a_sentence(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.png");
    std::fs::write(&path, b"\x89PNG\r\n\x1a\n\0\0").unwrap();
    let (pane, cx) = open(&path, cx);
    until(cx, "it fails", |cx| pane.read_with(cx, |pane, _| pane.failure().is_some()));
    pane.read_with(cx, |pane, _| assert_eq!(pane.failure(), Some("This image can't be shown.")));
    write(&path, (4, 4), [1, 2, 3, 255]);
    until(cx, "it is repaired", |cx| pane.read_with(cx, |pane, _| pane.is_ready()));
    assert!(pane.read_with(cx, |pane, _| pane.failure().is_none()));
}

/// Through the program that reads 3D files, as the app does it.
#[gpui::test]
fn a_model_is_read_by_the_program_beside_the_app(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sheet.stl");
    let stl = |corners: &str| {
        let corners = corners.replace("/", "\nvertex ");
        format!(
            "solid a\nfacet normal 0 0 1\nouter loop\nvertex {corners}\nendloop\nendfacet\nendsolid a\n"
        )
    };
    std::fs::write(&path, stl("0 0 0/20 0 0/0 10 0")).unwrap();
    let (pane, cx) = open(&path, cx);
    let line = |cx: &mut gpui::VisualTestContext| {
        pane.update(cx, |pane, cx| {
            pane.model().map(|view| view.clone().update(cx, |view, _| view.viewing().line()))
        })
    };
    until(cx, "it is read", |cx| line(cx).is_some());
    let said = line(cx).unwrap();
    assert!(
        said.starts_with("20 × 10 × 0 mm (STL says no unit: taken as mm) — 1 triangle"),
        "{said}"
    );

    std::fs::write(&path, stl("0 0 0/30 0 0/0 10 0")).unwrap();
    until(cx, "it is read again", |cx| line(cx).unwrap().starts_with("30 × 10 × 0 mm"));
    std::fs::write(&path, "solid a\nnothing of the kind").unwrap();
    until(cx, "it says so", |cx| pane.read_with(cx, |pane, _| pane.stale().is_some()));
    assert!(line(cx).unwrap().starts_with("30 × 10 × 0 mm"));
}

#[cfg(unix)]
#[gpui::test]
fn a_model_is_stopped_by_the_person_and_with_the_pane(cx: &mut TestAppContext) {
    is_stopped("a.stl", b"solid a\n", cx);
}

#[cfg(unix)]
#[gpui::test]
fn a_picture_is_stopped_by_the_person_and_with_the_pane(cx: &mut TestAppContext) {
    is_stopped("a.png", b"\x89PNG\r\n\x1a\n\0\0", cx);
}

/// A reader that never answers is stopped, and so is one nobody waits for.
#[cfg(unix)]
fn is_stopped(name: &str, file: &[u8], cx: &mut TestAppContext) {
    use gpui::AppContext as _;

    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(name);
    std::fs::write(&path, file).unwrap();
    let pids = folder.path().join("pids");
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/slow.sh");
    for program in ["overterm-model", "overterm-picture"] {
        std::os::unix::fs::symlink(script, folder.path().join(program)).unwrap();
    }
    let readers = Readers::in_folder(folder.path(), &processes());

    let cx = cx.add_empty_window();
    let pane = cx.update(|window, cx| {
        let pane = cx.new(|cx| super::pane_with(readers, &path, window, cx));
        let shown = pane.clone();
        window.replace_root(cx, |_, _| super::Shown(shown));
        pane
    });
    let started = |count: usize| {
        let pids = pids.clone();
        move |_: &mut gpui::VisualTestContext| {
            std::fs::read_to_string(&pids).is_ok_and(|pids| pids.lines().count() == count)
        }
    };
    // A signal of 0 asks only whether it is there.
    let is_gone = |at: usize| {
        let pids = std::fs::read_to_string(&pids).unwrap();
        let pid = pids.lines().nth(at).unwrap().to_owned();
        move |_: &mut gpui::VisualTestContext| {
            let asked = std::process::Command::new("/bin/kill").args(["-0", &pid]).output();
            !asked.unwrap().status.success()
        }
    };
    until(cx, "it is started", started(1));
    pane.update(cx, |pane, cx| pane.stop(cx));
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.failure(), Some("Stopped before it was read."));
    });
    until(cx, "it is stopped", is_gone(0));

    pane.update(cx, |pane, cx| pane.read(cx));
    until(cx, "it is started again", started(2));
    assert!(pane.read_with(cx, |pane, _| pane.failure().is_none()));
    drop(pane);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    until(cx, "it ends with the pane", is_gone(1));
}
