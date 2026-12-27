//! One pane of a tab: a terminal, or a file, and what is known of it beside
//! what it draws.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{AnyView, App, Context, Entity, FocusHandle, Focusable as _, SharedString};
use gpui::{Subscription, Task, Window};
use overterm_layout::{Agent, Kind, PanePlace, PaneTitle, Program, Sidebar, Tile};
use overterm_platform::is_this_machine;
use overterm_terminal::{TerminalPane, TerminalSettings};

use crate::{Panel, Workspace};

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
    /// Whether it may go, having asked about what is unsaved.
    fn may_close(&self, window: &mut Window, cx: &mut App) -> Task<bool>;
    fn save(&self, window: &mut Window, cx: &mut App);
    fn apply(&self, settings: &TerminalSettings, window: &mut Window, cx: &mut App);
    /// For the app, which knows what it made.
    fn as_any(&self) -> &dyn Any;
}

/// Asks whether something runs, off the interface's thread.
pub type Runs = Box<dyn Fn() -> bool + Send>;

/// What a window can't do itself: the app's part.
pub trait Host: 'static {
    /// A terminal that starts in a folder, or in the person's own.
    fn terminal(
        &self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String>;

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

    /// The panels of a new window, in the rail's order, and the pages.
    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        Vec::new()
    }

    /// The sidebar as it was left, in whichever window that was last.
    fn sidebar(&self, _: &App) -> Sidebar {
        Sidebar::default()
    }

    fn keep_sidebar(&self, _: &Sidebar, _: &mut App) {}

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

/// A command that runs now, by the shell's word.
pub(crate) struct Running {
    line: String,
    /// It ran long enough to be worth showing.
    pub settled: bool,
    pub _settling: Task<()>,
}

impl Running {
    pub fn new(line: String, settling: Task<()>) -> Self {
        Self { line, settled: false, _settling: settling }
    }
}

pub(crate) struct Pane {
    pub content: Content,
    /// As its program last set it.
    pub title: String,
    pub directory: Option<PathBuf>,
    pub running: Option<Running>,
    pub _listening: Option<Subscription>,
}

impl Pane {
    pub fn new(content: Content, directory: Option<PathBuf>) -> Self {
        Self { content, title: String::new(), directory, running: None, _listening: None }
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

    pub fn focus_handle(&self, cx: &App) -> Option<FocusHandle> {
        match &self.content {
            Content::Terminal(pane) => Some(pane.focus_handle(cx)),
            Content::Item(item) => Some(item.focus_handle(cx)),
            Content::Failure(_) => None,
        }
    }

    fn command(&self) -> Option<&str> {
        self.running.as_ref().filter(|it| it.settled).map(|it| it.line.as_str())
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
