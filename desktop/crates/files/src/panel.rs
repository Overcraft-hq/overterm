//! The panel while it is on screen: which folder it shows, what it reads of
//! it, and that it goes on being true.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, ScrollStrategy, Task, UniformListScrollHandle,
    WeakEntity, Window, prelude::*,
};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, PanelCommand, Stands, Workspace};

use crate::disk;
use crate::follow::{Follower, News, Read, Way};
use crate::marks::Marks;
use crate::moves::Copying;
use crate::tree::Tree;
use crate::verbs::Naming;

pub static FILES: About = About {
    id: "files",
    name: "Files",
    icon: Icon::FILES,
    key: None,
    stands: Stands::Beside,
    commands: &[PanelCommand { id: FOCUS, title: "Focus the File Tree", key: None }],
};

const FOCUS: &str = "files.focus";

/// Between two readings of a folder that goes on changing, at least this many
/// times as long as one takes.
const REST: u32 = 5;

/// Who is told the folder shown, to say its marks.
type AsksMarks = Rc<dyn Fn(Option<PathBuf>, &mut App)>;

/// The panel as a window has it.
#[derive(Clone)]
pub struct Files(pub(crate) Entity<FilesPanel>);

impl Files {
    pub fn new(platform: Platform, cx: &mut Context<Workspace>) -> Self {
        let window = cx.weak_entity();
        Self(cx.new(|cx| FilesPanel::new(platform, window, cx)))
    }

    /// Who says what is said of the rows: told the folder shown whenever that
    /// changes, and none while the panel isn't on screen. It answers with
    /// [`set_marks`](Self::set_marks).
    pub fn ask_marks_of(&self, asked: impl Fn(Option<PathBuf>, &mut App) + 'static, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            let asked: AsksMarks = Rc::new(asked);
            (it.asks_marks, it.told) = (Some(asked), None);
            let root = it.tree.root().filter(|_| it.is_shown).map(Path::to_owned);
            it.tell_marks(root, cx);
        });
    }

    /// What is said of the rows from now on, in place of what was.
    pub fn set_marks(&self, marks: Marks, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.marks = marks;
            cx.notify();
        });
    }
}

impl Panel for Files {
    fn about(&self) -> &'static About {
        &FILES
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
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        if command != FOCUS {
            return;
        }
        // The window is at work: what is asked of it waits until it is done.
        let panel = self.0.downgrade();
        window.defer(cx, move |window, cx| {
            let Some(panel) = panel.upgrade() else { return };
            let (focus, workspace) =
                panel.read_with(cx, |it, _| (it.focus.clone(), it.window.clone()));
            // Shown with the keyboard in it, it would go.
            if !focus.contains_focused(window, cx) {
                let _ = workspace.update(cx, |it, cx| it.show_panel(FILES.id, window, cx));
            }
            panel.update(cx, |it, cx| {
                it.wants_a_row = true;
                it.stand(cx);
            });
        });
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

/// What tells of the folder that is shown, from when it is till it isn't.
struct Hearing {
    way: Way,
    read: Read,
    tell: mpsc::UnboundedSender<News>,
    follower: Option<Follower>,
    /// The open folders that the follower knows of.
    open: HashSet<PathBuf>,
    starting: Option<Task<()>>,
    _hearing: Task<()>,
}

pub(crate) struct FilesPanel {
    pub tree: Tree,
    pub platform: Platform,
    pub window: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub home: PathBuf,
    is_shown: bool,
    /// The keyboard was sent here: the first row is selected where none is, once there is
    /// one, for the keys to be about something from the start.
    wants_a_row: bool,
    front: Front,
    /// The tab's folder that the tree is of, and whether a file was in front.
    placed: Option<(PathBuf, bool)>,
    placing: Option<Task<()>>,
    hearing: Option<Hearing>,
    opening: Option<Task<()>>,
    refreshing: Option<Task<()>>,
    /// Two readings of a folder may end in the other order: which of them was
    /// the last to begin of those that are known.
    begun: u64,
    known: HashMap<PathBuf, u64>,
    /// Why changes aren't heard of.
    pub deaf: Option<String>,
    /// What didn't work, until something else is done.
    pub failed: Option<String>,
    pub naming: Option<Naming>,
    pub copying: Vec<Copying>,
    pub marks: Marks,
    asks_marks: Option<AsksMarks>,
    /// The folder that whoever says the marks was told of last.
    told: Option<PathBuf>,
    /// The row that is being dragged, while the pointer is in the window.
    pub dragged: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    pub quick_look: Option<crate::quick_look::QuickLook>,
    /// How often folders were read, and for how many a change was drawn.
    #[cfg(test)]
    pub reads: usize,
    #[cfg(test)]
    pub draws: usize,
}

impl FilesPanel {
    fn new(platform: Platform, window: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let home = platform.folders().path(Folder::Home).to_owned();
        Self {
            tree: Tree::default(),
            platform,
            window,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            home,
            is_shown: false,
            wants_a_row: false,
            front: Front::default(),
            placed: None,
            placing: None,
            hearing: None,
            opening: None,
            refreshing: None,
            begun: 0,
            known: HashMap::new(),
            deaf: None,
            failed: None,
            naming: None,
            copying: Vec::new(),
            marks: Marks::new(),
            asks_marks: None,
            told: None,
            dragged: None,
            #[cfg(target_os = "macos")]
            quick_look: None,
            #[cfg(test)]
            reads: 0,
            #[cfg(test)]
            draws: 0,
        }
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            self.place(cx);
        } else {
            (self.placed, self.placing, self.naming) = (None, None, None);
            self.wants_a_row = false;
            (self.opening, self.refreshing) = (None, None);
            self.stop_hearing(cx);
            #[cfg(target_os = "macos")]
            self.close_quick_look(cx);
            self.tell_marks(None, cx);
        }
    }

    /// Whoever says the marks hears of the folder shown, after this update.
    fn tell_marks(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.told == root {
            return;
        }
        if root.is_none() {
            self.marks.clear();
        }
        self.told = root.clone();
        let Some(asked) = self.asks_marks.clone() else { return };
        cx.defer(move |cx| asked(root, cx));
    }

    fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        let has_another_file = front.file.is_some() && front.file != self.front.file;
        self.front = front.clone();
        if !self.is_shown {
            return;
        }
        if self.wants() != self.placed {
            self.place(cx);
        } else if has_another_file {
            self.reveal_front(cx);
        }
    }

    fn wants(&self) -> Option<(PathBuf, bool)> {
        Some((self.front.directory.clone()?, self.front.file.is_some()))
    }

    /// Finds the folder to show for the tab in front, and shows it.
    fn place(&mut self, cx: &mut Context<Self>) {
        let directory = self.front.directory.clone();
        self.placed = self.wants();
        // A file that is in the tree stays in it, though it be a checkout's
        // inside this one: the tree doesn't jump at a press on its row.
        let is_in = |root: &&Path| self.front.file.as_ref().is_some_and(|it| it.starts_with(root));
        if let Some(root) = self.tree.root().filter(is_in).map(ToOwned::to_owned) {
            self.placing = None;
            return self.set_root(Some(root), cx);
        }
        let Some(directory) = directory else {
            self.placing = None;
            return self.set_root(None, cx);
        };
        let home = self.home.clone();
        let found =
            cx.background_executor().spawn(async move { checkout_of(&directory, Some(&home)) });
        self.placing = Some(cx.spawn(async move |this, cx| {
            let root = found.await;
            let _ = this.update(cx, |this, cx| {
                this.placing = None;
                this.set_root(Some(root), cx);
            });
        }));
    }

    fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.tree.root() != root.as_deref() {
            self.tree.set_root(root);
            // Another checkout's marks say nothing here.
            self.marks.clear();
            self.stop_hearing(cx);
            (self.naming, self.failed) = (None, None);
            (self.opening, self.refreshing) = (None, None);
            self.known.clear();
            cx.notify();
        }
        if self.hearing.is_none() {
            // Also the tree as it was when the panel went from the screen.
            self.tree.all_changed();
            self.hear(cx);
        }
        self.reveal_front(cx);
        self.stand(cx);
        self.read(cx);
        let root = self.tree.root().map(Path::to_owned);
        self.tell_marks(root, cx);
    }

    fn reveal_front(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.front.file.clone() {
            self.reveal(&file, cx);
        }
    }

    /// Selects a file once the folders on the way to it are read.
    pub fn reveal(&mut self, file: &Path, cx: &mut Context<Self>) {
        if self.tree.reveal(file) {
            self.show_selection();
            cx.notify();
        }
        self.read(cx);
    }

    fn stand(&mut self, cx: &mut Context<Self>) {
        // Until it is placed the rows are another folder's.
        if !self.wants_a_row || self.placing.is_some() || self.tree.rows().is_empty() {
            return;
        }
        self.wants_a_row = false;
        if self.tree.selected().is_none() {
            self.tree.step(1);
            cx.notify();
        }
        self.show_selection();
    }

    pub fn show_selection(&self) {
        if let Some((at, _)) = self.tree.selected() {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// All of it anew, the hearing too.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.stop_hearing(cx);
        (self.opening, self.refreshing) = (None, None);
        (self.deaf, self.failed) = (None, None);
        self.tree.all_changed();
        self.hear(cx);
        self.read(cx);
        cx.notify();
    }

    // Reading.

    /// Reads what is in view and was never read, or has changed. Called after
    /// everything that may leave something to read.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        if self.opening.is_none() {
            let folders = self.tree.missing();
            if !folders.is_empty() {
                let (begun, listings) = self.start_reading(folders, cx);
                self.opening = Some(cx.spawn(async move |this, cx| {
                    let listings = listings.await;
                    let _ = this.update(cx, |this, cx| {
                        this.opening = None;
                        this.listed(begun, listings, cx);
                    });
                }));
            }
        }
        if self.refreshing.is_none() {
            let folders = self.tree.stale();
            if !folders.is_empty() {
                let from = cx.background_executor().now();
                let (begun, listings) = self.start_reading(folders, cx);
                self.refreshing = Some(cx.spawn(async move |this, cx| {
                    let listings = listings.await;
                    let took = cx.background_executor().now() - from;
                    if this.update(cx, |this, cx| this.listed(begun, listings, cx)).is_err() {
                        return;
                    }
                    let rest = (took * REST).min(Duration::from_secs(5));
                    cx.background_executor().timer(rest).await;
                    let _ = this.update(cx, |this, cx| {
                        this.refreshing = None;
                        this.read(cx);
                    });
                }));
            }
        }
        self.hear(cx);
    }

    fn start_reading(
        &mut self,
        folders: Vec<PathBuf>,
        cx: &Context<Self>,
    ) -> (u64, Task<Vec<disk::Listing>>) {
        self.begun += 1;
        #[cfg(test)]
        {
            self.reads += folders.len();
        }
        let read = self.hearing.as_ref().map(|it| it.read.clone()).unwrap_or_default();
        let listings = cx.background_executor().spawn(async move {
            let list = |folder: &PathBuf| {
                read.add(folder);
                disk::list(folder)
            };
            folders.iter().map(list).collect()
        });
        (self.begun, listings)
    }

    fn listed(&mut self, begun: u64, listings: Vec<disk::Listing>, cx: &mut Context<Self>) {
        let selection = self.tree.selection().map(ToOwned::to_owned);
        let mut is_other = false;
        for listing in listings {
            let known = self.known.entry(listing.folder.clone()).or_default();
            if *known > begun {
                continue;
            }
            *known = begun;
            is_other |= self.tree.listed(listing);
        }
        if is_other {
            #[cfg(test)]
            {
                self.draws += 1;
            }
            if self.tree.selection() != selection.as_deref() {
                self.show_selection();
            }
            cx.notify();
            self.stand(cx);
        }
        self.read(cx);
    }

    // Hearing of changes.

    fn stop_hearing(&mut self, cx: &Context<Self>) {
        if let Some(hearing) = self.hearing.take() {
            // It may take the system a moment.
            cx.background_executor().spawn(async move { drop(hearing.follower) }).detach();
        }
    }

    /// Follows the tree as it is now: nothing to do if it is followed so.
    fn hear(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.tree.root().map(ToOwned::to_owned) else { return };
        if self.hearing.is_none() {
            let (tell, mut told) = mpsc::unbounded();
            let hearing = cx.spawn(async move |this, cx| {
                while let Some(news) = told.next().await {
                    if this.update(cx, |this, cx| this.heard(news, cx)).is_err() {
                        return;
                    }
                }
            });
            self.deaf = None;
            self.hearing = Some(Hearing {
                way: Way::of(&root, Some(&self.home)),
                read: Read::default(),
                tell,
                follower: None,
                open: HashSet::new(),
                starting: None,
                _hearing: hearing,
            });
        }
        let Some(hearing) = &mut self.hearing else { return };
        let open: HashSet<PathBuf> = match hearing.way {
            Way::Whole => std::iter::once(root.clone()).collect(),
            Way::OnlyOpen => self.tree.in_view().collect(),
        };
        if hearing.starting.is_some() || open == hearing.open {
            return;
        }
        // Read before anybody listened: once more, when somebody does.
        let new: Vec<PathBuf> = match hearing.way {
            Way::Whole => self.tree.in_view().collect(),
            Way::OnlyOpen => open.difference(&hearing.open).cloned().collect(),
        };
        hearing.open.clone_from(&open);
        let (way, read, tell) = (hearing.way, hearing.read.clone(), hearing.tell.clone());
        let watchers = self.platform.watchers().clone();
        let started = cx.background_executor().spawn(async move {
            let real = open.iter().filter_map(|it| read.add(it)).collect();
            Follower::start(way, &root, real, read, &watchers, tell)
        });
        hearing.starting = Some(cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |this, cx| this.followed(started, &new, cx));
        }));
    }

    fn followed(
        &mut self,
        started: Result<Follower, String>,
        new: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        let Some(hearing) = &mut self.hearing else { return };
        hearing.starting = None;
        match started {
            Ok(follower) => {
                let before = hearing.follower.replace(follower);
                cx.background_executor().spawn(async move { drop(before) }).detach();
                for folder in new {
                    self.tree.changed(folder);
                }
            }
            // A folder that isn't there says so itself.
            Err(why) => {
                self.deaf = Some(why);
                cx.notify();
            }
        }
        self.read(cx);
    }

    fn heard(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Changed(folders) => {
                for folder in folders {
                    self.tree.changed(&folder);
                }
                self.read(cx);
            }
            News::Lost(why) => {
                self.deaf = Some(why);
                cx.notify();
            }
        }
    }

    /// The window that this is in, once this is done being changed: what is
    /// asked of it may come back here.
    pub fn ask(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| does(it, window, cx));
        });
    }
}
