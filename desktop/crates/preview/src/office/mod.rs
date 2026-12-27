//! What Word, Excel, PowerPoint, Pages, Numbers, Keynote and OpenDocument's
//! programs write. Overterm reads none of it: on a Mac the system draws its
//! first page (`quick_look.rs`), elsewhere there is a sentence. Everywhere the
//! app that a file belongs to is a press away.

use std::path::Path;
use std::sync::Arc;

use gpui::{Context, Div, SharedString, div, prelude::*, px};
use overterm_pictures::Bitmap;
use overterm_reader::Cancel;

use crate::keys::{OpenOutside, Reveal};
use crate::look::{Look, control, line};
use crate::pane::PreviewPane;
use crate::picture::{Picture, Pixels};

#[cfg(target_os = "macos")]
mod quick_look;

/// Gives the first page of such a file, or a sentence. It takes the calling
/// thread until then.
pub type FirstPage = fn(&Path, &Cancel) -> Result<Bitmap, String>;

/// What a person calls them, and what their names end in.
const KINDS: &[(&str, &[&str])] = &[
    ("Word documents", &["doc", "docx", "docm", "dot", "dotx", "dotm"]),
    ("Excel workbooks", &["xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx", "xltm"]),
    (
        "PowerPoint presentations",
        &["ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "pot", "potx", "potm"],
    ),
    ("Pages documents", &["pages"]),
    ("Numbers spreadsheets", &["numbers"]),
    ("Keynote presentations", &["key"]),
    ("OpenDocument files", &["odt", "ods", "odp"]),
    ("RTFD documents", &["rtfd"]),
];

/// A Mac shows folders with these names as one file.
const FOLDERS: &[&str] = &["key", "numbers", "pages", "rtfd"];

/// How a zip begins, and how what Office wrote before 2007, or locked with a
/// password since.
const BEGINNINGS: [&[u8]; 2] = [b"PK\x03\x04", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"];

/// By its name and by its bytes: a `.key` is a private key too, a `.pot` a
/// translation, a `.dot` a graph, and many a `.xls` is a web page that a
/// server wrote. Those are texts, and Quick Look would show an empty page.
pub(crate) fn is_one(extension: &str, head: &[u8]) -> bool {
    called(extension).is_some() && BEGINNINGS.iter().any(|beginning| head.starts_with(beginning))
}

pub(crate) fn is_folder(extension: &str) -> bool {
    FOLDERS.contains(&extension)
}

fn called(extension: &str) -> Option<&'static str> {
    KINDS.iter().find(|(_, endings)| endings.contains(&extension)).map(|(called, _)| *called)
}

/// How this system draws them.
pub(crate) const FIRST_PAGE: FirstPage = first_page;

#[cfg(target_os = "macos")]
use quick_look::first_page;

#[cfg(not(target_os = "macos"))]
fn first_page(path: &Path, _: &Cancel) -> Result<Bitmap, String> {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let called = called(&extension).unwrap_or("documents of this kind");
    Err(format!("Overterm can't show {called} on this system."))
}

pub(crate) fn read(path: &Path, by: FirstPage, cancel: &Cancel) -> Result<Picture, String> {
    let mut page = by(path, cancel)?;
    // Paper is white where nothing was put on it.
    for pixel in &mut page.rgba {
        let white = 255 - pixel[3];
        *pixel = pixel.map(|part| part.saturating_add(white));
    }
    Ok(Picture {
        size: (page.width as u32, page.height as u32),
        pixels: Arc::new(Pixels::of(page)),
        bytes: 0,
        moves: None,
        note: None,
        is_page: true,
    })
}

/// Under the page: what it is, and the ways out.
pub(crate) fn foot(look: &Look, cx: &mut Context<PreviewPane>) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .pr(px(8.))
        .border_t_1()
        .border_color(look.border)
        .child(
            line(look, "Only its first page, as Quick Look draws it")
                .border_t_0()
                .flex_1()
                .min_w_0(),
        )
        .child(ways_out(look, cx))
}

/// The app it belongs to, and the folder it is in.
pub(crate) fn ways_out(look: &Look, cx: &mut Context<PreviewPane>) -> Div {
    let reveal: SharedString = if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in Folder"
    }
    .into();
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .text_size(px(12.))
        .line_height(px(18.))
        .child(
            control("open", "Open in Its Own App")
                .help("The app this computer opens it with (O)")
                .press(look, cx.listener(|pane, _, _, cx| pane.open_outside(&OpenOutside, cx))),
        )
        .child(
            control("reveal", reveal.clone())
                .help(format!("{reveal} (R)"))
                .press(look, cx.listener(|pane, _, _, cx| pane.reveal(&Reveal, cx))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_is_white_behind_what_is_drawn() {
        let half = |_: &Path, _: &Cancel| {
            Ok(Bitmap {
                width: 3,
                height: 1,
                rgba: vec![[0, 0, 0, 0], [60, 0, 0, 60], [9, 8, 7, 255]],
            })
        };
        let page = read(Path::new("a.docx"), half, &Cancel::new()).unwrap();
        assert_eq!(page.size, (3, 1));
        assert!(!page.pixels.has_alpha);
        let white = [255; 4];
        assert_eq!(page.pixels.levels[0].rgba, [white, [255, 195, 195, 255], [9, 8, 7, 255]]);
    }
}
