//! `task_start`: what the proposals of `overterm-agent-tools` ask of the app, and how one
//! that the person opened gets to New Task.
//!
//! **Whose idea a pane was** is marked at its terminal ([`Agents::marks_proposed`]) before
//! anything runs there, and kept with the session. A tab that was opened in such a task's
//! worktree later is known by the task's record. Either's agent proposes none itself.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use gpui::{App, AsyncApp, Context, Entity, SharedString, WeakEntity, Window};
use overterm_activity::agent::Agent;
use overterm_activity::sampler::Sampler;
use overterm_activity::snapshot::{Demand, Level};
use overterm_agent_tools::task::{Caller, MOVED, Opening, TaskHost};
use overterm_agents::finder;
use overterm_bridge::Feature;
use overterm_git::program::Git;
use overterm_platform::process::{Environment, find_program};
use overterm_settings::visible::displayed_lines;
use overterm_tasks::fields::Location;
use overterm_terminal::{Launch, TerminalPane};
use overterm_terraform_agents::Host as _;
use overterm_window::{Word, WordIs, Workspace, windows};

use super::{Agents, Known, SANDBOX};
use crate::tasks::Began;

/// Opens New Task with one, in its pane's window.
pub type Opens = Rc<dyn Fn(Opening, &mut Workspace, &mut Window, &mut Context<Workspace>)>;

const HELD: &str = "Tasks held — Allow Again";
const HELD_SAYS: &str = "You declined three tasks this pane’s agent proposed, so it can’t propose more until you allow it again.";

/// By then it is known what a pane was started with.
const SOON: Duration = Duration::from_secs(2);

const CLOSED: &str = "Your pane closed before the person opened it: nothing was started.";
const TURNED_OFF: &str =
    "Proposing tasks was turned off in Overterm before the person opened it: nothing was started.";

/// What the person set about it.
#[derive(Clone, PartialEq)]
pub(super) struct Set {
    pub(super) is_on: bool,
    /// New Task's own agent, by its command.
    agent: Option<Agent>,
    location: Location,
}

impl Set {
    pub(super) fn of(word: impl Fn(&str) -> Option<String>, is_on: bool) -> Self {
        let agent = word("agents.newTaskAgent").unwrap_or_default();
        Self {
            is_on,
            agent: Agent::ALL.into_iter().find(|it| it.command() == agent),
            location: Location::named(&word("agents.worktreeLocation").unwrap_or_default()),
        }
    }
}

/// What the person's shell said of where programs are. None until it did.
pub(super) type Said = Arc<Mutex<Option<Environment>>>;

/// What the tool's threads ask.
struct Desk {
    known: Arc<Known>,
    began: Began,
    sampler: Sampler,
    shell: Said,
    opens: UnboundedSender<Opening>,
}

pub(super) fn feature(
    known: &Arc<Known>,
    launch: &Launch,
    (began, sampler): (Began, Sampler),
    shell: Said,
    opens: UnboundedSender<Opening>,
) -> Feature {
    let desk = Desk { known: known.clone(), began, sampler, shell, opens };
    let git = Git::new(&launch.processes, &launch.platform.environment());
    let on = known.clone();
    known.proposals.feature(Arc::new(desk), git, move || on.set().proposing.is_on)
}

pub(super) fn locked<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// By the system's own name of it: a task keeps its folders as they were given.
fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_owned())
}

impl TaskHost for Desk {
    /// Its agent as it runs now, found by the pane's own programs.
    fn caller(&self, pane: &str) -> Option<Caller> {
        let demand = Demand::of(&[Level::Panes(None)]);
        let begun = Instant::now();
        let (id, agent) = loop {
            let read = self.sampler.look_up(&demand, Duration::ZERO, |_| true)?;
            let found = read.pane(pane);
            if let Some(it) = found.and_then(|it| it.agent) {
                break it;
            }
            // The window is read only from when proposals are on, and its shell a moment later.
            if found.is_some_and(|it| it.is_known) || begun.elapsed() > SOON {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let panes = self.known.panes();
        let it = panes.get(pane)?;
        // The scrubbed title, as its card says it; here on one line of an answer.
        let tab = displayed_lines(&it.who.tab).replace('\n', " ");
        Some(Caller { agent, process: (id.pid, id.start), tab, is_isolated: it.is_isolated })
    }

    fn is_an_agents(&self, pane: &str) -> bool {
        let directory = match self.known.panes().get(pane) {
            Some(it) if it.is_proposed => return true,
            Some(it) => it.directory.clone(),
            None => None,
        };
        directory.is_some_and(|it| {
            let (began, real) = (&self.began, real(&it));
            [it, real].iter().any(|it| began.around(it).is_some_and(|it| it.is_an_agents()))
        })
    }

    fn checkout(&self, pane: &str) -> Option<PathBuf> {
        Some(real(&overterm_terraform_agents::Host::checkout(&*self.known, pane)?))
    }

    fn open_tasks(&self, pane: &str, checkout: &Path) -> usize {
        self.began.proposed(pane, checkout)
    }

    fn location(&self) -> Location {
        self.known.set().proposing.location
    }

    fn preferred(&self) -> Option<Agent> {
        self.known.set().proposing.agent
    }

    fn is_found(&self, agent: Agent) -> bool {
        let Some(said) = locked(&self.shell).clone() else { return true };
        let Some(path) = said.get("PATH") else { return true };
        !finder::is_missing(agent, path, &self.known.home, |folder, name| {
            find_program(name, &Environment::empty().with("PATH", folder)).is_some()
        })
    }

    #[cfg(test)]
    fn now(&self) -> Instant {
        Instant::now() + *locked(&self.known.later)
    }

    fn opens(&self, opening: Opening) {
        // Nobody takes it any more where the app ends: it is dropped, and the call hears so.
        let _ = self.opens.unbounded_send(opening);
    }

    fn holds(&self, _: &str, _: bool) {
        self.known.tell();
    }
}

impl Agents {
    /// How New Task is opened, which the app knows once it is all there.
    pub fn opens_tasks_with(&mut self, opens: Opens) {
        self.opens_tasks = Some(opens);
    }

    /// Nothing that an agent's proposal made proposes one.
    pub fn marks_proposed(&mut self, pane: &Entity<TerminalPane>, cx: &mut Context<Self>) {
        let id = pane.entity_id();
        if !self.proposed.insert(id) {
            return;
        }
        if let Some(tag) = self.names.get(&id)
            && let Some(pane) = self.known.panes().get_mut(tag)
        {
            pane.is_proposed = true;
        }
        let gone = cx.observe_release(pane, move |this, _, _| {
            this.proposed.remove(&id);
        });
        gone.detach();
    }

    pub fn is_proposed(&self, pane: &Entity<TerminalPane>) -> bool {
        self.proposed.contains(&pane.entity_id())
    }

    #[cfg(all(test, unix))]
    pub fn skips(&self, time: Duration) {
        *locked(&self.known.later) += time;
    }

    /// Its agent is in its own sandbox, as far as Overterm put it there.
    pub(super) fn is_in_its_sandbox(&self, pane: gpui::EntityId) -> bool {
        self.started.get(&pane).and_then(|it| it.isolated()) == Some(SANDBOX)
    }

    /// Before it calls: a window is looked at only once something in it changed.
    pub(super) fn tells_of_its_sandbox(&self, pane: gpui::EntityId) {
        let is_isolated = self.is_in_its_sandbox(pane);
        if let Some(tag) = self.names.get(&pane)
            && let Some(pane) = self.known.panes().get_mut(tag)
        {
            pane.is_isolated = is_isolated;
        }
    }

    pub(super) fn says_of_proposals(&self, tag: &str) -> Option<Word> {
        self.known.proposals.is_held(tag).then(|| Word {
            word: HELD.into(),
            says: HELD_SAYS.into(),
            is: WordIs::Pressed,
        })
    }

    /// Whether the word that was pressed in a pane's bar is the one that lets its agent
    /// propose again; then it may.
    pub fn allows_again(
        &self,
        pane: &Entity<TerminalPane>,
        word: &SharedString,
        cx: &mut App,
    ) -> bool {
        let Some(tag) = self.names.get(&pane.entity_id()).filter(|_| word == HELD) else {
            return false;
        };
        self.known.proposals.allow_again(tag);
        for window in windows(cx) {
            let this = window;
            cx.defer(move |cx| drop(this.update(cx, |_, _, cx| cx.notify())));
        }
        true
    }

    /// The window and the tab of an opened proposal's pane, or why it isn't opened after
    /// all. What the pane is now is read again: somebody may have waited in between.
    fn place_of(
        &self,
        opening: &Opening,
        cx: &App,
    ) -> Result<(gpui::WindowHandle<Workspace>, overterm_layout::TabId, Opens), &'static str> {
        if !self.known.set().proposing.is_on {
            return Err(TURNED_OFF);
        }
        let is_closing = self.closed.iter().any(|it| **it == *opening.pane);
        let found = windows(cx).into_iter().find_map(|window| {
            let workspace = window.read(cx).ok()?;
            let is_its = |it: &Entity<TerminalPane>| {
                self.names.get(&it.entity_id()).is_some_and(|it| **it == *opening.pane)
            };
            let (tab, _) = workspace.terminals().find(|(_, terminal)| is_its(terminal))?;
            Some((window, tab))
        });
        let (Some((window, tab)), Some(opens)) = (found, self.opens_tasks.clone()) else {
            return Err(CLOSED);
        };
        if is_closing {
            return Err(CLOSED);
        }
        let now = self.known.checkout(&opening.pane).map(|it| real(&it));
        if now.as_deref() != Some(&*opening.place.checkout) {
            return Err(MOVED);
        }
        Ok((window, tab, opens))
    }
}

/// Opens one in its pane's window. Not while the agents are being changed: the sheet asks
/// them which there are.
pub(super) fn opens(this: &WeakEntity<Agents>, opening: Opening, cx: &mut AsyncApp) -> Option<()> {
    let place = this.read_with(cx, |this, cx| this.place_of(&opening, cx)).ok()?;
    match place {
        Err(why) => opening.refuse(why),
        Ok((window, tab, opens)) => cx.update(|cx| {
            overterm_window::go_to_tab(tab, cx);
            // Where the window is gone by now the proposal is dropped, and its call hears so.
            let _ = window.update(cx, |it, window, cx| opens(opening, it, window, cx));
        }),
    }
    Some(())
}
