//! The sidebar's panel while it is on screen: whose roots it shows, which of them is open,
//! and that it goes on being true.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyView, App, ClickEvent, Context, Entity, FocusHandle, Pixels, Point, ScrollHandle,
    SharedString, Subscription, Task, WeakEntity, Window, prelude::*,
};
use overterm_platform::watch::{Change, Following, Reach, Watchers};
use overterm_platform::{Platform, checkout_of};
use overterm_terraform_run::{Scope, is_backends};
use overterm_window::{About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, Workspace};

use crate::jobs::{Job, Wanted};
use crate::known::Terraform;
use crate::plan::{PLAN, PlanView, Plans, Want};
use crate::reading::{Opened, Overview, is_ours};

pub static ROOTS: About = About {
    id: "terraform",
    name: "Terraform",
    icon: Icon::TERRAFORM,
    key: Some(("cmd-alt-e", "ctrl-alt-e")),
    stands: Stands::Beside,
};

/// Changes that come together are one.
const TOGETHER: Duration = Duration::from_millis(300);
/// Between two readings of a checkout that goes on changing, so many times as long as one
/// takes, and never longer than that.
const REST: u32 = 5;
const MOST_REST: Duration = Duration::from_secs(10);

/// So many test files are in the menu.
const FILES: usize = 40;

/// Puts a line in a new terminal in that folder, for the person to run.
pub type TypeIn = Rc<dyn Fn(&mut Workspace, PathBuf, String, &mut Window, &mut Context<Workspace>)>;

/// The panel as a window has it.
pub struct Roots(pub(crate) Entity<RootsPanel>);

impl Roots {
    /// `plans` is the window's place for them.
    pub fn new(
        app: &Entity<Terraform>,
        plans: &Plans,
        platform: &Platform,
        type_in: TypeIn,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let window = cx.weak_entity();
        let (app, plans) = (app.clone(), plans.0.clone());
        let watchers = platform.watchers().clone();
        Self(cx.new(|cx| RootsPanel::new(app, plans, watchers, type_in, window, cx)))
    }
}

impl Panel for Roots {
    fn about(&self) -> &'static About {
        &ROOTS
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

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

/// What the panel has to show.
pub(crate) enum Seen {
    /// It was never read.
    Nothing,
    NoCheckout,
    NotListed,
    Is(Arc<Overview>),
}

/// Lists that a person folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Fold {
    Modules,
    Terragrunt,
    Examples,
}

pub(crate) struct RootsPanel {
    pub app: Entity<Terraform>,
    plans: Entity<PlanView>,
    watchers: Watchers,
    pub type_in: TypeIn,
    window: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    is_shown: bool,
    front: Front,
    top: Option<PathBuf>,
    pub seen: Seen,
    /// The root whose card is open.
    pub open: Option<String>,
    pub card: Option<Arc<Opened>>,
    /// The files with values or with the backend's settings that the person has chosen, by
    /// checkout and root.
    chosen: HashMap<(PathBuf, String), Vec<String>>,
    /// Examples are folded from the start, the others open.
    pub turned: Vec<Fold>,
    placing: Option<Task<()>>,
    reading: Option<Task<()>>,
    opening: Option<Task<()>>,
    /// Something changed while it was read.
    is_due: bool,
    following: Option<Task<()>>,
    /// Why changes aren't heard of.
    pub deaf: Option<SharedString>,
    _knowing: Subscription,
    #[cfg(test)]
    pub reads: usize,
}

impl RootsPanel {
    fn new(
        app: Entity<Terraform>,
        plans: Entity<PlanView>,
        watchers: Watchers,
        type_in: TypeIn,
        window: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Other marks say something else of each root.
        let knowing = cx.observe(&app, |this, _, cx| {
            this.read(cx);
            cx.notify();
        });
        Self {
            app,
            plans,
            watchers,
            type_in,
            window,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            is_shown: false,
            front: Front::default(),
            top: None,
            seen: Seen::Nothing,
            open: None,
            card: None,
            chosen: HashMap::new(),
            turned: Vec::new(),
            placing: None,
            reading: None,
            opening: None,
            is_due: false,
            following: None,
            deaf: None,
            _knowing: knowing,
            #[cfg(test)]
            reads: 0,
        }
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            self.place(cx);
        } else {
            (self.placing, self.reading, self.opening) = (None, None, None);
            (self.following, self.is_due) = (None, false);
        }
    }

    fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        let is_other = self.front != *front;
        self.front = front.clone();
        if self.is_shown && is_other {
            self.place(cx);
        }
    }

    /// Finds the checkout of the tab in front, and shows it.
    fn place(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = self.front.directory.clone() else {
            self.placing = None;
            return self.set_top(None, cx);
        };
        let home = self.app.read(cx).shared.home.clone();
        let found = cx.background_executor().spawn(async move {
            let top = checkout_of(&directory, Some(&home));
            // A folder in no checkout is no place to look for roots: it may be a whole disk.
            top.join(".git").symlink_metadata().is_ok().then_some(top)
        });
        self.placing = Some(cx.spawn(async move |this, cx| {
            let top = found.await;
            let _ = this.update(cx, |this, cx| this.set_top(top, cx));
        }));
    }

    fn set_top(&mut self, top: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.top != top {
            self.top = top;
            (self.open, self.card, self.deaf) = (None, None, None);
            (self.reading, self.opening, self.following) = (None, None, None);
            self.seen = Seen::Nothing;
        }
        if self.top.is_none() {
            self.seen = Seen::NoCheckout;
            return cx.notify();
        }
        self.follow(cx);
        self.read(cx);
        cx.notify();
    }

    // Reading.

    /// All of it anew.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        let Some(top) = self.top.clone().filter(|_| self.is_shown) else { return };
        if !self.app.read(cx).is_on {
            (self.reading, self.opening) = (None, None);
            return;
        }
        if self.reading.is_some() {
            self.is_due = true;
            return;
        }
        #[cfg(test)]
        {
            self.reads += 1;
        }
        self.is_due = false;
        let shared = self.app.read(cx).shared.clone();
        let from = cx.background_executor().now();
        let read = cx.background_executor().spawn(async move { Overview::read(&shared, &top) });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let took = cx.background_executor().now() - from;
            if this.update(cx, |this, cx| this.take(read, cx)).is_err() {
                return;
            }
            cx.background_executor().timer((took * REST).min(MOST_REST)).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.is_due {
                    this.read(cx);
                }
            });
        }));
    }

    fn take(&mut self, read: Option<Overview>, cx: &mut Context<Self>) {
        self.seen = read.map_or(Seen::NotListed, |it| Seen::Is(Arc::new(it)));
        let Seen::Is(overview) = &self.seen else { return cx.notify() };
        let is_there = |path: &String| overview.list.roots().any(|row| row.path == *path);
        self.open = self.open.take().filter(is_there).or_else(|| self.usual(overview));
        self.read_card(cx);
        cx.notify();
    }

    /// The root the person is in, or the only one.
    fn usual(&self, overview: &Overview) -> Option<String> {
        let front = self.front.file.as_ref().or(self.front.directory.as_ref());
        let inside = front.and_then(|it| overview.root_of(it));
        let mut roots = overview.list.roots();
        let only = roots.next().filter(|_| roots.next().is_none());
        inside.or_else(|| only.map(|it| it.path.clone()))
    }

    fn read_card(&mut self, cx: &mut Context<Self>) {
        let (Seen::Is(overview), Some(path)) = (&self.seen, self.open.clone()) else {
            (self.card, self.opening) = (None, None);
            return;
        };
        // What stands there is of the same root, or goes.
        self.card.take_if(|it| it.path != path);
        let (overview, files) = (overview.clone(), self.files(&path));
        let shared = self.app.read(cx).shared.clone();
        let opened = cx.background_executor();
        let opened = opened.spawn(async move { overview.open(&shared, &path, &files).await });
        self.opening = Some(cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| {
                (this.opening, this.card) = (None, opened.map(Arc::new));
                cx.notify();
            });
        }));
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    // Hearing of changes.

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(top) = self.top.clone().filter(|_| self.following.is_none()) else { return };
        let (tell, mut told) = mpsc::unbounded();
        let watchers = self.watchers.clone();
        let started = cx.background_executor().spawn(async move { hear(&watchers, &top, tell) });
        self.following = Some(cx.spawn(async move |this, cx| {
            // Held while they are heard.
            let _following = match started.await {
                Ok(following) => following,
                Err(why) => {
                    let _ = this.update(cx, |this, cx| {
                        this.deaf = Some(why.into());
                        cx.notify();
                    });
                    return;
                }
            };
            while told.next().await.is_some() {
                cx.background_executor().timer(TOGETHER).await;
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.read(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    #[cfg(test)]
    pub fn is_following(&self) -> bool {
        self.following.is_some()
    }

    // What the person does.

    pub fn press(&mut self, path: &str, cx: &mut Context<Self>) {
        self.open = (self.open.as_deref() != Some(path)).then(|| path.to_owned());
        self.read_card(cx);
        cx.notify();
    }

    pub fn is_folded(&self, fold: Fold) -> bool {
        (fold == Fold::Examples) != self.turned.contains(&fold)
    }

    pub fn fold(&mut self, fold: Fold, cx: &mut Context<Self>) {
        match self.turned.iter().position(|it| *it == fold) {
            Some(at) => _ = self.turned.swap_remove(at),
            None => self.turned.push(fold),
        }
        cx.notify();
    }

    /// Those with values.
    fn files(&self, path: &str) -> Vec<String> {
        self.chosen(path, |it| !is_backends(it))
    }

    fn chosen(&self, path: &str, is_one: impl Fn(&str) -> bool) -> Vec<String> {
        let key = self.top.clone().map(|top| (top, path.to_owned()));
        let chosen = key.and_then(|key| self.chosen.get(&key));
        chosen.into_iter().flatten().filter(|it| is_one(it)).cloned().collect()
    }

    /// Takes a file with values for this root's runs, or no longer, or one with settings for
    /// its inits.
    pub fn choose(&mut self, path: &str, file: &str, cx: &mut Context<Self>) {
        let Some(top) = self.top.clone() else { return };
        let files = self.chosen.entry((top, path.to_owned())).or_default();
        match files.iter().position(|it| it == file) {
            Some(at) => _ = files.remove(at),
            None => files.push(file.to_owned()),
        }
        self.read_card(cx);
    }

    /// Why nothing is planned in the root that is open.
    pub fn cannot(&self) -> Option<SharedString> {
        let Some(card) = &self.card else { return Some("It isn’t read yet".into()) };
        card.cannot.clone().map(Into::into)
    }

    pub fn plan(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let (Seen::Is(overview), Some(card)) = (&self.seen, &self.card) else { return };
        if self.cannot().is_some() {
            return;
        }
        let (path, files) = (card.path.clone(), self.files(&card.path));
        let want = Want { overview: overview.clone(), path, scope, files };
        self.plans.update(cx, |it, cx| it.start(want, false, window, cx));
        self.ask(window, cx, |it, window, cx| it.show_aside(PLAN.id, window, cx));
    }

    /// Runs that in the root that is open, and shows it where its plans are.
    pub fn run(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let (Seen::Is(overview), Some(card)) = (&self.seen, &self.card) else { return };
        if self.cannot().is_some() {
            return;
        }
        let wanted = Wanted {
            overview: overview.clone(),
            path: card.path.clone(),
            files: self.files(&card.path),
            settings: self.chosen(&card.path, is_backends),
            job,
        };
        self.plans.update(cx, |it, cx| it.run(wanted, None, window, cx));
        self.ask(window, cx, |it, window, cx| it.show_aside(PLAN.id, window, cx));
    }

    /// What it is called in a terminal.
    fn command(&self) -> &'static str {
        let is_tofu = self.card.as_ref().is_some_and(|it| it.root.tofu.is_some());
        if is_tofu { "tofu" } else { "terraform" }
    }

    fn typed(&self, label: &'static str, folder: &Path, line: String, cx: &Context<Self>) -> Entry {
        let (this, folder) = (cx.weak_entity(), folder.to_owned());
        let detail = (!line.is_empty()).then(|| "in a terminal".into());
        let item = MenuItem::new(label, move |window, cx| {
            let (folder, line) = (folder.clone(), line.clone());
            let _ = this.update(cx, |this, cx| {
                let type_in = this.type_in.clone();
                this.ask(window, cx, move |it, window, cx| type_in(it, folder, line, window, cx));
            });
        });
        Entry::Item(item.detail(detail))
    }

    /// What else can be done with the root that is open.
    pub fn more(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Seen::Is(overview), Some(card)) = (&self.seen, self.card.clone()) else { return };
        let folder = overview.folder(&card.path);
        let may = self.cannot().is_none();
        let command = self.command();
        let planned = |label: &'static str, scope: Scope| {
            let this = cx.weak_entity();
            let item = MenuItem::new(label, move |window, cx| {
                let scope = scope.clone();
                let _ = this.update(cx, |this, cx| this.plan(scope, window, cx));
            });
            Entry::Item(item.enabled(may))
        };
        let typed = |label, line: &str| {
            let line = if line.is_empty() { String::new() } else { format!("{command} {line}") };
            self.typed(label, &folder, line, cx)
        };
        let runs = |label: String, job: Job| {
            let this = cx.weak_entity();
            MenuItem::new(label, move |window, cx| {
                let job = job.clone();
                let _ = this.update(cx, |this, cx| this.run(job, window, cx));
            })
            .enabled(may)
        };
        let tests = match &card.tests[..] {
            [] => runs("Test".into(), Job::Test(None)).enabled(false).detail(Some("none".into())),
            [_] => runs("Test".into(), Job::Test(None)),
            files => {
                let one = |it: &String| Entry::Item(runs(it.clone(), Job::Test(Some(it.clone()))));
                let all = Entry::Item(runs("All".into(), Job::Test(None)));
                let more = files.iter().take(FILES).map(one);
                MenuItem::open("Test", [all, Entry::Line].into_iter().chain(more).collect())
            }
        };
        let mut entries = vec![
            planned("Check Drift", Scope::Drift),
            planned("Plan Destroy…", Scope::Destroy),
            Entry::Line,
            Entry::Item(runs("Init…".into(), Job::Init)),
            Entry::Item(runs("Validate".into(), Job::Validate)),
            Entry::Item(tests),
            typed("State", "state list"),
            typed("Terminal", ""),
        ];
        // Each below what takes them, the last first.
        let choices =
            [(4, "Init With Settings", &card.backends), (2, "Plan With Values", &card.values)];
        for (at, label, files) in choices {
            if files.is_empty() {
                continue;
            }
            let chosen = self.chosen(&card.path, |_| true);
            let one = |file: &String| {
                let (this, path, name) = (cx.weak_entity(), card.path.clone(), file.clone());
                let item = MenuItem::new(file.clone(), move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.choose(&path, &name, cx));
                });
                Entry::Item(item.checked(chosen.contains(file)))
            };
            let files = files.iter().map(one).collect();
            entries.insert(at, Entry::Item(MenuItem::open(label, files)));
        }
        self.open_menu(entries, event.position(), window, cx);
    }

    /// The workspaces that are known here. Another one is selected in a terminal, whose line
    /// the person runs: every run after it goes there.
    pub fn workspaces(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Seen::Is(overview), Some(card)) = (&self.seen, self.card.clone()) else { return };
        let folder = overview.folder(&card.path);
        let command = self.command();
        let entries = card.card.workspaces.iter().map(|name| {
            let is_selected = card.card.workspace.as_ref() == Some(name);
            let line = format!("{command} workspace select {name}");
            let (this, folder) = (cx.weak_entity(), folder.clone());
            let item = MenuItem::new(name.clone(), move |window, cx| {
                let (folder, line) = (folder.clone(), line.clone());
                let _ = this.update(cx, |this, cx| {
                    let type_in = this.type_in.clone();
                    this.ask(window, cx, move |it, window, cx| {
                        type_in(it, folder, line, window, cx);
                    });
                });
            });
            Entry::Item(item.checked(is_selected).enabled(!is_selected && is_plain(name)))
        });
        let entries = entries.collect();
        self.open_menu(entries, event.position(), window, cx);
    }

    /// Terragrunt's folders are its own to run.
    pub fn unit(
        &mut self,
        path: &str,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Seen::Is(overview) = &self.seen else { return };
        let entry = self.typed("Terminal in This Unit", &overview.folder(path), String::new(), cx);
        self.open_menu(vec![entry], event.position(), window, cx);
    }

    fn open_menu(
        &self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }

    /// The window that this is in, once this is done being changed.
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

/// A name that every shell takes as it is, and no program for an option.
fn is_plain(name: &str) -> bool {
    let is_plain = |it: char| it.is_ascii_alphanumeric() || "._-".contains(it);
    !name.starts_with('-') && !name.is_empty() && name.chars().all(is_plain)
}

/// Follows the checkout until what comes back is dropped. Linux watches folder by folder:
/// there only its top is followed, and what is deeper is read again when the tab in front is
/// another, or as the person asks.
fn hear(
    watchers: &Watchers,
    top: &Path,
    tell: mpsc::UnboundedSender<()>,
) -> Result<Following, String> {
    let reach = if cfg!(target_os = "linux") { Reach::Itself } else { Reach::All };
    let hear = move |changes: &[Change]| {
        if changes.iter().any(is_ours) {
            let _ = tell.unbounded_send(());
        }
    };
    watchers.follow(top, reach, hear).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::is_plain;

    #[test]
    fn only_a_name_no_shell_reads_is_typed() {
        assert!(["default", "eu-west_1", "a.b"].into_iter().all(is_plain));
        assert!(!["", "-force", "a b", "$(id)", "a;b", "ä"].into_iter().any(is_plain));
    }
}
