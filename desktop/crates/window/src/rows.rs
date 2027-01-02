//! What can be gone to or done from one list of everything: each feature says its
//! own here, and nobody reads anything for it before somebody asks
//! ([`Workspace::ask_rows`]). How they are ranked and drawn is that list's.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{App, Context, SharedString, Task, Window};
use overterm_field::edit;
use overterm_layout::{Agent, Mark, PaneId, TabId};

use crate::closing::{window_of, windows};
use crate::commands::command_of;
use crate::keys::{self, AskPanel, ShowPanel};
use crate::pane::Pane;
use crate::wanted::go_to_tab;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    /// What a menu does too.
    Command,
    /// A new task with the fields of a preset.
    Preset,
    Tab,
    /// An agent in one of the panes.
    Agent,
    /// A worktree that was made for something.
    Task,
    /// One that no task has, and the repository's first checkout.
    Checkout,
    /// Something that listens.
    Port,
    /// An object, a context or a kind on the Kubernetes page.
    Cluster,
    /// A saved command, typed and run.
    Snippet,
}

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// One thing to go to or to do.
#[derive(Clone)]
pub struct Row {
    /// The same for the same thing the next time.
    pub id: String,
    pub kind: RowKind,
    pub title: SharedString,
    /// Where it is, or how it stands.
    pub detail: Option<SharedString>,
    /// The key that does it now, as a person reads one.
    pub key: Option<String>,
    run: Run,
}

impl Row {
    pub fn new(
        kind: RowKind,
        id: impl Into<String>,
        title: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let (id, title) = (id.into(), title.into());
        Self { id, kind, title, detail: None, key: None, run: Rc::new(run) }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into()).filter(|it: &SharedString| !it.is_empty());
        self
    }

    /// Does it, once the window is done with what it is at. A command is done to
    /// what has the keyboard: the list gives that back before.
    pub fn run(&self, window: &mut Window, cx: &mut App) {
        let run = self.run.clone();
        window.defer(cx, move |window, cx| run(window, cx));
    }
}

/// What was asked for: what is there at once, and what is still being read, by
/// each that reads something. Dropped, the reading ends.
pub struct Rows {
    pub at_hand: Vec<Row>,
    pub reading: Vec<Task<Vec<Row>>>,
}

impl Workspace {
    /// All there is now, for a list that is about to open: asked before it takes the
    /// keyboard, as what can be done is up to what has that.
    pub fn ask_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> Rows {
        let mut at_hand = self.command_rows(window, cx);
        let all = windows(cx);
        for (at, other) in all.iter().enumerate() {
            let at = (all.len() > 1).then_some(at + 1);
            // This one is at work now, and can't be read by its handle.
            if other.window_id() == window.window_handle().window_id() {
                at_hand.extend(self.tab_rows(at));
            } else if let Ok(it) = other.read(cx) {
                at_hand.extend(it.tab_rows(at));
            }
        }
        let front = self.in_front(cx);
        let mut reading: Vec<_> = self.host.clone().rows(&front, cx).into_iter().collect();
        reading.extend(self.panels.clone().iter().filter_map(|it| it.rows(&front, cx)));
        Rows { at_hand, reading }
    }

    /// The menus' lines that can be chosen now. An edit, hiding and quitting are left to
    /// the menus and their keys, and what is in two of them is here once.
    fn command_rows(&self, window: &Window, cx: &App) -> Vec<Row> {
        let mut said = HashSet::new();
        let mut rows = Vec::new();
        for menu in self.host.commands() {
            self.rows_of(menu, "", &mut said, &mut rows, window, cx);
        }
        rows
    }

    fn rows_of(
        &self,
        menu: gpui::Menu,
        over: &str,
        said: &mut HashSet<String>,
        rows: &mut Vec<Row>,
        window: &Window,
        cx: &App,
    ) {
        let place =
            if over.is_empty() { menu.name.into() } else { format!("{over} ▸ {}", menu.name) };
        for item in menu.items {
            match item {
                gpui::MenuItem::Submenu(menu) => self.rows_of(menu, &place, said, rows, window, cx),
                gpui::MenuItem::Action { name, action, .. } => {
                    let is_left = is_an_edit(&*action) || self.host.leaves_to_menus(&*action);
                    if is_left || !window.is_action_available(&*action, cx) {
                        continue;
                    }
                    if !said.insert(name.trim_end_matches('…').to_lowercase()) {
                        continue;
                    }
                    let (id, key) = (self.id_of(&*action), self.key_on(&*action, cx));
                    let run = move |window: &mut Window, cx: &mut App| {
                        window.dispatch_action(action.boxed_clone(), cx);
                    };
                    let row = Row::new(RowKind::Command, id, name, run).detail(place.clone());
                    rows.push(Row { key, ..row });
                }
                gpui::MenuItem::Separator | gpui::MenuItem::SystemMenu(_) => {}
            }
        }
    }

    /// Its name in the file of a person's keys, where it has one.
    fn id_of(&self, action: &dyn gpui::Action) -> String {
        if let Some(command) = command_of(action) {
            return command.id.to_owned();
        }
        if let Some(AskPanel(id)) = action.as_any().downcast_ref() {
            return (*id).to_owned();
        }
        if let Some(ShowPanel(id)) = action.as_any().downcast_ref()
            && let Some(panel) = self.panels.iter().find(|it| it.about().id == *id)
        {
            return keys::command_of(panel.about());
        }
        action.name().to_owned()
    }

    /// The tabs, and the agents in them. `at`: which window this is, where there are several.
    fn tab_rows(&self, at: Option<usize>) -> Vec<Row> {
        let window = at.map(|it| format!("Window {it}"));
        let mut rows = Vec::new();
        for tab in self.tabs.iter() {
            let id = tab.id;
            let place = tab.directory.as_deref().map(|it| self.tilde(it));
            let branch = self.branch(tab).map(str::to_owned);
            let detail = [place, branch, window.clone()].into_iter().flatten();
            let detail = detail.collect::<Vec<_>>().join(" · ");
            let goes = move |_: &mut Window, cx: &mut App| cx.defer(move |cx| go_to_tab(id, cx));
            let name = format!("tab:{}", id.number());
            rows.push(Row::new(RowKind::Tab, name, tab.title().to_owned(), goes).detail(detail));
            for pane in tab.panes.leaves() {
                let Some(agent) = self.panes.get(&pane).and_then(Pane::agent) else { continue };
                // The mark is the tab's, and its other panes may have an agent too.
                let stands = match tab.activity.mark() {
                    Mark::Waiting if tab.told_by() == pane => "Waiting for you",
                    Mark::Failed if tab.told_by() == pane => "Failed",
                    _ if tab.activity.is_working() => "Working",
                    _ => "",
                };
                let parts = [stands, tab.title(), window.as_deref().unwrap_or_default()];
                let parts = parts.into_iter().filter(|it| !it.is_empty());
                rows.push(agent_row(id, pane, agent, &parts.collect::<Vec<_>>().join(" · ")));
            }
        }
        rows
    }
}

fn agent_row(tab: TabId, pane: PaneId, agent: Agent, detail: &str) -> Row {
    let goes = move |_: &mut Window, cx: &mut App| {
        // It may be in another window than this, which is at work until then.
        cx.defer(move |cx| {
            let Some(window) = window_of(pane, cx) else { return };
            cx.activate(true);
            let _ = window.update(cx, |it, window, cx| {
                window.activate_window();
                it.go_to_pane(pane, window, cx);
            });
        });
    };
    let id = format!("agent:{}:{}", tab.number(), pane.number());
    Row::new(RowKind::Agent, id, agent.name(), goes).detail(detail.to_owned())
}

fn is_an_edit(action: &dyn gpui::Action) -> bool {
    let is = action.as_any();
    is.is::<edit::Undo>()
        || is.is::<edit::Redo>()
        || is.is::<edit::Cut>()
        || is.is::<edit::Copy>()
        || is.is::<edit::Paste>()
        || is.is::<edit::SelectAll>()
}
