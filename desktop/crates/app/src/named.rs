//! A file or a folder whose name was pressed in a terminal's text, or that a program wrote
//! a link to. Whoever printed it chose it, so nothing is run by a press: text is opened in
//! the editor, a script as well as any other, what there is a preview of in that, and a
//! film or a sound by the system. Everything else is only shown where it lies: a program,
//! an installer, an archive, a folder.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use gpui::{Context, Window};
use overterm_editor::Target;
use overterm_field::here;
use overterm_platform::openers::Openers;
use overterm_preview::Preview;
use overterm_terminal::Named;
use overterm_window::{Host as _, Workspace};

use crate::editing::Editing;
use crate::host::go_to;

/// So much of a file says whether it is text, as Git has it.
const HEAD: u64 = 8192;

/// Kinds that are only looked at or listened to, whatever program the system has for them.
const HARMLESS: &[&str] = &[
    "aac", "aif", "aiff", "avi", "flac", "heic", "heif", "m4a", "m4v", "mkv", "mov", "mp3", "mp4",
    "mpeg", "mpg", "oga", "ogg", "ogv", "opus", "otf", "ttc", "ttf", "wav", "webm",
];

#[derive(Debug, PartialEq, Eq)]
enum Goes {
    /// The editor or a preview.
    Here,
    ToTheSystem,
    /// Shown in its folder.
    ToItsFolder,
}

impl Goes {
    /// Reads the disk.
    fn of(file: &Path) -> Self {
        let Ok(about) = std::fs::metadata(file) else { return Self::ToItsFolder };
        if !about.is_file() {
            return Self::ToItsFolder;
        }
        let mut head = Vec::new();
        let read = std::fs::File::open(file).and_then(|it| it.take(HEAD).read_to_end(&mut head));
        if read.is_err() {
            return Self::ToItsFolder;
        }
        if !head.contains(&0) || Preview::of_file(file).is_some() {
            return Self::Here;
        }
        let kind = file.extension().and_then(|it| it.to_str()).unwrap_or_default();
        let is_harmless = HARMLESS.contains(&kind.to_ascii_lowercase().as_str());
        if is_harmless && !runs(&about) { Self::ToTheSystem } else { Self::ToItsFolder }
    }
}

#[cfg(unix)]
fn runs(about: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    about.permissions().mode() & 0o111 != 0
}

/// By its name there, which is one of those above.
#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool {
    false
}

/// In the program that the system has for it, and whether one was started.
fn opens(openers: &Openers, file: &Path, own: &str) -> bool {
    if openers.asks_itself() {
        return openers.ask_the_system(file).is_ok();
    }
    let offered = openers.of(file, own);
    let default = offered.all.iter().find(|it| Some(&it.id) == offered.default.as_ref());
    default.is_some_and(|it| openers.open(file, it).is_ok())
}

pub fn open(editing: &Editing, named: &Named, window: &mut Window, cx: &mut Context<Workspace>) {
    let platform = &editing.launch.platform;
    let (openers, own) = (platform.openers().clone(), platform.app().id);
    let file = named.path.clone();
    let looks = cx.background_executor().spawn(async move {
        match Goes::of(&file) {
            Goes::ToTheSystem if opens(&openers, &file, own) => None,
            Goes::ToTheSystem => Some(Goes::ToItsFolder),
            other => Some(other),
        }
    });
    let (editing, target) = (editing.clone(), target(named));
    cx.spawn_in(window, async move |this, cx| {
        let goes = looks.await;
        here::update(&this, cx, |_, window, cx| match goes {
            Some(Goes::Here) => {
                let here = window.window_handle().downcast();
                cx.defer(move |cx| go_to(&target, here, cx));
            }
            Some(_) => editing.reveal(target.file(), cx),
            None => {}
        });
    })
    .detach();
}

fn target(named: &Named) -> Target {
    let file: PathBuf = named.path.clone();
    match named.line {
        Some(line) => Target::Line { file, line, column: named.column },
        None => Target::File(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_runs_is_given_to_the_system() {
        let root = tempfile::tempdir().unwrap();
        let goes = |name: &str, bytes: &[u8]| {
            let file = root.path().join(name);
            std::fs::write(&file, bytes).unwrap();
            Goes::of(&file)
        };
        assert_eq!(goes("main.rs", b"fn main() {}"), Goes::Here);
        assert_eq!(goes("install.command", b"#!/bin/sh\nrm -r x\n"), Goes::Here);
        assert_eq!(goes("empty", b""), Goes::Here);
        assert_eq!(goes("a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), Goes::Here);
        assert_eq!(goes("song.MP3", b"ID3\x04\0\0"), Goes::ToTheSystem);
        for (name, bytes) in [
            ("tool", &b"\xcf\xfa\xed\xfe\0\0"[..]),
            ("setup.exe", b"MZ\0\0"),
            ("a.dmg", b"x\0"),
            ("a.pkg", b"xar!\0"),
            ("a.zip", b"PK\x03\x04\0"),
            ("a.jar", b"PK\x03\x04\0"),
            ("a.lnk", b"L\0\0\0"),
            ("shop.sqlite", b"SQLite format 3\0"),
        ] {
            assert_eq!(goes(name, bytes), Goes::ToItsFolder, "{name}");
        }
        for folder in ["src", "Mail.app"] {
            std::fs::create_dir(root.path().join(folder)).unwrap();
            assert_eq!(Goes::of(&root.path().join(folder)), Goes::ToItsFolder);
        }
        assert_eq!(Goes::of(&root.path().join("missing")), Goes::ToItsFolder);
    }

    /// From the text that a program printed to the line in the editor.
    #[cfg(unix)]
    #[gpui::test]
    fn a_name_that_was_printed_opens_at_its_line(cx: &mut gpui::TestAppContext) {
        use crate::host::{First, tests::editor, workspace};
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src/main.rs"), "one\ntwo\nthree\n").unwrap();
        let mut editing = cx.update(Editing::isolated);
        editing.launch.shell = Some("/bin/sh".into());
        let first = First::Terminal(Some(root.path().to_owned()));
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        let named = Named { path: root.path().join("src/main.rs"), line: Some(2), column: Some(3) };
        let pane = window.update(cx, |it, _, _| it.front_terminal().unwrap().clone()).unwrap();
        pane.update(cx, |_, cx| cx.emit(overterm_terminal::PaneEvent::Named(named)));
        cx.run_until_parked();
        let editor = editor(window, cx);
        let begun = std::time::Instant::now();
        while editor.read_with(cx, |it, cx| it.selections(cx)).first() != Some(&(6..6)) {
            assert!(begun.elapsed().as_secs() < 20, "it isn't at its place");
            std::thread::sleep(std::time::Duration::from_millis(5));
            cx.run_until_parked();
        }
    }

    /// A program may be called like a film.
    #[cfg(unix)]
    #[test]
    fn a_program_by_another_name_is_one() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("film.mp4");
        std::fs::write(&file, b"\xcf\xfa\xed\xfe\0\0").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(Goes::of(&file), Goes::ToItsFolder);
    }
}
