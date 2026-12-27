//! Office documents, whose first page the system draws, if it does.

use std::path::Path;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_pictures::Bitmap;
use overterm_reader::Cancel;

use super::{Readers, open, open_with, readers, until};
use crate::PreviewPane;

/// Written by us: a heading and twelve lines.
pub(super) const LETTER: &[u8] = include_bytes!("letter.docx");

const NONE: &str = "Quick Look has no preview of this file.";

/// In the system's place: paper with a line for every byte of the file up to a
/// dozen, and grey where nothing was put.
pub(super) fn a_page(path: &Path, _: &Cancel) -> Result<Bitmap, String> {
    let file = if path.is_dir() { path.join("TXT.rtf") } else { path.to_owned() };
    let lines = std::fs::read(file).unwrap().len().min(12);
    let mut rgba = vec![[0; 4]; 600 * 800];
    for line in 0..lines {
        for y in 60 + line * 50..76 + line * 50 {
            rgba[y * 600 + 60..y * 600 + 540].fill([40, 40, 40, 255]);
        }
    }
    Ok(Bitmap { width: 600, height: 800, rgba })
}

pub(super) fn no_page(_: &Path, _: &Cancel) -> Result<Bitmap, String> {
    Err(NONE.to_owned())
}

/// Until nobody waits for it.
fn never(_: &Path, cancel: &Cancel) -> Result<Bitmap, String> {
    while !cancel.is_cancelled() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Err("Nobody hears this.".to_owned())
}

/// How many pixels of the page are dark.
fn ink(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Option<usize> {
    pane.read_with(cx, |pane, cx| {
        let picture = pane.picture()?.read(cx);
        Some(picture.pixels().levels[0].rgba.iter().filter(|pixel| pixel[0] < 128).count())
    })
}

#[gpui::test]
fn the_page_of_a_document_and_the_way_to_its_app(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("letter.docx");
    std::fs::write(&path, b"PK\x03\x04").unwrap();
    let (pane, cx) = open_with(Readers { office: a_page, ..readers() }, &path, cx);
    until(cx, "its page", |cx| ink(&pane, cx) == Some(4 * 16 * 480));
    // It is looked at as a picture is.
    cx.simulate_keystrokes("1");
    let view = pane.read_with(cx, |pane, _| pane.picture().unwrap().clone());
    assert_eq!(view.update(cx, |view, _| view.place().scale()), 1.0);
    assert!(cx.opened_path().is_none());
    cx.simulate_keystrokes("o");
    assert_eq!(cx.opened_path().as_ref(), Some(&path));

    std::fs::write(&path, b"PK\x03\x04 and more").unwrap();
    until(cx, "the page as it is now", |cx| ink(&pane, cx) == Some(12 * 16 * 480));
}

#[gpui::test]
fn a_folder_that_is_one_document(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("letter.rtfd");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("TXT.rtf"), "abc").unwrap();
    let (pane, cx) = open_with(Readers { office: a_page, ..readers() }, &path, cx);
    until(cx, "its page", |cx| ink(&pane, cx) == Some(3 * 16 * 480));
    // What is in it changes, the folder itself doesn't.
    std::fs::write(path.join("TXT.rtf"), "abcde").unwrap();
    until(cx, "the page as it is now", |cx| ink(&pane, cx) == Some(5 * 16 * 480));
}

#[gpui::test]
fn without_a_page_there_is_still_its_app(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("slides.key");
    std::fs::write(&path, b"PK\x03\x04").unwrap();
    let (pane, cx) = open_with(Readers { office: no_page, ..readers() }, &path, cx);
    until(cx, "a sentence", |cx| pane.read_with(cx, |pane, _| pane.failure().is_some()));
    pane.read_with(cx, |pane, _| assert_eq!(pane.failure(), Some(NONE)));
    cx.simulate_keystrokes("o");
    assert_eq!(cx.opened_path().as_ref(), Some(&path));
}

#[gpui::test]
fn nobody_has_to_wait_for_a_page(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sheet.xlsx");
    std::fs::write(&path, b"PK\x03\x04").unwrap();
    let (pane, cx) = open_with(Readers { office: never, ..readers() }, &path, cx);
    pane.update(cx, |pane, cx| pane.stop(cx));
    until(cx, "it stands still", |cx| {
        pane.read_with(cx, |pane, _| pane.failure() == Some("Stopped before it was read."))
    });
}

/// What this system does with one.
#[gpui::test]
fn a_letter_as_the_system_shows_it(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("letter.docx");
    std::fs::write(&path, LETTER).unwrap();
    let (pane, cx) = open(&path, cx);
    until(cx, "a page or a sentence", |cx| {
        pane.read_with(cx, |pane, _| pane.is_ready() || pane.failure().is_some())
    });
    let why = pane.read_with(cx, |pane, _| pane.failure().map(str::to_owned));
    if !cfg!(target_os = "macos") {
        assert_eq!(why.as_deref(), Some("Overterm can't show Word documents on this system."));
        return;
    }
    // A Mac that nobody is logged in to may have no Quick Look.
    if why.is_some() && std::env::var_os("CI").is_some() {
        eprintln!("not checked: {why:?}");
        return;
    }
    assert_eq!(why, None);
    let ink = ink(&pane, cx).unwrap();
    assert!((2_000..200_000).contains(&ink), "{ink}");
}
