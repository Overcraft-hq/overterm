//! One pane of a tab: a terminal, or a file, and what is known of it beside
//! what it draws.

use std::any::Any;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ghostty_config::Action;
use gpui::{
    AnyView, App, Bounds, Context, Entity, FocusHandle, Focusable as _, Pixels, SharedString,
};
use gpui::{Subscription, Task, Window};
use overterm_layout::{
    Agent, Aside, FilePlace, GRACE, Kind, PaneId, PanePlace, PaneTitle, Program, Sidebar, TabId,
    Tile,
};
use overterm_platform::is_this_machine;
use overterm_terminal::{Named, TerminalPane, TerminalSettings};

use crate::attending::Looked;
use crate::over::Over;
use crate::session::LINES;
use crate::suspending::Suspension;
use crate::{Front, Panel, Row, Takes, TellCheckout, Workspace};

/// How long a command runs before the tab shows what it is: `ls` is over
/// sooner, and a mark that comes and goes with each is only noise.
pub(crate) const SETTLED: Duration = Duration::from_millis(400);

/// What a tab shows that isn't a terminal.
pub trait Item: 'static {
    fn view(&self) -> AnyView;
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    fn name(&self, cx: &App) -> SharedString;
    /// The file it is of, opened once however often it is asked for.
    fn file(&self, cx: &App) -> PathBuf;
    fn is_unsaved(&self, cx: &App) -> bool;
    /// Which text is unsaved in it, by a number that is another for another one. `None`:
    /// nothing is.
    fn unsaved(&self, cx: &App) -> Option<u64> {
        self.is_unsaved(cx).then_some(0)
    }
    /// Whether it may go, having asked about what is unsaved.
    fn may_close(&self, window: &mut Window, cx: &mut App) -> Task<bool>;
    fn save(&self, window: &mut Window, cx: &mut App);
    fn apply(&self, settings: &TerminalSettings, window: &mut Window, cx: &mut App);
    /// Where somebody types in it, in the window: a notice lies over none of
    /// these.
    fn typing_places(&self, _: &App) -> Vec<Bounds<Pixels>> {
        Vec::new()
    }
    /// Where one is in it, for the next time it is opened.
    fn place(&self, _: &App) -> Option<FilePlace> {
        None
    }
    /// Back to there, without the keyboard.
    fn go_back_to(&self, _: FilePlace, _: &mut Window, _: &mut App) {}
    /// Why it can't go to another window just now, said after its name.
    fn stays(&self, cx: &App) -> Option<&'static str>;
    /// It is about to be another window's.
    fn leave_window(&self, window: &mut Window, cx: &mut App);
    /// It is this window's from now on, with all there is in it, and tells the
    /// workspace here what it told the other.
    fn enter_window(&self, window: &mut Window, cx: &mut Context<Workspace>);
    /// What it shows, for who reads the window as text
    /// ([`Workspace::describe`](crate::Workspace::describe)), under its pane. Never a secret.
    fn nodes(&self, _: &App) -> Vec<crate::Node> {
        Vec::new()
    }
    /// One of its [`Item::nodes`] pressed by a scenario, as a click on it would: None when
    /// none of its own has that id. Not the window: what changes it is deferred.
    fn press(&self, _id: &str, _: &mut Window, _: &mut App) -> Option<Result<(), String>> {
        None
    }
    /// For the app, which knows what it made.
    fn as_any(&self) -> &dyn Any;
}

/// Asks whether something runs, off the interface's thread.
pub type Runs = Box<dyn Fn() -> bool + Send>;

/// What it is called to show a file where the system does.
pub const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Show in Explorer"
} else {
    "Show in File Manager"
};

/// What the app says of a terminal, beside what the window knows of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Says {
    /// Words in the pane's bar.
    pub bar: Vec<Word>,
    /// A line of the pane's in the card under its tab. Where an agent has said
    /// it, whoever hands it on says that in it.
    pub card: Option<SharedString>,
}

/// A word in a pane's bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub word: SharedString,
    /// All of it, for who rests on it.
    pub says: SharedString,
    pub is: WordIs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordIs {
    #[default]
    Quiet,
    /// A press on it does something about what it says: [`Host::word_pressed`].
    Pressed,
    /// The same as `Quiet`, and it has to be seen.
    Warns,
    /// Something of the pane's, with a menu: [`Host::word_lines`]. With ⌘ or
    /// Ctrl held a press is as on `Pressed`.
    Pill(Shade),
    /// What became of one, for a moment. Nothing to press.
    Told(Shade),
    /// The same as `Pressed`, and nothing is wrong: it opens what it tells of.
    Opens,
}

/// How a pill in a bar looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    Good,
    /// It isn't as it was asked to be.
    Waits,
    Quiet,
}

/// When the checkout that an agent works in is worth keeping as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// It stopped working, or waits for the person.
    TurnEnded,
    /// Something is about to be typed to it, by whatever way that isn't the keyboard.
    BeforePrompt,
}

/// What a person sets about tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wishes {
    /// Closing asks when nothing runs, too.
    pub asks_always: bool,
    /// What runs in a closed tab goes on for so long. Zero: it ends at once.
    pub grace: Duration,
    /// How many of a pane's last lines a closed tab has when it is opened again.
    pub lines: usize,
    /// A new tab is in the person's own folder, and not in that of the tab
    /// beside it.
    pub opens_at_home: bool,
    /// What a program's bell does.
    pub bell: Bell,
    /// How long a command has run for its end to be news.
    pub long_command: Duration,
    /// How much of the ground lies over a pane without the keyboard: 0 to 1.
    pub dim: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bell {
    /// The tab waits for the person, where they don't look at it.
    pub marks: bool,
    /// Where they do, it is heard.
    pub sounds: bool,
}

impl Bell {
    pub const BOTH: Self = Self { marks: true, sounds: true };
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            asks_always: true,
            grace: GRACE,
            lines: LINES,
            opens_at_home: false,
            bell: Bell::BOTH,
            long_command: overterm_layout::Listening::LONG_COMMAND,
            dim: 0.35,
        }
    }
}

/// What a window can't do itself: the app's part.
pub trait Host: 'static {
    /// A terminal that starts in a folder, or in the person's own.
    fn terminal(
        &self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String>;

    /// One whose plain `kubectl` went to a cluster when it was open the last time: it is to
    /// go there again, or nowhere.
    fn pinned_terminal(
        &self,
        directory: Option<PathBuf>,
        _: overterm_layout::SavedPin,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        self.terminal(directory, window, cx)
    }

    /// The cluster that a plain `kubectl` goes to in that one, for the next time.
    fn pin_of(&self, _: &Entity<TerminalPane>, _: &App) -> Option<overterm_layout::SavedPin> {
        None
    }

    /// Whether what runs there was another agent's proposal, for the next time too.
    fn is_started_by_agent(&self, _: &Entity<TerminalPane>, _: &App) -> bool {
        false
    }

    /// One of the last time was: said before anything runs in it.
    fn set_started_by_agent(&self, _: &Entity<TerminalPane>, _: &mut App) {}

    /// One in which an agent is started, as a shell before that and after it. Where it
    /// isn't started after all the pane's bar says so ([`Says`]). `is_isolated`: held by its
    /// program's own sandbox, or not started without the person's word.
    fn new_agent(
        &self,
        agent: overterm_agents::card::Agent,
        _is_isolated: bool,
        _directory: Option<PathBuf>,
        _: &mut Window,
        _: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        Err(format!("There is no way to start {} here.", agent.product()))
    }

    /// Shows the list of everything over the window (`Workspace::ask_rows`).
    fn palette(&self, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {}

    /// What the pane in front has run: its last command's output copied, that command
    /// typed again, or the list of them.
    fn pane_commands(
        &self,
        _: crate::commands::Blocks,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
    }

    /// Shows ⌘F's search over the window: the terminal in front, its checkout and
    /// the other panes.
    fn search(&self, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Shows the clipboard history over the window.
    fn clipboard(&self, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Asks in a sheet what a new task is, for the repository of the tab in front.
    fn new_task(&self, _: &Workspace, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Asks in a sheet which agent something goes to and with what, and sends it there.
    fn ask_agent(
        &self,
        _: overterm_agents::brief::Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
    }

    /// The link that goes to a tab, where links come to this app at all.
    fn link_to(&self, _: TabId, _name: &str) -> Option<String> {
        None
    }

    /// Shows what waits for the agent in a pane, to put another prompt behind it.
    fn queue_prompt(
        &self,
        _: PaneId,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
    }

    /// Whether the person's shell doesn't find this agent's program. `None` where that
    /// can't be told: then its tab is opened, and the shell says it.
    fn is_missing(&self, _: overterm_agents::card::Agent, _: &mut App) -> Option<Task<bool>> {
        None
    }

    /// Whether something runs in one. It is asked of the system, so not where
    /// the window is drawn.
    fn runs(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Runs {
        Box::new(terminal.read(cx).runs_something())
    }

    fn file(&self, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) -> Rc<dyn Item>;

    /// The person's own folder, called `~` where one is named.
    fn home(&self) -> Option<PathBuf> {
        None
    }

    /// Tells which checkout a folder is in and what it is on, at once and
    /// whenever that is other, until what comes back is dropped. Done with it,
    /// it tells no more, and may be asked again.
    fn tell_checkout(&self, _: PathBuf, _: TellCheckout, _: &App) -> Task<()> {
        Task::ready(())
    }

    /// How the person wants tabs to open and close.
    fn wishes(&self, _: &App) -> Wishes {
        Wishes::default()
    }

    /// The system's own sound for a bell.
    fn rings(&self, window: &Window) {
        window.play_system_bell();
    }

    /// What a tab's menu has besides, after Tab Info. Its terminals, the focused one first.
    fn tab_lines(&self, _: TabId, _: &[&Entity<TerminalPane>], _: &App) -> Vec<crate::MenuItem> {
        Vec::new()
    }

    /// Whether programs can be stopped where they are and go on from there. Not
    /// on Windows.
    fn can_suspend(&self) -> bool {
        false
    }

    /// Stops all that runs in these terminals, or says why it stopped nothing.
    fn suspend(&self, _: Vec<Entity<TerminalPane>>, _: &mut App) -> Task<Result<(), String>> {
        Task::ready(Err("There is no way to.".into()))
    }

    /// What was stopped goes on.
    fn resume(&self, _: Vec<Entity<TerminalPane>>, _: &mut App) {}

    /// Asked as the window is drawn, so it says what the app has at hand and
    /// reads nothing. When that is another, a `cx.notify()` of the
    /// [`Workspace`] draws the bars, the strip and its cards anew.
    fn says_of(&self, _: &Entity<TerminalPane>, _: &App) -> Says {
        Says::default()
    }

    /// That word in a terminal's bar was pressed.
    fn word_pressed(&self, _: &Entity<TerminalPane>, _: &Word, _: &mut App) {}

    /// The menu of a pill in a terminal's bar. None opens where it is empty.
    fn word_lines(&self, _: &Entity<TerminalPane>, _: &Word, _: &App) -> Vec<crate::Entry> {
        Vec::new()
    }

    /// An agent that works in `folder` is at such a moment. Nobody waits for what is done
    /// about it.
    fn agent_is_at(
        &self,
        _: Moment,
        _: overterm_agents::card::Agent,
        _folder: &Path,
        _: &mut Context<Workspace>,
    ) {
    }

    /// What a panel under a tab tells of it: made as the panel opens, and gone
    /// with it. None where the app has nothing to tell.
    fn tab_info(&self, _: TabId, _: &mut Context<Workspace>) -> Option<AnyView> {
        None
    }

    /// The app's menus, for a system that has no bar of its own for them: the
    /// strip has a button then that opens them as one.
    fn menus(&self) -> Vec<gpui::Menu> {
        Vec::new()
    }

    /// The same whatever the system has: what a list of everything has its commands of.
    fn commands(&self) -> Vec<gpui::Menu> {
        self.menus()
    }

    /// Whether that list leaves this one to the menus and its key.
    fn leaves_to_menus(&self, _: &dyn gpui::Action) -> bool {
        false
    }

    /// What of the app's own that list has, as [`Panel::rows`].
    fn rows(&self, _: &Front, _: &mut App) -> Option<Task<Vec<Row>>> {
        None
    }

    /// The panels of a new window, in the rail's order, and the pages.
    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        Vec::new()
    }

    /// The sidebar as it was left, in whichever window that was last.
    fn sidebar(&self, _: &App) -> Sidebar {
        Sidebar::default()
    }

    fn keep_sidebar(&self, _: &Sidebar, _: &mut App) {}

    /// What stood at the right, the same way.
    fn aside(&self, _: &App) -> Aside {
        Aside::default()
    }

    fn keep_aside(&self, _: &Aside, _: &mut App) {}

    /// A window is about to go, with the tabs it still has.
    fn window_goes(&self, _: &Workspace, _: &mut Context<Workspace>) {}

    /// Opens another window for what goes there, a little beside this one:
    /// `takes` is put into it as it opens.
    fn open_with(&self, takes: Takes, beside: &Workspace, cx: &mut App);

    /// The program that a file was opened with last, by its name.
    fn opener(&self, _: &App) -> Option<SharedString> {
        None
    }

    /// Opens a file in that one, or in another that the person chooses: with `asks`, or
    /// where there was none.
    fn open_elsewhere(&self, _: &Path, _asks: bool, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Offers what a file's checkout has to run, to type it into a terminal.
    fn offer_runnables(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Opens a file or a folder whose name was pressed in a terminal. What is in it, a
    /// program chose: nothing is run by that.
    fn open_named(&self, _: &Named, _: &mut Window, _: &mut Context<Workspace>) {}

    /// Shows a file or a folder where the system shows files.
    fn reveal(&self, path: &Path, cx: &mut App) {
        cx.reveal_path(path);
    }

    /// Of what a key asks, what is the whole app's: another window, quitting,
    /// reading the configuration again. `asked` is the window it was asked in,
    /// which can't be reached through the app meanwhile.
    fn perform(&self, action: &Action, asked: &Workspace, cx: &mut App);
}

pub(crate) enum Content {
    Terminal(Entity<TerminalPane>),
    Item(Rc<dyn Item>),
    /// A terminal that could not be made, said in its place.
    Failure(SharedString),
}

impl Content {
    pub fn of(opened: Result<Entity<TerminalPane>, String>) -> Self {
        opened.map_or_else(|error| Self::Failure(error.into()), Self::Terminal)
    }
}

/// A command that runs now, by the shell's word.
pub(crate) struct Running {
    line: String,
    since: Instant,
    /// It ran long enough to be worth showing.
    pub settled: bool,
    pub _settling: Task<()>,
}

impl Running {
    pub fn new(line: String, since: Instant, settling: Task<()>) -> Self {
        Self { line, since, settled: false, _settling: settling }
    }
}

pub(crate) struct Pane {
    pub content: Content,
    /// Around all that is in it: a search bar's keyboard is the pane's too.
    pub focus: FocusHandle,
    /// The name a person gave it, over whatever runs there.
    pub name: Option<String>,
    /// As its program last set it.
    pub title: String,
    pub directory: Option<PathBuf>,
    /// Its shell has said that folder, the last it named: else it is where it began.
    pub says_where: bool,
    pub running: Option<Running>,
    /// What runs in it has told of its work or asked for the person: it will
    /// again, and its screen needn't be read for that.
    pub gives_signs: bool,
    pub looked: Option<Looked>,
    /// An answer to what it asks is on its way.
    pub answering: Rc<Cell<bool>>,
    pub suspension: Suspension,
    /// What somebody asks about it.
    pub over: Option<Over>,
    /// The button that ends that. Its own, not the next one in the window: that
    /// may be another pane's.
    pub resumes: FocusHandle,
    /// Terraform showed what it keeps secret here. A bare value can't be told
    /// for one, so nothing of this pane is kept.
    has_secrets: bool,
    pub _listening: Vec<Subscription>,
}

impl Pane {
    pub fn new(content: Content, directory: Option<PathBuf>, cx: &App) -> Self {
        Self {
            content,
            focus: cx.focus_handle(),
            name: None,
            title: String::new(),
            directory,
            says_where: false,
            running: None,
            gives_signs: false,
            looked: None,
            answering: Rc::default(),
            suspension: Suspension::None,
            over: None,
            resumes: cx.focus_handle().tab_stop(true),
            has_secrets: false,
            _listening: Vec::new(),
        }
    }

    pub fn terminal(&self) -> Option<&Entity<TerminalPane>> {
        match &self.content {
            Content::Terminal(pane) => Some(pane),
            _ => None,
        }
    }

    pub fn item(&self) -> Option<&Rc<dyn Item>> {
        match &self.content {
            Content::Item(item) => Some(item),
            _ => None,
        }
    }

    /// What in it takes the keys.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.content {
            // Its terminal hears nothing.
            _ if self.is_suspended() => self.focus.clone(),
            Content::Terminal(pane) => pane.focus_handle(cx),
            Content::Item(item) => item.focus_handle(cx),
            Content::Failure(_) => self.focus.clone(),
        }
    }

    /// A command that begins here, as the shell or its title says it. True when
    /// from now on the pane's text is kept nowhere.
    pub fn begins(&mut self, line: &str) -> bool {
        let shows = !self.has_secrets
            && overterm_terraform::command::commands(line).iter().any(|it| it.prints_secrets());
        self.has_secrets |= shows;
        shows
    }

    /// Whether Terraform printed in it what it keeps secret, which no rule tells from any
    /// other word.
    pub fn has_secrets(&self) -> bool {
        self.has_secrets
    }

    /// Whether what was printed in it may come back with it. An agent keeps
    /// what was said to it itself, and it isn't for another file.
    pub fn keeps_text(&self) -> bool {
        self.agent().is_none() && !self.has_secrets
    }

    /// The command line that runs in it, once that is no matter of a moment.
    pub fn command(&self) -> Option<&str> {
        self.running.as_ref().filter(|it| it.settled).map(|it| it.line.as_str())
    }

    pub fn runs_since(&self) -> Option<Instant> {
        self.running.as_ref().filter(|it| it.settled).map(|it| it.since)
    }

    /// What runs in it: `Claude`, `Tests`, or a program by its own name.
    pub fn runs_words(&self, cx: &App) -> String {
        if let Some(item) = self.item() {
            return item.name(cx).to_string();
        }
        match self.tile() {
            Some(tile) => tile.name.to_owned(),
            None => {
                let called = self.command().and_then(Program::called);
                called.unwrap_or_else(|| Kind::Shell.name().to_owned())
            }
        }
    }

    pub fn agent(&self) -> Option<Agent> {
        self.command().and_then(Agent::of)
    }

    /// None for a shell at its prompt.
    pub fn tile(&self) -> Option<Tile> {
        if self.item().is_some() {
            return Some(Kind::File.into());
        }
        let command = self.command()?;
        let agent = Agent::of(command);
        Tile::of(agent, Program::of(command), Kind::of(agent, command, false))
    }

    /// What its bar says: what it is, and the folder it is in. `name` is one
    /// given to it by hand.
    pub fn words(&self, name: Option<&str>, home: Option<&Path>, cx: &App) -> PaneTitle {
        if let Some(item) = self.item() {
            let file = item.file(cx);
            let folder = file.parent().and_then(|it| it.file_name());
            return PaneTitle {
                name: name.map_or_else(|| item.name(cx).to_string(), Into::into),
                folder: folder.map(|it| it.to_string_lossy().into_owned()),
            };
        }
        let program = self.terminal().and_then(|it| it.read(cx).program());
        let shell = program.unwrap_or("Terminal");
        let place = PanePlace { directory: self.directory.as_deref(), home, shell };
        PaneTitle::new(name, &self.title, place, is_this_machine)
    }
}
