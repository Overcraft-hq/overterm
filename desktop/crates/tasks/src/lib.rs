//! New Task: a worktree with a branch of its own, and an agent in it. What it is made of is
//! asked in a sheet over the window, and the worktree is made from there: whatever goes
//! wrong is said where it was asked, with what there is of it by then.
//!
//! The rules are `overterm-tasks`': what a branch may be called, where a worktree goes, in
//! what order it is made. The tab, its setup command and its agent are the app's, which hears
//! that the worktree is there ([`TaskEvent::Made`]).

mod board;
mod comparison;
mod container;
mod contexts;
mod drawing;
mod known;
mod layouts;
mod ports;
mod presets;
mod proposed;
mod rows;
#[cfg(test)]
mod tests;
mod trying;

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    ScrollHandle, Subscription, Task, Window,
};
use overterm_activity::agent::Agent;
use overterm_agents::isolation::NotIsolated;
use overterm_agents::queue::LONGEST;
use overterm_disk::git::Program;
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_git::program::Git;
use overterm_tasks::copy;
use overterm_tasks::fields::{Behind, Location, Note, base_note, branch_note};
use overterm_tasks::making::{self, Branches, Made, NotMade, Step, Wanted};
use overterm_tasks::presets::{Preset, filled};
use overterm_tasks::setup::{Setup, paths};
use overterm_window::ChromeTheme;

pub use board::{BOARD, Board, panels};
pub use comparison::{COMPARISON, Comparison};
pub use container::Containers;
pub use contexts::Contexts;
pub use known::{Does, Known, Measured, Read, Source, changed, show_comparison};
pub use proposed::Origin;

/// Git isn't asked for each letter.
const PAUSE: Duration = Duration::from_millis(200);

/// What the note of a branch says to begin with, where there is one.
pub type Briefs = Rc<dyn Fn(&str, &App) -> Task<Option<String>>>;

/// Reserves the ports of a worktree that is there now, on a thread that may wait. Why it
/// has none, where it was to have some.
pub type Reserves = Arc<dyn Fn(&Made, &Request) -> Option<String> + Send + Sync>;

/// What the sheet begins with.
pub struct Offer {
    /// The [main checkout](making::main_checkout).
    pub repository: PathBuf,
    /// Where the branch begins.
    pub base: String,
    pub location: Location,
    /// The repository's, from the last time.
    pub setup: Setup,
    /// The repository's.
    pub presets: Vec<Preset>,
    /// Whether the dependencies are to be cloned, as the person set it.
    pub clones: bool,
    /// Those there are, and why one can't be isolated on this computer.
    pub agents: Vec<(Agent, Option<NotIsolated>)>,
    pub containers: Containers,
    /// The saved layouts: each one's name, and what it has.
    pub layouts: Vec<(String, String)>,
    /// None: only a shell.
    pub agent: Option<Agent>,
    pub git: Git,
    pub reserves: Reserves,
    /// What finds the dependencies. None: they can't be cloned here.
    pub disk: Option<Program>,
}

/// What was asked for, beside the worktree itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub repository: PathBuf,
    pub base: String,
    pub agent: Option<Agent>,
    /// In the agent's own sandbox. Only where it was offered.
    pub is_isolated: bool,
    /// In a container instead, with this network ([`Network::key`]).
    ///
    /// [`Network::key`]: overterm_agent_container::Network::key
    pub container: Option<String>,
    /// Behind those that the agent has in the settings.
    pub arguments: String,
    /// What the agent is to do. Empty: nothing is sent.
    pub text: String,
    /// With what was typed here, for the next time.
    pub setup: Setup,
    /// The one that the fields came from. The setup is its, then, and not the repository's.
    pub preset: Option<String>,
    /// The Kubernetes context that its terminal goes to. None: the person's current one.
    pub context: Option<String>,
    /// The saved layout that is opened beside its tab, by name.
    pub layout: Option<String>,
    /// Those that were asked for together, to be compared, have the same.
    pub comparison: Option<String>,
    /// The agent's proposal that it comes of, where it is no idea of the person's.
    pub origin: Option<Origin>,
    /// Why its worktree has no ports of its own, where it was to have some.
    pub unported: Option<String>,
}

#[derive(Clone, Debug)]
pub enum TaskEvent {
    /// The worktree is there.
    Made(Box<(Made, Request)>),
    /// The same task's, for several agents, and why there isn't one for each of them.
    Tried(Vec<(Made, Request)>, Option<String>),
    /// Nothing is wanted any more.
    Closed,
    /// The containers' image is to be built, in a terminal that he sees.
    Builds,
    /// To be kept for the repository. [`NewTask::kept`] is told what came of it.
    Keeps(Box<Preset>),
    /// The one of this name isn't wanted any more.
    Forgets(String),
    /// A field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

/// What the sheet is filled with, where it is asked for something: a pull request's branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fill {
    pub branch: String,
    pub base: Option<String>,
    pub text: String,
}

pub struct NewTask {
    offer: Offer,
    theme: ChromeTheme,
    branch: Entity<Field>,
    base: Entity<Field>,
    text: Entity<Field>,
    copy: Entity<Field>,
    command: Entity<Field>,
    arguments: Entity<Field>,
    ports: ports::Fields,
    presets: presets::Presets,
    pinned: contexts::Pinned,
    /// One of those that are offered.
    layout: Option<String>,
    agent: Option<Agent>,
    trying: trying::Trying,
    /// An agent's, that it was opened for.
    proposal: Option<proposed::Proposal>,
    is_isolated: bool,
    contained: container::Contained,
    clones: bool,
    /// The agents whose program the person's shell doesn't find.
    missing: HashSet<Agent>,
    /// None while they are read.
    branches: Option<Branches>,
    lists_branches: bool,
    /// Whether git knows what stands in From. None while that is read.
    resolves: Option<bool>,
    behind: Option<Behind>,
    fetching: Option<Task<()>>,
    /// What came of the last try, or of a fetch.
    error: Option<String>,
    /// While it is made.
    step: Option<Step>,
    is_made: bool,
    scroll: ScrollHandle,
    looking: Task<()>,
    briefs: Option<Briefs>,
    /// What the typed branch's note says.
    brief: Option<String>,
    reading_brief: Task<()>,
    _listening: Vec<Subscription>,
}

impl EventEmitter<TaskEvent> for NewTask {}

impl Focusable for NewTask {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.branch.focus_handle(cx)
    }
}

impl NewTask {
    pub fn new(offer: Offer, theme: ChromeTheme, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: String, text: &str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = Field::new(placeholder, cx).stops();
                field.set_text(text, cx);
                field
            })
        };
        let branch = field("feat/something".into(), "", cx);
        let base = field("HEAD".into(), &offer.base, cx);
        let text = cx.new(|cx| {
            Field::area("Sent when it starts. Shift-Return for a new line", 3, 8, cx).stops()
        });
        let copy = field(".env, config/dev.json".into(), &offer.setup.copy.join(", "), cx);
        let command = field("npm ci".into(), &offer.setup.command, cx);
        let arguments = field("--model opus".into(), "", cx);
        let name = field("Bug fix with Claude".into(), "", cx);
        let (size, variables) = ports::typed(&offer.setup.ports);
        let ports = ports::Fields {
            is_on: offer.setup.ports.is_on,
            size: field("10".into(), &size, cx),
            variables: field("VITE_PORT, API_PORT".into(), &variables, cx),
        };
        let all = [&branch, &base, &text, &copy, &command, &arguments, &name];
        let all = all.into_iter().chain([&ports.size, &ports.variables]);
        let listening = all.map(|it| cx.subscribe(it, Self::hears)).collect();
        let (git, repository) = (offer.git.clone(), offer.repository.clone());
        let read = cx.background_executor().spawn(async move { Branches::read(&git, &repository) });
        cx.spawn(async move |this, cx| {
            let branches = read.await;
            let _ = this.update(cx, |this, cx| {
                this.branches = Some(branches);
                cx.notify();
            });
        })
        .detach();
        let clones = offer.clones && offer.disk.is_some();
        let mut this = Self {
            agent: offer.agent,
            trying: trying::Trying::default(),
            proposal: None,
            is_isolated: false,
            contained: container::Contained::new(&offer.containers),
            clones,
            pinned: contexts::Pinned::default(),
            layout: None,
            presets: presets::Presets::new(offer.presets.clone(), name),
            offer,
            theme,
            branch,
            base,
            text,
            copy,
            command,
            arguments,
            ports,
            missing: HashSet::new(),
            branches: None,
            lists_branches: false,
            resolves: None,
            behind: None,
            fetching: None,
            error: None,
            step: None,
            is_made: false,
            scroll: ScrollHandle::new(),
            looking: Task::ready(()),
            briefs: None,
            brief: None,
            reading_brief: Task::ready(()),
            _listening: listening,
        };
        this.apply(&theme, cx);
        this.look_at_base(Duration::ZERO, cx);
        this.looks_for_docker(cx);
        this
    }

    /// Filled for a pull request: its branch, where that begins when it isn't one of the
    /// repository's yet, and what the agent is told.
    pub fn fill(&mut self, fill: &Fill, cx: &mut Context<Self>) {
        self.branch.update(cx, |it, cx| it.set_text(&fill.branch, cx));
        if let Some(base) = &fill.base {
            self.base.update(cx, |it, cx| it.set_text(base, cx));
            self.look_at_base(Duration::ZERO, cx);
        }
        self.text.update(cx, |it, cx| it.set_text(&fill.text, cx));
        self.look_for_brief(cx);
        cx.notify();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        let first = [&self.branch, &self.base, &self.text, &self.copy, &self.command];
        for field in first.into_iter().chain([
            &self.arguments,
            &self.ports.size,
            &self.ports.variables,
            &self.presets.name,
        ]) {
            field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn repository(&self) -> &std::path::Path {
        &self.offer.repository
    }

    /// The person's shell doesn't find this one's program. It can be chosen all the same.
    pub fn set_missing(&mut self, agent: Agent, cx: &mut Context<Self>) {
        self.missing.insert(agent);
        cx.notify();
    }

    fn hears(&mut self, field: Entity<Field>, event: &FieldEvent, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed => {
                self.error = None;
                self.presets.error = None;
                if field == self.base {
                    self.look_at_base(PAUSE, cx);
                }
                if field == self.branch {
                    self.look_for_brief(cx);
                }
                cx.notify();
            }
            FieldEvent::Entered(_) if field == self.presets.name => self.keep_preset(cx),
            FieldEvent::Escaped if field == self.presets.name => self.names_none(cx),
            FieldEvent::Entered(_) if self.proposal.is_some() => {}
            FieldEvent::Entered(_) => self.create(cx),
            FieldEvent::Escaped => self.close(cx),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                cx.emit(TaskEvent::Said(field, event.clone()));
            }
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        // Git is at work: it would go on, and nobody would hear what came of it.
        if self.step.is_none() && !self.is_made {
            cx.emit(TaskEvent::Closed);
        }
    }

    fn typed(&self, field: &Entity<Field>, cx: &App) -> String {
        field.read(cx).text().trim().to_owned()
    }

    /// What its branch, base and text say now: what a scenario reads of the sheet.
    pub fn filled(&self, cx: &App) -> Fill {
        let base = Some(self.typed(&self.base, cx)).filter(|it| !it.is_empty());
        let (branch, text) = (self.typed(&self.branch, cx), self.typed(&self.text, cx));
        Fill { branch, base, text }
    }

    pub fn set_briefs(&mut self, briefs: Briefs, cx: &mut Context<Self>) {
        self.briefs = Some(briefs);
        self.look_for_brief(cx);
    }

    /// Whether the branch has a note that says what to do.
    fn look_for_brief(&mut self, cx: &mut Context<Self>) {
        self.brief = None;
        let (Some(briefs), branch) = (self.briefs.clone(), self.typed(&self.branch, cx)) else {
            return;
        };
        self.reading_brief = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            if branch.is_empty() {
                return;
            }
            let brief = cx.update(|cx| briefs(&branch, cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.brief = brief;
                cx.notify();
            });
        });
    }

    /// The brief in the text's place, to be edited before it is sent.
    fn take_brief(&mut self, cx: &mut Context<Self>) {
        if let Some(brief) = self.brief.clone() {
            self.text.update(cx, |it, cx| it.set_text(&brief, cx));
            cx.notify();
        }
    }

    /// Whether git knows it, and how far it is behind what it follows.
    fn look_at_base(&mut self, after: Duration, cx: &mut Context<Self>) {
        (self.resolves, self.behind) = (None, None);
        let base = self.typed(&self.base, cx);
        let (git, repository) = (self.offer.git.clone(), self.offer.repository.clone());
        self.looking = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let look = async move {
                let resolves = making::resolves(&git, &repository, &base);
                (resolves, making::behind(&git, &repository, &base))
            };
            let (resolves, behind) = cx.background_executor().spawn(look).await;
            let _ = this.update(cx, |this, cx| {
                (this.resolves, this.behind) = (Some(resolves), behind);
                cx.notify();
            });
        });
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(behind) = self.behind.clone().filter(|_| self.fetching.is_none()) else { return };
        let (git, repository) = (self.offer.git.clone(), self.offer.repository.clone());
        let fetch = async move { making::fetch(&git, &repository, &behind) };
        let fetched = cx.background_executor().spawn(fetch);
        self.error = None;
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let fetched = fetched.await;
            let _ = this.update(cx, |this, cx| {
                (this.fetching, this.error) = (None, fetched.err());
                this.look_at_base(Duration::ZERO, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn begin_at(&mut self, base: &str, cx: &mut Context<Self>) {
        self.base.update(cx, |it, cx| it.set_text(base, cx));
        (self.lists_branches, self.error) = (false, None);
        self.look_at_base(Duration::ZERO, cx);
        cx.notify();
    }

    fn is_there(&self, branch: &str) -> bool {
        self.branches.as_ref().is_some_and(|it| it.has(branch))
    }

    fn branch_note(&self, cx: &App) -> Option<Note> {
        let branch = self.typed(&self.branch, cx);
        branch_note(&branch, self.is_there(&branch))
    }

    fn base_note(&self, cx: &App) -> Option<Note> {
        let is_there = self.is_there(&self.typed(&self.branch, cx));
        base_note(&self.typed(&self.base, cx), self.resolves, is_there)
    }

    /// Why the agent that is chosen can't be isolated here.
    fn refusal(&self) -> Option<&NotIsolated> {
        let mut all = self.offer.agents.iter();
        all.find(|it| Some(it.0) == self.agent)?.1.as_ref()
    }

    fn setup(&self, cx: &App) -> Setup {
        Setup {
            copy: paths(self.copy.read(cx).text()),
            command: self.typed(&self.command, cx),
            ports: self.ports(cx),
            ..self.offer.setup.clone()
        }
    }

    fn setup_problem(&self, cx: &App) -> Option<String> {
        let setup = self.setup(cx);
        let mut copied = setup.copy.iter();
        let copied =
            copied.find_map(|it| Some(format!("{it} can’t be copied: {}.", copy::problem(it)?)));
        copied.or_else(|| setup.problem())
    }

    /// Why nothing can be made yet.
    fn lacks(&self, cx: &App) -> Option<String> {
        if self.typed(&self.branch, cx).is_empty() {
            return Some("The task has no branch yet".into());
        }
        if self.whom().is_some() && self.what_to_do(cx).chars().count() > LONGEST {
            return Some(format!("More than {} letters can’t be sent at once", LONGEST));
        }
        if let Some(why) = self.try_problem(cx).or_else(|| self.unread(cx)) {
            return Some(why);
        }
        if let Some(why) = self.container_problem() {
            return Some(why);
        }
        let notes = [self.branch_note(cx), self.base_note(cx)].into_iter().flatten();
        let problem = notes.filter(|it| it.is_problem).map(|it| it.text).next();
        problem.or_else(|| self.setup_problem(cx))
    }

    /// The text, with the branch and the base in their places.
    fn what_to_do(&self, cx: &App) -> String {
        let (branch, base) = (self.typed(&self.branch, cx), self.typed(&self.base, cx));
        let base = if base.is_empty() { "HEAD" } else { &base };
        if !self.is_filled(cx) {
            return self.typed(&self.text, cx);
        }
        filled(&self.typed(&self.text, cx), &branch, base)
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.step.is_some() || self.is_made || self.lacks(cx).is_some() {
            return;
        }
        let (agent, is_one) = (self.starts().first().copied(), !self.trying.is_on);
        // One of several that can't be isolated isn't started: the person is asked there.
        let can_be = !is_one || self.refusal().is_none();
        let container = self.container();
        let request = Request {
            repository: self.offer.repository.clone(),
            base: self.typed(&self.base, cx),
            agent,
            is_isolated: self.is_isolated && agent.is_some() && can_be && container.is_none(),
            container,
            // Only what is seen counts, and a shell has no line for it.
            text: agent.map(|_| self.what_to_do(cx)).unwrap_or_default(),
            arguments: agent
                .filter(|_| is_one)
                .map(|_| self.typed(&self.arguments, cx))
                .unwrap_or_default(),
            setup: self.setup(cx),
            preset: self.presets.picked.clone(),
            context: self.pinned.context().cloned(),
            layout: self.layout.clone().filter(|_| is_one),
            comparison: None,
            origin: self.origin(cx),
            unported: None,
        };
        let wanted = Wanted {
            repository: request.repository.clone(),
            branch: self.typed(&self.branch, cx),
            base: request.base.clone(),
            location: self.offer.location,
            copy: request.setup.copy.clone(),
            clones: self.clones && is_one,
        };
        if !is_one {
            return self.create_several(request, wanted, cx);
        }
        let (git, disk) = (self.offer.git.clone(), self.offer.disk.clone());
        let (tell, mut steps) = unbounded();
        let reserves = self.offer.reserves.clone();
        let make = cx.background_executor().spawn(async move {
            let tells = |step| drop(tell.unbounded_send(step));
            let made = making::make(&git, disk.as_ref(), &wanted, tells)?;
            // Before its first pane is opened.
            let unported = reserves(&made, &request);
            Ok::<_, NotMade>((made, Request { unported, ..request }))
        });
        (self.error, self.step, self.lists_branches) = (None, Some(Step::Worktree), false);
        cx.spawn(async move |this, cx| {
            while let Some(step) = steps.next().await {
                let begins = |this: &mut Self, cx: &mut Context<Self>| {
                    this.step = Some(step);
                    cx.notify();
                };
                if this.update(cx, begins).is_err() {
                    break;
                }
            }
            let made = make.await;
            let _ = this.update(cx, |this, cx| {
                this.step = None;
                match made {
                    Ok(made) => {
                        this.is_made = true;
                        cx.emit(TaskEvent::Made(Box::new(made)));
                    }
                    Err(why) => this.error = Some(why.words()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.presets.is_named => self.names_none(cx),
            "escape" => self.close(cx),
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            // A letter that is stopped here never gets into its field.
            _ => return,
        }
        cx.stop_propagation();
    }
}
