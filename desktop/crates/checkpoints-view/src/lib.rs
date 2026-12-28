//! What changed in the checkout of the tab in front since an agent's turn, with the reason
//! that the agent gave, and the way back to how it was: a view at the right of the window.
//!
//! The checkpoints are `overterm-checkpoints`', the reasons `overterm-usage`'s. What is read
//! and what is put back is the app's part ([`Source`]): this only shows it, and reads nothing
//! while it isn't on screen.

mod drawing;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Global, KeyDownEvent, Pixels,
    Point, ScrollHandle, Task, WeakEntity, Window,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_checkpoints::restore::Interrupted;
use overterm_checkpoints::{Checkpoint, Since};
use overterm_git::diff::{self, Line};
use overterm_git::status::ChangedFile;
use overterm_usage::edits::Edit;
use overterm_window::{About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, Workspace};

/// An agent writes files for as long as it works, and nobody says so.
const EVERY: Duration = Duration::from_secs(15);
/// So many files are listed.
const FILES: usize = 300;

/// It has no key and no command of its own: in Swift this is a part of Changes, and that
/// one's are for the pane that stages and commits.
pub static CHECKPOINTS: About = About {
    id: "checkpoints",
    name: "Checkpoints",
    icon: Icon::BACK_IN_TIME,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

/// What was read of a checkout.
#[derive(Clone, Debug, Default)]
pub struct Read {
    /// `None`: there is no checkpoint, and `note` says why.
    pub since: Option<Arc<Since>>,
    pub note: Option<String>,
    /// A restore that Overterm didn't live to end.
    pub interrupted: Option<Interrupted>,
}

/// Why files were changed, by the agents' own logs.
#[derive(Clone, Debug, Default)]
pub struct Why {
    /// By the file as git names it, the newest first, each with another reason.
    pub edits: HashMap<String, Vec<Edit>>,
    /// Agents in this checkout whose logs aren't read, by their names.
    pub unread: Vec<String>,
}

impl Why {
    /// For a file that no log explains.
    fn unread(&self) -> Option<String> {
        let (last, others) = self.unread.split_last()?;
        let who = match others {
            [] => format!("{last}’s session isn’t"),
            _ => format!("{} and {last}’s sessions aren’t", others.join(", ")),
        };
        Some(format!("{who} read: why it changed isn’t shown"))
    }
}

/// What changed in one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    lines: Vec<Line>,
    is_cut: bool,
}

impl Diff {
    const LINES: usize = 400;
    const LETTERS: usize = 400;

    /// Of what git says. It may be long: not for the interface's thread.
    pub fn new(said: &str) -> Self {
        let (mut lines, is_cut) = diff::parse(said, Self::LINES);
        lines.retain(|it| it.kind != diff::Kind::Meta);
        for line in &mut lines {
            if let Some((end, _)) = line.text.char_indices().nth(Self::LETTERS) {
                line.text.truncate(end);
                line.text.push('…');
            }
        }
        Self { lines, is_cut }
    }
}

/// What the person asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// Puts the checkout back to this one. Whoever does it asks first.
    Restore(Box<Checkpoint>),
    /// The one that was interrupted is left as it is.
    LeaveInterrupted,
}

/// The app's part.
pub trait Source: 'static {
    /// The checkout of `folder` since `picked`, or, where that isn't among its checkpoints,
    /// since the last one that it differs from.
    fn read(&self, folder: PathBuf, picked: Option<String>, cx: &mut App) -> Task<Read>;
    fn why(&self, folder: PathBuf, since: Arc<Since>, cx: &mut App) -> Task<Why>;
    fn diff(
        &self,
        folder: PathBuf,
        since: Arc<Since>,
        file: ChangedFile,
        cx: &mut App,
    ) -> Task<Result<Diff, String>>;
    fn does(&self, what: Does, folder: PathBuf, window: &mut Window, cx: &mut Context<Workspace>);
}

/// The windows' own, so that who takes a checkpoint can tell them.
#[derive(Default)]
struct All(Vec<WeakEntity<List>>);

impl Global for All {}

/// A checkpoint was taken, or one was put back: whoever shows them reads them again.
pub fn changed(cx: &mut App) {
    let all = cx.default_global::<All>().0.clone();
    for list in all {
        let _ = list.update(cx, |it, cx| it.reads(cx));
    }
}

pub struct Checkpoints(Entity<List>);

impl Checkpoints {
    pub fn new(source: Rc<dyn Source>, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        let list = cx.new(|cx| List::new(source, workspace, cx));
        let all = &mut cx.default_global::<All>().0;
        all.retain(|it| it.upgrade().is_some());
        all.push(list.downgrade());
        Self(list)
    }
}

impl Panel for Checkpoints {
    fn about(&self) -> &'static About {
        &CHECKPOINTS
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front.directory.clone(), cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

/// The file whose lines are shown.
struct Open {
    file: String,
    /// `None` until it was read once.
    diff: Option<Result<Diff, String>>,
    _reading: Task<()>,
}

pub(crate) struct List {
    source: Rc<dyn Source>,
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    front: Option<PathBuf>,
    /// The checkpoint that the person chose, by its id. One of another checkout is in none
    /// of this one's.
    picked: Option<String>,
    /// Of `front`. `None` until it was read once.
    read: Option<Read>,
    why: Why,
    /// The file that the keyboard is at.
    marked: Option<String>,
    open: Option<Open>,
    is_shown: bool,
    looking: Option<Task<()>>,
    reading: Option<Task<()>>,
    /// For the reasons.
    asking: Option<Task<()>>,
    is_due: bool,
}

impl List {
    fn new(
        source: Rc<dyn Source>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            source,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            front: None,
            picked: None,
            read: None,
            why: Why::default(),
            marked: None,
            open: None,
            is_shown: false,
            looking: None,
            reading: None,
            asking: None,
            is_due: false,
        }
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        (self.looking, self.reading, self.asking) = (None, None, None);
        self.is_due = false;
        if shown {
            self.looking = Some(cx.spawn(async move |this, cx| {
                loop {
                    if this.update(cx, |this, cx| this.reads(cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(EVERY).await;
                }
            }));
        }
    }

    fn look_at(&mut self, front: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.front == front {
            return;
        }
        self.front = front;
        // Nothing of the other checkout stands there to be pressed.
        (self.read, self.why, self.open, self.marked) = (None, Why::default(), None, None);
        (self.reading, self.asking, self.is_due) = (None, None, false);
        self.reads(cx);
        cx.notify();
    }

    /// Reads it again, once for all that asked meanwhile.
    fn reads(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.front.clone().filter(|_| self.is_shown) else { return };
        if self.reading.is_some() {
            self.is_due = true;
            return;
        }
        let source = self.source.clone();
        let read = source.read(folder, self.picked.clone(), cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.takes(read, cx);
                if std::mem::take(&mut this.is_due) {
                    this.reads(cx);
                }
            });
        }));
    }

    fn takes(&mut self, read: Read, cx: &mut Context<Self>) {
        let before = self.read.as_ref().and_then(|it| it.since.clone());
        let is_same = matches!((&before, &read.since), (Some(before), Some(now))
            if (&before.one.id, &before.now) == (&now.one.id, &now.now));
        self.read = Some(read);
        cx.notify();
        let paths: Vec<String> = self.files().iter().map(|it| it.path.clone()).collect();
        if self.marked.as_ref().is_none_or(|it| !paths.contains(it)) {
            self.marked = paths.first().cloned();
        }
        if let Some(open) = self.open.as_ref().map(|it| it.file.clone()) {
            match paths.contains(&open) {
                true if is_same => {}
                true => self.opens(open, cx),
                false => self.open = None,
            }
        }
        self.asks_why(cx);
    }

    /// The logs are read after the files are there: the first time that takes a while. An
    /// agent may say more of the same files later.
    fn asks_why(&mut self, cx: &mut Context<Self>) {
        let since = self.read.as_ref().and_then(|it| it.since.clone());
        let since = since.filter(|it| !it.files.is_empty());
        let (Some(folder), Some(since)) = (self.front.clone(), since) else {
            self.asking = None;
            return;
        };
        let source = self.source.clone();
        let why = source.why(folder, since, cx);
        self.asking = Some(cx.spawn(async move |this, cx| {
            let why = why.await;
            let _ = this.update(cx, |this, cx| {
                this.why = why;
                cx.notify();
            });
        }));
    }

    pub(crate) fn files(&self) -> &[ChangedFile] {
        let since = self.read.as_ref().and_then(|it| it.since.as_deref());
        let files = since.map(|it| it.files.as_slice()).unwrap_or_default();
        &files[..files.len().min(FILES)]
    }

    /// Shows the lines of a file. Those that stand there stay until the new ones are read.
    fn opens(&mut self, file: String, cx: &mut Context<Self>) {
        let since = self.read.as_ref().and_then(|it| it.since.clone());
        let (Some(folder), Some(since)) = (self.front.clone(), since) else { return };
        let Some(changed) = since.files.iter().find(|it| it.path == file).cloned() else { return };
        let source = self.source.clone();
        let read = source.diff(folder, since, changed, cx);
        let reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = &mut this.open {
                    open.diff = Some(read);
                }
                cx.notify();
            });
        });
        let before = self.open.take().filter(|it| it.file == file);
        let diff = before.and_then(|it| it.diff);
        self.open = Some(Open { file, diff, _reading: reading });
        cx.notify();
    }

    fn press(&mut self, file: &str, cx: &mut Context<Self>) {
        self.marked = Some(file.to_owned());
        if self.open.take_if(|it| it.file == file).is_none() {
            self.opens(file.to_owned(), cx);
        }
        cx.notify();
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let files = self.files();
        let at = files.iter().position(|it| Some(&it.path) == self.marked.as_ref());
        let last = files.len().saturating_sub(1);
        let to = at.map_or(0, |it| it.saturating_add_signed(by).min(last));
        let marked = files.get(to).map(|it| it.path.clone());
        self.marked = marked;
        self.scroll.scroll_to_item(to);
        cx.notify();
    }

    fn picks(&mut self, id: String, cx: &mut Context<Self>) {
        self.picked = Some(id);
        // One that is on its way is of the other checkpoint.
        self.reading = None;
        self.reads(cx);
    }

    fn does(&self, what: Does, window: &mut Window, cx: &mut Context<Self>) {
        let (source, workspace) = (self.source.clone(), self.workspace.clone());
        let Some(folder) = self.front.clone() else { return };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |_, cx| source.does(what, folder, window, cx));
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(CHECKPOINTS.id, window, cx));
        });
    }

    /// All the checkpoints, to compare with another one.
    fn menu(&self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(since) = self.read.as_ref().and_then(|it| it.since.clone()) else { return };
        let (list, workspace) = (cx.weak_entity(), self.workspace.clone());
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let item = |one: &Checkpoint| {
            let (list, id) = (list.clone(), one.id.clone());
            let picks = MenuItem::new(one.label(now, &zone), move |_, cx| {
                let _ = list.update(cx, |it, cx| it.picks(id.clone(), cx));
            });
            Entry::from(picks.checked(one.id == since.one.id))
        };
        let entries = since.all.iter().map(item).collect();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.walk(1, cx),
            "k" | "up" => self.walk(-1, cx),
            "enter" => {
                if let Some(file) = self.marked.clone() {
                    self.press(&file, cx);
                }
            }
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}
