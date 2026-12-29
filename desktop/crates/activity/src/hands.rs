//! What processes are changed with, one for the app: the core's one way to
//! send a signal, and what the app alone knows of its panes.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Context, Entity, EntityId, Task, Window, WindowHandle};
use overterm_activity::context;
use overterm_activity::ports::{Container, PortOwner};
use overterm_activity::process::{Id, Os};
use overterm_activity::question::Questions;
use overterm_activity::signal::{Aim, Signal};
use overterm_activity::signals::Signals;
use overterm_activity::snapshot::Snapshot;
use overterm_activity::subject::Known;
use overterm_layout::{PaneId, TabId};
use overterm_terminal::TerminalPane;
use overterm_window::{Workspace, windows};

/// What the page needs of the app to change something.
pub trait Hands: 'static {
    fn signals(&self, cx: &App) -> Arc<Signals>;

    /// The name that a terminal's programs carry.
    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>>;

    /// A line typed into a new tab, in the person's own folder. `is_run`: with a
    /// Return after it; else that is the person's.
    fn type_in_new_tab(
        &self,
        line: String,
        is_run: bool,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );

    /// Stops the port forward of Overterm's own whose process that is, and doesn't start it
    /// again. Whether there is one.
    fn stop_forward(&self, pid: u32, cx: &mut App) -> bool;

    /// The containers that run on this computer's own engine, while
    /// [`follow_containers`](Self::follow_containers) asks for them.
    fn containers(&self, cx: &App) -> Vec<Container>;

    /// That page shows, and its containers with what they use. The engine is asked
    /// nothing for a page that doesn't.
    fn follow_containers(&self, page: EntityId, is_shown: bool, reads_use: bool, cx: &mut App);

    /// Why that container isn't stopped from here, or what the question says of where
    /// it runs, for an engine that is said to be production.
    fn may_stop_container(&self, name: &str, cx: &App) -> Result<Option<String>, String>;

    /// Stops it as its own page does; an error says why it wasn't.
    fn stop_container(&self, name: &str, cx: &mut App) -> Task<Result<(), String>>;

    /// Closes the database connection whose ssh that process is.
    fn disconnect(&self, pid: u32, cx: &mut App) -> Result<(), String>;

    /// The page that a port's owner is on, for one that has a page: nothing is changed.
    fn show_owner(&self, owner: &PortOwner, window: &mut Window, cx: &mut App);

    /// Opens a port's address where the person has such links open: beside its tab, or
    /// beside what is in front for one that is in none, else in the default browser.
    fn open(&self, url: &str, tab: Option<context::TabId>, cx: &mut App);

    /// Whether there is an API client to write a request in.
    fn has_requests(&self, cx: &App) -> bool;

    /// A new request to that address, in the checkout of that tab, else of the one in
    /// front.
    fn request(&self, url: &str, tab: Option<context::TabId>, cx: &mut App);

    /// How much room the home's disk has, as it was read last. Nothing is read for this,
    /// and there is none while Disk is off.
    fn room(&self, cx: &App) -> Option<Room>;

    /// The ports that New Task reserved for its worktrees, in one line. `None` of none.
    fn reserved_ports(&self, cx: &App) -> Option<String>;

    /// The page of what takes space.
    fn show_disk(&self, window: &mut Window, cx: &mut App);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// `40 GB of 994 GB`.
    pub said: String,
    /// It is under the person's line.
    pub is_low: bool,
}

/// A pane of any window's.
pub(crate) struct Place {
    pub window: WindowHandle<Workspace>,
    pub tab: TabId,
    pub pane: PaneId,
    pub terminal: Entity<TerminalPane>,
    /// There are others in its tab.
    pub is_split: bool,
}

/// The pane whose programs carry that tag. Not from inside a window's own work:
/// that window can't be read then.
pub(crate) fn place_of(tag: &str, hands: &Rc<dyn Hands>, cx: &App) -> Option<Place> {
    windows(cx).into_iter().find_map(|window| {
        let it = window.read(cx).ok()?;
        let has = |terminal: &Entity<TerminalPane>| hands.tag(terminal, cx).as_deref() == Some(tag);
        let (tab, terminal) = it.terminals().find(|(_, terminal)| has(terminal))?;
        let pane = it.pane_of(terminal)?;
        let is_split = it.tabs().of_pane(pane).is_some_and(overterm_layout::Tab::is_split);
        Some(Place { window, tab, pane, terminal: terminal.clone(), is_split })
    })
}

impl crate::Reads {
    /// Who stopped what, which the system doesn't tell.
    pub(crate) fn known(&self, cx: &App) -> Known {
        let held = &self.holding.read(cx).held;
        Known {
            stopped: held.stopped(),
            backgrounded: held.background(),
            suspended: self.readings.read(cx).sampler().context().stopped.clone(),
        }
    }

    pub(crate) fn observe(&self, snapshot: &Snapshot, cx: &mut App) {
        self.holding.update(cx, |it, cx| it.reads(snapshot, cx));
    }

    /// Lets those of them go on that are stopped from the page, and says which
    /// couldn't be: with its number, its name and why.
    pub(crate) fn let_go(
        &self,
        ids: &HashSet<Id>,
        cx: &mut App,
    ) -> Task<Vec<(u32, String, String)>> {
        let mut members = self.holding.read(cx).members();
        members.retain(|it| ids.contains(&it.0.id));
        let signals = self.hands.signals(cx);
        let (holding, sampler) = (self.holding.clone(), self.readings.read(cx).sampler().clone());
        cx.spawn(async move |cx| {
            let aims: Vec<Aim> = members.iter().map(|it| it.0.clone()).collect();
            let sent = cx.background_executor().spawn(async move {
                let answers = signals.send_to_each(Signal::Continue, &aims);
                (answers, sampler.latest().map_or(0, |it| it.now.clock))
            });
            let (answers, clock) = sent.await;
            let left =
                holding.update(cx, |it, cx| it.changes(cx, |it| it.held.answered(&answers, clock)));
            let questions = Questions::here(Os::HERE);
            let failed = left.into_iter().filter_map(|(aim, answer)| {
                let pid = aim.id.pid;
                let name = members.iter().find(|it| it.0.id == aim.id)?.1.clone();
                Some((pid, name, questions.answer(&answer, pid)?))
            });
            failed.collect()
        })
    }

    /// The app is gone in a moment, and then nobody lets them go on. Those that
    /// the person was asked about and wants stopped stay so.
    pub fn quits(&self, cx: &mut App) {
        let holding = self.holding.read(cx);
        let members = holding.members().into_iter().map(|it| it.0);
        let members: Vec<Aim> = members.filter(|it| !holding.stays.contains(&it.id)).collect();
        self.hands.signals(cx).send_to_each(Signal::Continue, &members);
        self.holding.update(cx, |it, _| it.quits());
    }
}
