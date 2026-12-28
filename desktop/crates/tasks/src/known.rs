//! What the board and the comparison show: the tasks that are kept, the worktrees of the
//! repository in front, and the tabs of every window. One for a window, read only while one
//! of the two is on screen.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Context, Entity, EntityId, Global, Subscription, Task, WeakEntity, Window};
use overterm_layout::TabId;
use overterm_tasks::board::{Row, Tab, Worktree, rows};
use overterm_tasks::compare::{Changed, Cost};
use overterm_tasks::{Task as Begun, board::Column};
use overterm_window::{Front, Workspace, windows};

/// A worktree may be made in a terminal, and no one says so.
const EVERY: Duration = Duration::from_secs(5);

/// What was read off the disk.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub tasks: Vec<Begun>,
    /// Those of the repository in front that aren't its first checkout.
    pub worktrees: Vec<Worktree>,
    /// That first checkout.
    pub main: Option<Worktree>,
    /// They can't be reached, and nobody says that they were deleted.
    pub away: HashSet<PathBuf>,
    /// The folders that were asked about as they are without links.
    pub real: HashMap<PathBuf, PathBuf>,
    pub note: Option<String>,
}

/// What was read of one of those that are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub changed: Option<Changed>,
    pub cost: Option<Cost>,
    pub uncommitted: Option<usize>,
}

/// What the person asked for. Whoever does it asks first where something goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// To its tab, else a tab in it again, with its agent in its own conversation.
    Open(PathBuf),
    /// A new tab in it, whatever is open: of a folder that has other worktrees below it.
    OpenNew(PathBuf),
    Restore(Box<Begun>),
    Archive(PathBuf),
    Remove(PathBuf),
    CloseTabs(PathBuf),
    Forget(Box<Begun>),
    /// Of those that were begun together, after this question.
    Keep {
        worktree: PathBuf,
        title: String,
        detail: String,
    },
}

/// The app's part: what is on the disk, and what changes something.
pub trait Source: 'static {
    /// `front`: a folder in the repository whose worktrees are meant.
    fn read(&self, front: Option<PathBuf>, folders: Vec<PathBuf>, cx: &mut App) -> Task<Read>;
    fn measure(
        &self,
        tasks: Vec<Begun>,
        costs: bool,
        cx: &mut App,
    ) -> Task<HashMap<PathBuf, Measured>>;
    fn does(
        &self,
        what: Does,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );
}

/// The windows' own, so that who changed a task can tell them.
#[derive(Default)]
struct All(Vec<(EntityId, WeakEntity<Known>)>);

impl Global for All {}

pub struct Known {
    pub(crate) source: Rc<dyn Source>,
    pub(crate) workspace: WeakEntity<Workspace>,
    front: Option<PathBuf>,
    /// None until it was read once.
    pub(crate) read: Option<Read>,
    pub(crate) tabs: Vec<Tab<TabId>>,
    /// Which one the comparison shows, once somebody chose.
    pub(crate) comparison: Option<String>,
    /// The board, the comparison, the agents' cards.
    shown: [bool; 3],
    looking: Option<Task<()>>,
    reading: Option<Task<()>>,
    is_due: bool,
    following: HashMap<EntityId, Subscription>,
    is_told: Rc<Cell<bool>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Viewer {
    Board,
    Comparison,
    Cards,
}

impl Known {
    pub fn new(source: Rc<dyn Source>, cx: &mut Context<Workspace>) -> Entity<Self> {
        use gpui::AppContext as _;
        let (workspace, id) = (cx.weak_entity(), cx.entity_id());
        let known = cx.new(|_| Self {
            source,
            workspace,
            front: None,
            read: None,
            tabs: Vec::new(),
            comparison: None,
            shown: [false; 3],
            looking: None,
            reading: None,
            is_due: false,
            following: HashMap::new(),
            is_told: Rc::default(),
        });
        let all = &mut cx.default_global::<All>().0;
        all.retain(|it| it.1.upgrade().is_some());
        all.push((id, known.downgrade()));
        known
    }

    pub(crate) fn rows(&self) -> Vec<Row<'_, TabId>> {
        self.read.as_ref().map(|it| rows(&it.tasks, &it.worktrees, &self.tabs)).unwrap_or_default()
    }

    /// For a list of the agents, which says what each was begun for: on screen or not.
    pub fn show_cards(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.set_shown(Viewer::Cards, shown, cx);
    }

    /// What was asked of the agent in this tab, where that was a task's.
    pub fn task_of(&self, tab: TabId) -> Option<&str> {
        let folder = &self.tabs.iter().find(|it| it.id == tab)?.folder;
        let tasks = self.read.as_ref()?.tasks.iter().filter(|it| !it.is_archived());
        let around = tasks.filter(|it| folder.starts_with(&it.worktree));
        let task = around.max_by_key(|it| it.worktree.components().count())?;
        Some(task.text.trim()).filter(|it| !it.is_empty())
    }

    /// The tasks whose tab was closed, and which can be gone on with.
    pub fn without_tab(&self) -> usize {
        let rows = self.rows();
        let is_one = |it: &&Row<'_, TabId>| {
            it.tab.is_none() && it.task.is_some() && it.column != Column::Archived
        };
        rows.iter().filter(is_one).count()
    }

    pub(crate) fn is_away(&self, worktree: &Path) -> bool {
        self.read.as_ref().is_some_and(|it| it.away.contains(worktree))
    }

    pub(crate) fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        if self.front != front.directory {
            self.front.clone_from(&front.directory);
            self.reads(cx);
        }
    }

    pub(crate) fn set_shown(&mut self, who: Viewer, shown: bool, cx: &mut Context<Self>) {
        self.shown[who as usize] = shown;
        if self.shown == [false; 3] {
            self.following.clear();
            (self.looking, self.reading, self.is_due) = (None, None, false);
        } else if self.looking.is_none() {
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

    /// Reads the disk again, once for all that asked meanwhile.
    pub(crate) fn reads(&mut self, cx: &mut Context<Self>) {
        if self.shown == [false; 3] {
            return;
        }
        if self.reading.is_some() {
            self.is_due = true;
            return;
        }
        // A window can't be read before it is done with what it does.
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = this.update(cx, |this, cx| {
                this.follow(cx);
                let folders: HashSet<PathBuf> = folders(cx).into_iter().map(|it| it.1).collect();
                let source = this.source.clone();
                source.read(this.front.clone(), folders.into_iter().collect(), cx)
            });
            let Ok(read) = read else { return };
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                (this.read, this.reading) = (Some(read), None);
                this.tell(cx);
                cx.notify();
                if std::mem::take(&mut this.is_due) {
                    this.reads(cx);
                }
            });
        }));
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let all: Vec<_> = windows(cx).into_iter().filter_map(|it| it.entity(cx).ok()).collect();
        self.following.retain(|id, _| all.iter().any(|it| it.entity_id() == *id));
        for it in all {
            let follow = || {
                cx.observe(&it, |this: &mut Self, _, cx| {
                    if this.is_told.replace(true) {
                        return;
                    }
                    let (told, this) = (this.is_told.clone(), cx.weak_entity());
                    cx.defer(move |cx| {
                        told.set(false);
                        let _ = this.update(cx, |this, cx| this.tell(cx));
                    });
                })
            };
            self.following.entry(it.entity_id()).or_insert_with(follow);
        }
    }

    /// The tabs as they are now: nothing is read for that.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let tabs = tabs(self.read.as_ref().map(|it| &it.real), cx);
        if tabs != self.tabs {
            self.tabs = tabs;
            cx.notify();
        }
    }

    /// Has the window that shows this do something, once it is done with the press.
    pub(crate) fn asks(&self, what: Does, window: &mut Window, cx: &mut App) {
        let (source, workspace) = (self.source.clone(), self.workspace.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| source.does(what, it, window, cx));
        });
    }

    /// The comparison that is shown: the one that was chosen, else that of the worktree in
    /// front, else the last one.
    pub(crate) fn compared(&self) -> Option<String> {
        let tasks = &self.read.as_ref()?.tasks;
        let is_there = |id: &String| tasks.iter().any(|it| it.comparison.as_ref() == Some(id));
        if let Some(id) = self.comparison.clone().filter(is_there) {
            return Some(id);
        }
        let front = self.front.as_ref().and_then(|front| {
            let around = tasks.iter().filter(|it| !it.is_archived());
            let around = around.filter(|it| front.starts_with(&it.worktree));
            around.max_by_key(|it| it.worktree.components().count())?.comparison.clone()
        });
        let last = || {
            let some = tasks.iter().filter(|it| it.comparison.is_some());
            some.max_by_key(|it| it.created)?.comparison.clone()
        };
        front.or_else(last)
    }
}

/// Each in its folder as that is without links, where that was asked.
pub(crate) fn tabs(real: Option<&HashMap<PathBuf, PathBuf>>, cx: &App) -> Vec<Tab<TabId>> {
    let one = |(tab, folder): (Tab<TabId>, PathBuf)| {
        let folder = real.and_then(|it| it.get(&folder)).cloned().unwrap_or(folder);
        Tab { folder, ..tab }
    };
    folders(cx).into_iter().map(one).collect()
}

pub(crate) fn folders(cx: &App) -> Vec<(Tab<TabId>, PathBuf)> {
    let all = windows(cx);
    let all = all.iter().filter_map(|it| it.read(cx).ok());
    let tabs = all.flat_map(|it| it.tabs().iter().map(move |tab| (it, tab)));
    let of = |(it, tab): (&Workspace, &overterm_layout::Tab)| {
        let folder = tab.directory.clone()?;
        let mark = it.attention(tab.id).map_or_else(|| tab.activity.mark(), |it| it.mark());
        let is_working = tab.activity.is_working();
        Some((Tab { id: tab.id, folder: folder.clone(), mark, is_working }, folder))
    };
    tabs.filter_map(of).collect()
}

/// A task, or a worktree, isn't what it was: whoever shows them reads them again.
pub fn changed(cx: &mut App) {
    let all: Vec<_> = cx.default_global::<All>().0.iter().map(|it| it.1.clone()).collect();
    for known in all {
        let _ = known.update(cx, |it, cx| it.reads(cx));
    }
}

/// Shows this comparison at the right of the window.
pub fn show_comparison(
    id: String,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let own = cx.entity_id();
    let all = &cx.default_global::<All>().0;
    let Some(known) = all.iter().find(|it| it.0 == own).map(|it| it.1.clone()) else { return };
    let _ = known.update(cx, |it, cx| {
        it.comparison = Some(id);
        cx.notify();
    });
    workspace.show_aside(crate::COMPARISON.id, window, cx);
}

/// `2 tasks · 1 needs you · 1 without a tab`
pub(crate) fn summary(rows: &[Row<'_, TabId>]) -> String {
    let count = |is: &dyn Fn(&Row<'_, TabId>) -> bool| rows.iter().filter(|it| is(it)).count();
    let all = if rows.len() == 1 { "1 task".to_owned() } else { format!("{} tasks", rows.len()) };
    let needs = match count(&|it| it.column == Column::NeedsYou) {
        0 => None,
        1 => Some("1 needs you".to_owned()),
        many => Some(format!("{many} need you")),
    };
    let some = |number: usize, what: &str| (number > 0).then(|| format!("{number} {what}"));
    let closed = count(&|it| it.tab.is_none() && it.column != Column::Archived);
    let archived = count(&|it| it.column == Column::Archived);
    let parts = [Some(all), needs, some(closed, "without a tab"), some(archived, "archived")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}
