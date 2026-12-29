//! The conversations that can be gone on with, as the app knows them: the worktrees they
//! were in, the tabs that have one now, and the one way to go on with one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use gpui::{App, Entity, EntityId, Task, WeakEntity, Window};
use jiff::Timestamp;
use overterm_agents::conversations::{Listed, Running, tabs};
use overterm_agents::start::{Conversation, Had};
use overterm_agents_view::{Lists, Read};
use overterm_field::here;
use overterm_git::program::Git;
use overterm_layout::TabId;
use overterm_platform::{Folder, checkout_of, is_deleted};
use overterm_tasks::removing;
use overterm_terminal::TerminalPane;
use overterm_window::{Workspace, go_to_tab, windows};

use crate::agents::Agents;
use crate::editing::Editing;
use crate::panes::{Panes, Running as Runs};
use crate::tasks::{Began, opens, say_of};

/// One that was asked to go on: its agent may not be seen in its tab yet.
enum Goes {
    /// What there is of it is read first.
    Asked,
    In(TabId, WeakEntity<TerminalPane>, Instant),
}

/// How long an agent that was typed is waited for.
const APPEARS: Duration = Duration::from_secs(2);

/// For how long one that was typed is taken to be what runs in its tab.
const NEW: Duration = Duration::from_secs(60);

pub struct Earlier {
    editing: Editing,
    going: Rc<RefCell<HashMap<String, Goes>>>,
}

impl Earlier {
    pub fn new(editing: Editing) -> Self {
        Self { editing, going: Rc::default() }
    }

    /// The agents of every window's tabs, those of tabs closed a moment ago too, and the
    /// conversation of each. Read as it is called, on a thread that may wait.
    fn running(&self, cx: &App) -> impl Fn() -> Vec<Running<TabId>> + Send + use<> {
        let mut of: HashMap<EntityId, TabId> = HashMap::new();
        for window in windows(cx) {
            let Ok(it) = window.read(cx) else { continue };
            of.extend(it.terminals().map(|(tab, pane)| (pane.entity_id(), tab)));
        }
        let look = having(&self.editing.panes, &self.editing.agents, cx);
        move || {
            let all = look().into_iter().filter_map(|(pane, it, had)| {
                let tab = *of.get(&pane)?;
                let conversation = match had {
                    Had::Named(name) => Some(name),
                    // It has written none: none of those that are there is its own.
                    Had::Nothing => return None,
                    Had::Unknown => None,
                };
                let since = i64::try_from(it.started).ok();
                Some(Running {
                    tab,
                    agent: it.agent,
                    folder: it.folder.to_string_lossy().into_owned(),
                    conversation,
                    since: since.and_then(|it| Timestamp::from_microsecond(it).ok()),
                })
            });
            all.collect()
        }
    }
}

/// The agents of every terminal, and which conversation each has. Read as it is called, on a
/// thread that may wait.
pub fn having(
    panes: &Entity<Panes>,
    agents: &Entity<Agents>,
    cx: &App,
) -> impl Fn() -> Vec<(EntityId, Runs, Had)> + Send + use<> {
    let look = panes.read(cx).agents(cx);
    let conversations = agents.read(cx).conversations();
    move || {
        let running = look();
        let had = conversations(running.clone()).into_iter().map(|it| it.1);
        let all = running.into_iter().zip(had);
        all.filter_map(|((pane, it), had)| Some((pane, it?, had?.1))).collect()
    }
}

/// Whether what runs in `folder` was begun isolated: then it goes on so too.
pub fn is_isolated(began: &Began, folder: &Path) -> bool {
    let isolated = began.isolated();
    // Most often there is none, and no disk is asked.
    if isolated.is_empty() {
        return false;
    }
    let real = |it: &Path| it.canonicalize().unwrap_or_else(|_| it.to_owned());
    let folder = real(folder);
    isolated.iter().any(|it| folder.starts_with(real(it)))
}

/// The repository's worktrees, its own checkout first; else the folder alone. And what they
/// are called together.
fn places(git: Option<&Git>, folder: &Path, home: &Path) -> (String, Vec<PathBuf>) {
    let top = checkout_of(folder, Some(home));
    let worktrees = git.and_then(|git| removing::worktrees(git, &top).ok()).unwrap_or_default();
    let all = worktrees.iter().filter(|it| !it.bare).map(removing::path_of);
    let mut all: Vec<PathBuf> = all.collect();
    if all.is_empty() {
        all.push(top);
    }
    let name = all[0].file_name().map(|it| it.to_string_lossy().into_owned());
    (name.unwrap_or_else(|| all[0].display().to_string()), all)
}

impl Lists for Earlier {
    fn is_on(&self, cx: &App) -> bool {
        self.editing.settings.read(cx).is_on("general.sessions")
    }

    fn read(
        &self,
        folder: PathBuf,
        most: usize,
        stop: Arc<AtomicBool>,
        cx: &mut App,
    ) -> Task<Read> {
        let launch = &self.editing.launch;
        let git = Git::new(&launch.processes, &launch.platform.environment());
        let home = launch.platform.folders().path(Folder::Home).to_owned();
        let (reader, running) = (self.editing.earlier.clone(), self.running(cx));
        cx.background_executor().spawn(async move {
            let (name, places) = places(git.as_ref(), &folder, &home);
            let folders: Vec<String> =
                places.iter().map(|it| it.to_string_lossy().into_owned()).collect();
            let listing = reader.list(&folders, most, &stop);
            let tabs = tabs(&listing.conversations, &running());
            Read { name, places, listing, tabs }
        })
    }

    fn goes_on(&self, it: Listed, in_new_tab: bool, window: &mut Window, cx: &mut App) {
        let agents = self.editing.agents.clone();
        let is_to_come = |it: &Entity<TerminalPane>| !agents.read(cx).is_started(it);
        match self.going.borrow().get(&it.id) {
            // Pressed twice.
            Some(Goes::Asked) => return,
            // Two of them would write to one log.
            Some(Goes::In(tab, pane, _)) if pane.upgrade().is_some_and(|it| is_to_come(&it)) => {
                let tab = *tab;
                return cx.defer(move |cx| go_to_tab(tab, cx));
            }
            _ => {}
        }
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let went = self.going.borrow_mut().insert(it.id.clone(), Goes::Asked);
        // It was typed, and the shell may not have started it yet: it is given a moment to
        // be seen. What runs in its tab until then is taken for it, though nobody can tell
        // an agent by it: that of a script is its shell.
        let new = went.filter(|it| matches!(it, Goes::In(_, _, at) if at.elapsed() < NEW));
        let typed = match &new {
            Some(Goes::In(tab, pane, _)) if !in_new_tab => {
                pane.upgrade().map(|it| (*tab, it.read(cx).runs_something()))
            }
            _ => None,
        };
        let patience = if typed.is_some() { APPEARS } else { Duration::ZERO };
        let (running, going) = (self.running(cx), self.going.clone());
        let began = self.editing.began.clone();
        let one = it.clone();
        let read = cx.background_executor().spawn(async move {
            let begun = Instant::now();
            let tab = loop {
                let tab = tabs(std::slice::from_ref(&one), &running()).pop().flatten();
                let in_its_tab = || typed.as_ref().filter(|it| it.1()).map(|it| it.0);
                let tab = tab.or_else(in_its_tab);
                if tab.is_some() || begun.elapsed() >= patience {
                    break tab;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            let folder = PathBuf::from(&one.folder);
            let is_isolated = is_isolated(&began, &folder);
            (tab, folder.is_dir(), is_deleted(&folder), is_isolated)
        });
        workspace.update(cx, |_, cx| {
            cx.spawn_in(window, async move |this, cx| {
                let (tab, is_there, is_deleted, is_isolated) = read.await;
                if let Some(tab) = tab.filter(|_| !in_new_tab) {
                    // It stays new: the next press may be a moment later.
                    match new {
                        Some(new) => going.borrow_mut().insert(it.id, new),
                        None => going.borrow_mut().remove(&it.id),
                    };
                    let _ = cx.update(|_, cx| cx.defer(move |cx| go_to_tab(tab, cx)));
                    return;
                }
                let went = here::update(&this, cx, |workspace, window, cx| {
                    if !is_there {
                        let why = match is_deleted {
                            true => format!(
                                "{} is gone, and {} finds a conversation only in the folder it \
                                 was started in.",
                                it.folder,
                                it.agent.name()
                            ),
                            false => format!(
                                "{} can’t be reached: its disk may not be connected.",
                                it.folder
                            ),
                        };
                        say_of("Sessions", workspace, why, window, cx);
                        return None;
                    }
                    let pane = opens(Path::new(&it.folder), None, workspace, window, cx)?;
                    let tab = workspace.pane_of(&pane).and_then(|it| workspace.tabs().of_pane(it));
                    let tab = tab.map(|it| it.id)?;
                    let named = Conversation::Named(it.id.clone());
                    agents.update(cx, |agents, cx| {
                        agents.start(&pane, it.agent, named, is_isolated, cx);
                    });
                    Some((tab, pane.downgrade()))
                });
                let mut going = going.borrow_mut();
                match went.flatten() {
                    Some((tab, pane)) => going.insert(it.id, Goes::In(tab, pane, Instant::now())),
                    None => going.remove(&it.id),
                };
            })
            .detach();
        });
    }
}
