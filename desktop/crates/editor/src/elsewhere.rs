//! Save As: the text is written to another file, which is the pane's own from
//! then on. What was written and undone in it stays, and what hangs on a file's
//! name goes along: its language, the marks, the language server, who watches.
//!
//! Another file is never replaced unless the person said so here. The system's
//! dialog may have asked already, but not each does, and on a Mac GPUI may give
//! back another name than the panel asked about (`a.sql` for `a.sql.s`).

use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{
    App, AsyncApp, AsyncWindowContext, Context, EntityId, PromptLevel, SharedString, Task, Window,
};
use overterm_syntax::Language;
use overterm_text::{IndentStyle, SaveError};

use crate::blamed::Blamed;
use crate::breadcrumb::Breadcrumb;
use crate::pane::{EditorEvent, EditorPane, language_of};

type IsOpen = Rc<dyn Fn(&Path, EntityId, &mut App) -> bool>;

/// Whether another pane than the one that is named has a file open: two of one
/// file would write over each other. The owner of the panes knows.
#[derive(Clone)]
pub struct Others(IsOpen);

impl Others {
    /// Never asked while a window is being changed.
    pub fn new(have: impl Fn(&Path, EntityId, &mut App) -> bool + 'static) -> Self {
        Self(Rc::new(have))
    }
}

impl Default for Others {
    fn default() -> Self {
        Self::new(|_, _, _| false)
    }
}

impl fmt::Debug for Others {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Others")
    }
}

type Named = Rc<dyn Fn(&App) -> Option<SharedString>>;

/// The program that files were opened in last, by its name. The owner of the panes
/// knows it, and opens them.
#[derive(Clone)]
pub struct Opener(Named);

impl Opener {
    pub fn new(name: impl Fn(&App) -> Option<SharedString> + 'static) -> Self {
        Self(Rc::new(name))
    }

    pub(crate) fn name(&self, cx: &App) -> Option<SharedString> {
        (self.0)(cx)
    }
}

impl Default for Opener {
    fn default() -> Self {
        Self::new(|_| None)
    }
}

impl fmt::Debug for Opener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Opener")
    }
}

/// A Save As that waits for its turn at the disk.
pub(crate) struct Going {
    pub path: PathBuf,
    /// The person said that the file there may go.
    pub replaces: bool,
    pub went: oneshot::Sender<Went>,
}

pub(crate) enum Went {
    There,
    /// It is there already. Nothing was written.
    Taken,
    /// Said in a bar.
    Asked,
    Not(String),
}

impl Went {
    pub fn of(error: SaveError) -> Self {
        match error {
            SaveError::Taken => Self::Taken,
            SaveError::Conflict(_) => Self::Asked,
            error => Self::Not(error.to_string()),
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl EditorPane {
    pub(crate) fn can_go_elsewhere(&self) -> bool {
        self.is_here() && self.document.file().is_some() && self.document.read_only().is_none()
    }

    /// Asks where, and saves the text there; whether it did is what comes back.
    pub fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let file = self.file().filter(|_| self.can_go_elsewhere());
        let Some((folder, name)) = file.and_then(|file| file.parent().zip(file.file_name())) else {
            self.say(self.document.read_only().unwrap_or("Nothing here to save"), cx);
            return Task::ready(false);
        };
        let asked = cx.prompt_for_new_path(folder, name.to_str());
        let held = self.disk.hold();
        cx.spawn_in(window, async move |pane, cx| {
            let _held = held;
            let path = match asked.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return false,
                Ok(Err(error)) => {
                    let _ = pane.update(cx, |pane, cx| pane.say(error.to_string(), cx));
                    return false;
                }
            };
            match Self::in_window(&pane, cx, |pane, window, cx| pane.save_to(path, window, cx)) {
                Ok(saved) => saved.await,
                Err(_) => false,
            }
        })
    }

    /// Saves the text to `path`, which is its file from then on. Asks before
    /// another file goes, and leaves one that is open in another pane.
    pub fn save_to(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let (others, own) = (self.options.others.clone(), cx.entity_id());
        let held = self.disk.hold();
        cx.spawn_in(window, async move |pane, cx| {
            let _held = held;
            let name = name_of(&path);
            let asks: &AsyncApp = cx;
            if asks.update(|cx| (others.0)(&path, own, cx)) {
                let why = "It is open in another tab. Close it there first, or save it there.";
                return tell(&name, why, cx).await;
            }
            let mut replaces = false;
            loop {
                let going = path.clone();
                let went = Self::in_window(&pane, cx, |pane, window, cx| {
                    pane.go_elsewhere(going, replaces, window, cx)
                });
                let Ok(went) = went else { return false };
                match went.await {
                    Ok(Went::There) => return true,
                    Ok(Went::Taken) => replaces = true,
                    Ok(Went::Not(why)) => return tell(&name, &why, cx).await,
                    // The pane is gone, or the text goes to yet another place.
                    Ok(Went::Asked) | Err(_) => return false,
                }
                let question = format!("Replace “{name}”?");
                let is_lost = "It is there already, and what it holds is lost.";
                let answers = ["Replace", "Cancel"];
                let answer = cx.prompt(PromptLevel::Warning, &question, Some(is_lost), &answers);
                if answer.await != Ok(0) {
                    return false;
                }
            }
        })
    }

    /// The text is in another file now, and `top` is that one's checkout.
    pub(crate) fn is_elsewhere(
        &mut self,
        top: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.document.file().map(|file| file.path().to_owned()) else { return };
        self.top = top;
        let language = self.options.language.or_else(|| language_of(&file, self.text()));
        let id = |language: Option<&'static Language>| language.map(|language| language.id);
        if id(language) != self.language_id() {
            let text = self.text().clone();
            self.colors.reset(language, &text);
            self.indent = IndentStyle::detect(&text, id(language));
            self.set_wraps(self.wants_wrap(language), window, cx);
            self.parse(cx);
        }
        self.breadcrumb = Breadcrumb::default();
        self.breadcrumb_asks(cx);
        // What the server said was of the file by its old name.
        self.set_servers(self.options.servers.clone(), cx);
        self.blamed = Blamed::default();
        self.forget_marks(cx);
        self.read_conflicts_anew(cx);
        self.follow_file(window, cx);
        self.is_used(cx);
        self.dress(cx);
        cx.emit(EditorEvent::SavedAs(file));
    }
}

/// Why it wasn't written. The person was in a dialog, so this is one too.
async fn tell(name: &str, why: &str, cx: &mut AsyncWindowContext) -> bool {
    let title = format!("“{name}” could not be saved");
    let _ = cx.prompt(PromptLevel::Critical, &title, Some(why), &["OK"]).await;
    false
}
