//! A file that isn't there: a tab from the last time, a name given to the
//! program, a place a server knows. It is said so and it can be made. It is
//! opened as soon as it is there, whoever makes it.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Focusable as _, KeyDownEvent, Window, div, prelude::*, px};
use overterm_syntax::Language;
use overterm_text::{Document, OpenError};

use crate::pane::{EditorPane, Read, Stage};
use crate::places::top;

/// Why there is no text of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoText {
    /// Its folder is there, so it can be made.
    Missing,
    /// Neither is its folder.
    NoFolder,
    /// A link is there, and what it leads to isn't.
    LeadsNowhere,
    Failed(String),
}

impl NoText {
    fn of(error: OpenError, path: &Path) -> Self {
        let is_missing =
            matches!(&error, OpenError::Io(error) if error.kind() == io::ErrorKind::NotFound);
        if !is_missing {
            Self::Failed(error.to_string())
        } else if path.symlink_metadata().is_ok() {
            Self::LeadsNowhere
        } else if path.parent().is_some_and(Path::is_dir) {
            Self::Missing
        } else {
            Self::NoFolder
        }
    }

    fn words(&self, name: &str) -> String {
        match self {
            Self::Missing => format!("“{name}” isn’t there."),
            Self::NoFolder => format!("“{name}” isn’t there, and neither is its folder."),
            Self::LeadsNowhere => format!("“{name}” is a link to a file that isn’t there."),
            Self::Failed(why) => format!("{name} {why}"),
        }
    }
}

/// A file as it was read, and the top of the checkout that it is in.
pub(crate) type Opened = (Option<PathBuf>, Result<Read, NoText>);

/// Not on the interface's thread.
pub(crate) fn read(path: &Path, language: Option<&'static Language>) -> Opened {
    let read = Document::open(path).map(|document| Read::of(document, language));
    (top(path).map(Path::to_owned), read.map_err(|error| NoText::of(error, path)))
}

/// Makes it, empty. Whatever is there by now stays as it is.
fn make(path: &Path) -> io::Result<()> {
    match File::create_new(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

impl EditorPane {
    /// There is no file, and there may be one later.
    pub(crate) fn is_missing(&self) -> bool {
        matches!(&self.stage, Stage::Not(why) if !matches!(why, NoText::Failed(_)))
    }

    pub(crate) fn can_make_file(&self) -> bool {
        matches!(self.stage, Stage::Not(NoText::Missing))
    }

    pub fn make_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_make_file() {
            self.disk.wants_file = true;
            self.next_of_disk(window, cx);
        }
    }

    /// Looks whether it is there by now, and makes it before if `makes`.
    pub(crate) fn read_missing(
        &mut self,
        makes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.opening.clone() else { return };
        let language = self.options.language;
        let read = cx.background_executor().spawn(async move {
            let made = if makes { make(&path) } else { Ok(()) };
            (made, read(&path, language))
        });
        self.disk.is_saving = makes;
        self.disk.busy = Some(cx.spawn_in(window, async move |pane, cx| {
            let (made, read) = read.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                (pane.disk.busy, pane.disk.is_saving) = (None, false);
                if let Err(why) = made {
                    pane.say(why.to_string(), cx);
                }
                pane.opened(read, window, cx);
                pane.next_of_disk(window, cx);
            });
        }));
    }

    pub(crate) fn key_without_text(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let is_enter = key.key == "enter" && !key.modifiers.modified();
        if is_enter && self.view.focus_handle(cx).is_focused(window) {
            self.make_file(window, cx);
        }
    }

    /// In place of the text.
    pub(crate) fn no_text(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Stage::Not(why) = &self.stage else { return None };
        let make = self.can_make_file().then(|| {
            self.choice("make-file", "Create File", cx, |pane, window, cx| {
                pane.make_file(window, cx);
            })
        });
        let words = div().max_w_full().child(why.words(&self.name()));
        let area = div().p(px(16.)).flex().flex_col().items_start().gap(px(10.));
        Some(area.text_color(self.look.dim).child(words).children(make).into_any_element())
    }
}
