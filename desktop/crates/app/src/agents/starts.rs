//! How an agent is started in a pane: the one way there is, for a new one as for one that
//! goes on with a conversation. What it is refused is found out here each time, so that
//! nobody who starts one can forget it (`overterm-agents`, `overterm-terraform-agents`).
//!
//! The person's own shell runs it, as if he had typed its line: with his `PATH`, his
//! aliases and the folder that his files went to, and it is there again once the agent has
//! ended. So the line is typed only when that shell waits for one ([`waits`]): before that
//! the system cuts what is longer than 1,024 bytes on macOS and than 4,096 on Linux, and an
//! agent's line has some 9,000. It isn't typed at all behind words of the person's, after
//! [`PATIENCE`], or where what the agent is refused can't be said. The pane's bar says so
//! then, and a press on that tries again.
//!
//! [`waits`]: TerminalPane::waits_for_a_line

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{Receiver, channel};
use futures::channel::oneshot;
use futures::future::{Either, select};
use ghostty_vt::{CommandMark, CommandStep, Event, Key, Modifiers};
use gpui::{
    App, AsyncApp, Context, Entity, EntityId, SharedString, Subscription, Task, WeakEntity, Window,
};
use overterm_activity::agent::Agent;
use overterm_activity::system;
use overterm_agent_container::Network;
use overterm_agent_container::network::of_way;
use overterm_agents::guards::{self, Kind};
use overterm_agents::hooks;
use overterm_agents::isolation::{self, Asked, Isolation, Lack, NotIsolated};
use overterm_agents::start::{
    Conversation, NoConversation, NoWords, NotStarted, Start, Tools, words,
};
use overterm_command_line::typed::Shell;
use overterm_platform::process::Environment;
use overterm_platform::{Folder, checkout_of, kept};
use overterm_settings::value::Value;
use overterm_terminal::{Launch, PaneEvent, TerminalPane};
use overterm_terraform_agents::{Guards, Marks};
use overterm_window::{Question, Word, WordIs, Workspace, windows};

use super::container::{self, Containers, Inside, Its};
use super::{Agents, Known, walls};

/// From when the pane has its shell: a home whose files take longer is slow every day.
/// By the clock, not by a count of [`MOMENT`]s: what is asked in between takes its time.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);
const MOMENT: Duration = Duration::from_millis(50);
/// Before this nothing says that one is on its way.
const LONG: Duration = Duration::from_secs(1);
/// How often a pane that nobody has seen is asked for its shell, if it says nothing itself.
const UNSEEN: Duration = Duration::from_secs(2);
/// An agent that doesn't find its conversation has said so by then, and a shell that doesn't
/// find the agent: Ubuntu's looks for a package that has it, which takes seconds at times.
const GIVES_UP: Duration = Duration::from_secs(15);
/// So long may Docker take for a container: an engine that has just begun is slow.
const MADE: Duration = Duration::from_secs(120);
const SLOW: &str = "Docker didn’t have its container ready in time";
/// What a program ends with that failed. From 126 on they are the shell's words, for one
/// that couldn't be run, was interrupted or killed.
const FAILED: Range<i32> = 1..126;
/// A shell's word for a program that isn't there.
const NOT_FOUND: i32 = 127;
/// How a session's file calls an agent's own sandbox. The other way is a container.
pub const SANDBOX: &str = "sandbox";
const NO_SUCH_WAY: Lack = Lack {
    why: "Overterm has no such way to isolate one here yet",
    help: "An agent's own sandbox and a container are those that there are.",
};

/// What a pane's agent finds the bridge by.
#[derive(Clone, Debug, Default)]
pub(super) struct Found {
    address: Option<String>,
    config: Option<String>,
}

impl Found {
    pub(super) fn of(given: &[(String, String)]) -> Self {
        let named = |name: &str| given.iter().find(|it| it.0 == name).map(|it| it.1.clone());
        Self { address: named("OVERTERM_MCP_URL"), config: named("OVERTERM_MCP_CONFIG") }
    }

    fn tools(&self) -> Option<Tools<'_>> {
        Some(Tools { address: self.address.as_deref()?, config: self.config.as_deref()? })
    }
}

/// What is asked for.
#[derive(Clone, Debug)]
pub(super) struct Wanted {
    pub agent: Agent,
    pub conversation: Conversation,
    /// Where it had its conversation. In another folder it doesn't find it, and would go
    /// on with one that isn't meant.
    pub folder: Option<PathBuf>,
    pub isolated: Option<Isolated>,
    /// For this one alone, behind those that the agent has in the settings.
    pub arguments: String,
}

/// That it is to be isolated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Isolated {
    /// By the file's word for it.
    pub how: String,
    /// Why it can't be, where the person read that and wants this one start all the same.
    /// For another reason he is asked again.
    pub anyway: Option<NotIsolated>,
}

impl Isolated {
    fn is_contained(&self) -> bool {
        of_way(&self.how).is_some()
    }

    pub fn by(how: impl Into<String>) -> Self {
        Self { how: how.into(), anyway: None }
    }
}

impl Wanted {
    pub(super) fn new(agent: Agent) -> Self {
        Self {
            agent,
            conversation: Conversation::New,
            folder: None,
            isolated: None,
            arguments: String::new(),
        }
    }
}

/// An agent in a pane, from when it was asked for until it has ended.
pub(super) struct Started {
    wanted: Wanted,
    stands: Stands,
    /// Over when it was typed, or won't be.
    _going: Option<Task<()>>,
    _heard: Option<Subscription>,
    /// With the pane all of this ends.
    _gone: Subscription,
}

impl Started {
    /// How it was to be isolated, whatever came of it.
    pub(super) fn isolated(&self) -> Option<&str> {
        self.wanted.isolated.as_ref().map(|it| it.how.as_str())
    }

    #[cfg(all(test, unix))]
    pub(super) fn runs(&self) -> bool {
        matches!(self.stands, Stands::Runs(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Stands {
    Going {
        is_long: bool,
    },
    Runs(Holds),
    /// The shell has its terminal again: it was stopped there, or has ended. Nothing is said
    /// of it, since another may be started there by hand.
    Aside(Holds),
    Not(Why),
}

/// What holds an agent that was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Holds {
    /// What it should be refused and isn't.
    unguarded: Option<Unguarded>,
    isolation: Isolation,
    /// It runs in a container with this network.
    container: Option<Network>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Unguarded {
    word: &'static str,
    says: String,
}

/// What was done in a terminal before its agent is started there.
pub struct Before {
    /// How often it was typed into by then, but by the person: [`TerminalPane::typed_into`].
    pub typed: u64,
    /// Why nothing is started there by itself.
    pub refused: Option<String>,
}

/// Why an agent isn't started.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Why {
    Arguments(NoWords),
    Conversation(NoConversation),
    /// One of the files that its line names couldn't be written.
    File(String),
    /// Nobody here knows how this one takes its words.
    Shell(String),
    /// A character in one of its words that this one can't be typed.
    Letter(String),
    Waited,
    /// The person was first.
    TypedInto,
    NotFound,
    /// The conversation's folder isn't there any more.
    Folder(PathBuf),
    /// One that was to go on with a conversation ended at once, with this.
    Ended(i32),
    /// Nothing is run by itself in this terminal.
    Held(String),
    /// It was to be isolated and can't be.
    NotIsolated(NotIsolated),
}

impl Why {
    /// To try the same again leads nowhere.
    fn is_gone(&self) -> bool {
        matches!(self, Self::Folder(_) | Self::Ended(_))
    }

    fn words(&self, agent: Agent) -> String {
        match self {
            Self::Arguments(why) => {
                format!("Its arguments in Settings can’t be read: {why}.")
            }
            Self::Conversation(why) => format!("It can’t go on with that conversation: {why}."),
            Self::File(error) => format!("A file that it is started with isn’t there: {error}."),
            Self::Shell(name) => format!("Overterm doesn’t know how to type its line into {name}."),
            Self::Letter(name) => {
                format!("Its line has a character in it that can’t be typed into {name}.")
            }
            Self::Waited => {
                let seconds = PATIENCE.as_secs();
                format!("The shell didn’t wait for a line within {seconds} seconds.")
            }
            Self::TypedInto => "Something was typed into the shell before it was ready.".into(),
            Self::NotFound => format!("The shell knows no “{}”.", agent.command()),
            Self::Folder(folder) => {
                format!(
                    "The folder of its conversation isn’t there any more: {}.",
                    folder.display()
                )
            }
            Self::Ended(code) => format!(
                "It ended at once with {code}: its conversation may be gone. What it said of that \
                 is in the terminal."
            ),
            Self::Held(why) => why.clone(),
            Self::NotIsolated(why) => {
                format!("It is to be isolated, and can’t be: {}", reason(why))
            }
        }
    }
}

/// What a container with this network means to the person.
fn contained(network: Network) -> String {
    format!(
        "It runs in a Docker container, which has this worktree and what git needs of the \
         repository, and not your home folder, your keys or Docker. {}",
        network.help()
    )
}

/// Why it can't be isolated, and what would help.
fn reason(NotIsolated { why, help }: &NotIsolated) -> String {
    let help = help.as_ref().map(|it| format!(" {it}")).unwrap_or_default();
    format!("{why}.{help}")
}

/// What a line goes by. Where one of these is another by the time that it can be typed, it
/// is made again.
#[derive(Clone, Debug, PartialEq)]
struct Ground {
    /// The shell's, which its own files may have left the first one for.
    folder: PathBuf,
    arguments: String,
    mode: Option<String>,
    hears_hooks: bool,
    refused: Vec<Kind>,
    /// A cluster that is marked as production may be what `kubectl` talks to.
    reaches_a_cluster: bool,
    /// None: the person lets agents write with Terraform.
    marks: Option<Marks>,
    /// An isolated one may have servers of its own, and reaches the person's.
    has_ports: bool,
    /// Of one that is to be in a container.
    container: Option<container::Set>,
}

/// What else there is to a line, and no other from one moment to the next.
#[derive(Clone)]
struct Making {
    wanted: Wanted,
    found: Found,
    shell: String,
    starts: Arc<Starts>,
    its: Its,
}

struct Made {
    line: String,
    holds: Holds,
}

/// What every start needs, once for the app.
pub(super) struct Starts {
    /// This run's, for the files that a line names.
    folder: Option<PathBuf>,
    pub(super) home: PathBuf,
    /// The app's own, not the login shell's: what is set in that one's files isn't seen.
    pub(super) environment: Environment,
    is_isolated: bool,
    pub(super) guards: Arc<Guards>,
    pub(super) containers: Arc<Containers>,
}

impl Starts {
    /// Whether a checkout has a root that the person marked as production, or may have:
    /// also where that isn't known. It reads the checkout, so not where a window is drawn.
    pub(super) fn may_be_production(&self) -> impl Fn(&Path) -> bool + Send + Sync + use<> {
        let guards = self.guards.clone();
        move |top| guards.look(top) != overterm_terraform_agents::Found::None
    }

    pub(super) fn new(
        folder: Option<PathBuf>,
        known: &Arc<Known>,
        launch: &Launch,
        containers: Containers,
    ) -> Self {
        let environment = launch.platform.environment();
        Self {
            folder,
            containers: Arc::new(containers),
            home: launch.platform.folders().path(Folder::Home).to_owned(),
            is_isolated: launch.platform.is_isolated(),
            guards: Arc::new(Guards::new(
                known.clone(),
                &launch.platform,
                &launch.processes,
                &environment,
            )),
            environment,
        }
    }

    fn variable(&self, name: &str) -> Option<&str> {
        self.environment.get(name)?.to_str()
    }

    /// Reads the checkout, and writes the files that the line names.
    fn make(&self, making: &Making, ground: &Ground) -> Result<Made, Why> {
        let folder = making.wanted.folder.as_ref().filter(|it| !it.is_dir());
        if let Some(folder) = folder {
            return Err(Why::Folder(folder.clone()));
        }
        let shell = Shell::named(&making.shell).ok_or_else(|| Why::Shell(making.shell.clone()))?;
        let terraform = ground.marks.is_some().then(|| {
            let top = checkout_of(&ground.folder, Some(&self.home));
            // Each time: another branch may have been checked out since.
            self.guards.look(&top);
            self.guards.applies(&top)
        });
        let terraform = terraform == Some(true);
        let denials = guards::denials(&ground.refused, ground.reaches_a_cluster)
            .after(terraform.then(guards::terraform));
        let agent = making.wanted.agent;
        // One that the person starts outside after all.
        let mut outside = None;
        if let Some(isolated) = making.wanted.isolated.as_ref().filter(|it| it.is_contained())
            && let Some(set) = &ground.container
        {
            let with = Inside {
                wanted: &making.wanted,
                mode: ground.mode.as_deref(),
                arguments: &ground.arguments,
                denials: denials.clone(),
            };
            let place = (isolated.how.as_str(), ground.folder.as_path());
            match self.containers.starts(place, set, shell, &making.its, with) {
                Ok((line, network)) => {
                    let container = Some(network);
                    let isolation = Isolation::NotAsked;
                    return Ok(Made {
                        line,
                        holds: Holds { unguarded: None, isolation, container },
                    });
                }
                Err(why) if isolated.anyway.as_ref() == Some(&why) => outside = Some(why),
                Err(why) => return Err(Why::NotIsolated(why)),
            }
        }
        let is_windows = cfg!(windows);
        let named = |name: &str| {
            if name == "HOME" {
                return Some(self.home.to_string_lossy().into_owned());
            }
            self.variable(name).map(str::to_owned)
        };
        // Each by itself: a quote that one leaves open isn't closed by the other.
        let read =
            [&ground.arguments, &making.wanted.arguments].map(|it| words(it, is_windows, named));
        let words = read.into_iter().collect::<Result<Vec<_>, _>>().map(|it| it.concat());
        let folder = self.folder.as_deref().unwrap_or(Path::new("")).to_string_lossy();
        let gemini = Gemini::here(self);
        let isolated = making.wanted.isolated.as_ref().filter(|_| outside.is_none());
        let read = isolated.map(|it| {
            let top = checkout_of(&ground.folder, Some(&self.home));
            match it.how == SANDBOX {
                true => walls::Read::of(&top, &self.home),
                false => Err(NO_SUCH_WAY),
            }
        });
        let nothing = walls::Read::default();
        let words = words.map_err(Why::Arguments)?;
        let settings = ground.hears_hooks.then(|| hooks::settings(is_windows)).flatten();
        let start = |anyway: bool| Start {
            isolated: read.as_ref().map(|read| Asked {
                walls: read.as_ref().unwrap_or(&nothing).walls(ground.has_ports),
                system: walls::SYSTEM,
                lacks: read
                    .as_ref()
                    .err()
                    .copied()
                    .or_else(|| walls::lacks(agent, &self.environment)),
                anyway,
            }),
            conversation: making.wanted.conversation.clone(),
            mode: ground.mode.as_deref(),
            words: words.clone(),
            tools: making.found.tools(),
            settings: settings.clone(),
            denials: denials.clone(),
            folder: &folder,
            config_content: self.variable("OPENCODE_CONFIG_CONTENT"),
            permission: self.variable("OPENCODE_PERMISSION"),
            has_system_defaults: gemini.has_defaults,
            has_system_policies: gemini.has_policies,
        };
        let mut started = start(false).of(agent);
        if let Err(NotStarted::NotIsolated(why)) = &started
            && isolated.is_some_and(|it| it.anyway.as_ref() == Some(why))
        {
            started = start(true).of(agent);
        }
        let started = started.map_err(|why| match why {
            NotStarted::Conversation(why) => Why::Conversation(why),
            NotStarted::NotIsolated(why) => Why::NotIsolated(why),
        })?;
        for file in &started.files {
            if self.folder.is_none() {
                return Err(Why::File("there is no folder for it".into()));
            }
            let written = kept::write(Path::new(&file.path), file.text.as_bytes());
            written.map_err(|error| Why::File(error.to_string()))?;
        }
        let variables: Vec<_> = started.variables.iter().map(|it| (it.0, it.1.as_str())).collect();
        let line = shell.line(&variables, started.program, &started.words);
        let word = if terraform { "terraform writes not guarded" } else { "not guarded" };
        Ok(Made {
            line: line.ok_or_else(|| Why::Letter(making.shell.clone()))?,
            holds: Holds {
                unguarded: started.unguarded.map(|says| Unguarded { word, says }),
                isolation: outside.map_or(started.isolation, Isolation::Not),
                container: None,
            },
        })
    }
}

/// What an administrator has set for Gemini CLI on this computer.
struct Gemini {
    has_defaults: bool,
    has_policies: bool,
}

impl Gemini {
    fn here(starts: &Starts) -> Self {
        let folder = if cfg!(target_os = "macos") {
            "/Library/Application Support/GeminiCli"
        } else if cfg!(windows) {
            r"C:\ProgramData\gemini-cli"
        } else {
            "/etc/gemini-cli"
        };
        let folder = Path::new(folder);
        let is_policy = |it: std::fs::DirEntry| it.path().extension() == Some("toml".as_ref());
        let mut policies = std::fs::read_dir(folder.join("policies")).into_iter().flatten();
        let is_set = starts.environment.get("GEMINI_CLI_SYSTEM_DEFAULTS_PATH").is_some();
        let is_looked_for = !starts.is_isolated;
        Self {
            has_defaults: is_set || (is_looked_for && folder.join("system-defaults.json").exists()),
            has_policies: is_looked_for && policies.any(|it| it.is_ok_and(is_policy)),
        }
    }
}

impl Agents {
    /// Starts an agent in a pane, as soon as its shell waits for a line. One that is to be
    /// isolated and can't be isn't started, and the person is asked. `how` it is, by the
    /// file's word ([`way_of`](super::way_of)).
    pub fn start(
        &mut self,
        pane: &Entity<TerminalPane>,
        agent: Agent,
        conversation: Conversation,
        how: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let isolated = how.map(Isolated::by);
        let wanted = Wanted { conversation, isolated, ..Wanted::new(agent) };
        self.begin(pane, wanted, false, cx);
    }

    /// Whatever is started in that terminal waits for the end of this.
    pub fn waits_first(
        &mut self,
        pane: &Entity<TerminalPane>,
        before: oneshot::Receiver<Before>,
        cx: &mut Context<Self>,
    ) {
        let id = pane.entity_id();
        self.before.insert(id, before);
        cx.observe_release(pane, move |this, _, _| drop(this.before.remove(&id))).detach();
    }

    /// It is over: what is started there from now on needn't wait.
    pub fn waited(&mut self, pane: EntityId) {
        self.before.remove(&pane);
    }

    /// The same for a new task, with arguments of its own.
    pub fn start_task(
        &mut self,
        pane: &Entity<TerminalPane>,
        agent: Agent,
        arguments: String,
        how: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let isolated = how.map(Isolated::by);
        self.begin(pane, Wanted { arguments, isolated, ..Wanted::new(agent) }, false, cx);
    }

    /// Whether the agent that was asked for in a pane has been typed there, or has ended
    /// since. Until then its shell isn't ready, or the person hasn't said what to do.
    pub fn is_started(&self, pane: &Entity<TerminalPane>) -> bool {
        let started = self.started.get(&pane.entity_id());
        started.is_none_or(|it| matches!(it.stands, Stands::Runs(_) | Stands::Aside(_)))
    }

    #[cfg(test)]
    pub(crate) fn is_to_be_isolated(&self, pane: &Entity<TerminalPane>) -> bool {
        self.started.get(&pane.entity_id()).is_some_and(|it| it.isolated().is_some())
    }

    /// Why each agent can't be isolated on this computer, before one is asked for. Not for
    /// the interface's thread: it looks for programs.
    pub fn isolations(
        &self,
        cx: &App,
    ) -> impl FnOnce() -> Vec<(Agent, Option<NotIsolated>)> + Send + use<> {
        let settings = self.settings.read(cx);
        let own = Agent::ALL.map(|agent| {
            let key = format!("agents.{}Arguments", agent.command());
            let own = settings.value(&key).as_ref().and_then(Value::as_str).map(str::to_owned);
            (agent, own.unwrap_or_default())
        });
        let starts = self.starts.clone();
        move || {
            let refused = own.into_iter().map(|(agent, own)| {
                // Those that can't be read are said as it is started.
                let own =
                    words(&own, cfg!(windows), |name| starts.variable(name).map(str::to_owned));
                let lacks = walls::lacks(agent, &starts.environment);
                let own = own.unwrap_or_default();
                (agent, isolation::refused(agent, walls::SYSTEM, lacks, &own))
            });
            refused.collect()
        }
    }

    /// The word that says that it wasn't started was pressed.
    pub fn word_pressed(&mut self, pane: &Entity<TerminalPane>, cx: &mut Context<Self>) {
        match self.refused(pane.entity_id()) {
            Some(_) => self.ask_for(pane, false, cx),
            None => self.start_again(pane, cx),
        }
    }

    /// Why the agent of a pane, which is to be isolated, can't be.
    fn refused(&self, pane: EntityId) -> Option<&NotIsolated> {
        match &self.started.get(&pane)?.stands {
            Stands::Not(Why::NotIsolated(why)) => Some(why),
            _ => None,
        }
    }

    /// Asks in the pane's window whether to start it as one that isn't isolated. `is_new`:
    /// nobody pressed anything yet, so only where the person sees the pane, and in no other
    /// question's place.
    fn ask_for(&mut self, pane: &Entity<TerminalPane>, is_new: bool, cx: &mut Context<Self>) {
        let id = pane.entity_id();
        let Some(why) = self.refused(id).cloned() else { return };
        let started = &self.started[&id];
        let product = started.wanted.agent.product();
        let is_to_build = container::lacks_image(&why);
        let mut answers: Vec<SharedString> = vec!["Start Anyway".into(), "Cancel".into()];
        if is_to_build {
            answers.push("Build Image in a Terminal".into());
        }
        let question = Question {
            title: format!("{product} can’t be isolated here.").into(),
            words: format!(
                "It isn’t started: {} Its commands could do what you can.",
                reason(&why)
            )
            .into(),
            answers,
        };
        let (this, pane) = (cx.weak_entity(), pane.clone());
        // Not yet: the window may be at its own work.
        cx.defer(move |cx| {
            let has = |it: &Workspace| it.pane_of(&pane).is_some();
            let mut all = windows(cx).into_iter();
            let Some(window) = all.find(|it| it.read(cx).is_ok_and(has)) else { return };
            let _ = window.update(cx, |workspace, window, cx| {
                let is_seen = workspace.front_terminal() == Some(&pane);
                if is_new && !(is_seen && workspace.question().is_none()) {
                    return;
                }
                let answered = move |_: &mut Workspace,
                                     answer,
                                     window: &mut Window,
                                     cx: &mut Context<Workspace>| {
                    if answer == Some(0) {
                        let _ = this.update(cx, |this, cx| this.start_anyway(&pane, &why, cx));
                    } else if answer == Some(2)
                        && let Some(this) = this.upgrade()
                    {
                        this.read(cx).images(cx).builds(window, cx);
                    }
                };
                workspace.ask_corner(question, answered, window, cx);
            });
        });
    }

    /// The person read why it can't be isolated, and starts it all the same: this once.
    fn start_anyway(
        &mut self,
        pane: &Entity<TerminalPane>,
        read: &NotIsolated,
        cx: &mut Context<Self>,
    ) {
        let id = pane.entity_id();
        if self.refused(id) != Some(read) {
            return;
        }
        let mut wanted = self.started[&id].wanted.clone();
        if let Some(isolated) = &mut wanted.isolated {
            isolated.anyway = Some(read.clone());
        }
        self.begin(pane, wanted, true, cx);
    }

    fn start_again(&mut self, pane: &Entity<TerminalPane>, cx: &mut Context<Self>) {
        let Some(started) = self.started.get(&pane.entity_id()) else { return };
        let Stands::Not(why) = &started.stands else { return };
        let wanted = match why.is_gone() {
            // Another start: what he said of the one before doesn't hold for it.
            true => Wanted {
                arguments: started.wanted.arguments.clone(),
                isolated: started.wanted.isolated.as_ref().map(|it| Isolated::by(&it.how)),
                ..Wanted::new(started.wanted.agent)
            },
            false => started.wanted.clone(),
        };
        self.begin(pane, wanted, true, cx);
    }

    pub(super) fn begin(
        &mut self,
        pane: &Entity<TerminalPane>,
        wanted: Wanted,
        is_again: bool,
        cx: &mut Context<Self>,
    ) {
        if wanted.isolated.as_ref().is_some_and(Isolated::is_contained) {
            self.follows_container(pane, cx);
        }
        let asked = wanted.clone();
        let terminal = pane.downgrade();
        // From now on: the shell isn't there yet, and what the person types waits for it.
        let typed = pane.read(cx).typed_into();
        let (mut tell, looked_at) = channel(1);
        let before = self.before.remove(&pane.entity_id());
        let going = cx.spawn(async move |this, cx| {
            let (typed, refused) = match before {
                None => (typed, None),
                Some(before) => match before.await {
                    Ok(Before { typed, refused }) => (typed, refused),
                    Err(_) => return,
                },
            };
            let end = match refused {
                Some(why) => Some(Err(Why::Held(why))),
                None => types(&this, &terminal, asked, (typed, is_again), looked_at, cx).await,
            };
            let stands = match end {
                Some(Ok(holds)) => Stands::Runs(holds),
                Some(Err(why)) => Stands::Not(why),
                // The pane is gone.
                None => return,
            };
            let _ = this.update(cx, |this, cx| this.stands(&terminal, stands, cx));
        });
        let stands = Stands::Going { is_long: false };
        let id = pane.entity_id();
        let gone = cx.observe_release(pane, move |this, _, _| {
            this.started.remove(&id);
            this.running.remove(&id);
        });
        // Its shell is started as it is drawn.
        let drawn = cx.observe(pane, move |_, _, _| drop(tell.try_send(())));
        let (_going, _heard) = (Some(going), Some(drawn));
        let started = Started { wanted, stands, _going, _heard, _gone: gone };
        self.started.insert(id, started);
        self.tells_of_its_sandbox(id);
        redraw(cx);
    }

    fn stands(&mut self, pane: &WeakEntity<TerminalPane>, stands: Stands, cx: &mut Context<Self>) {
        let Some(pane) = pane.upgrade() else { return };
        let heard = matches!(stands, Stands::Runs(_))
            .then(|| cx.subscribe(&pane, |this, pane, event, cx| this.said(&pane, event, cx)));
        let Some(started) = self.started.get_mut(&pane.entity_id()) else { return };
        (started.stands, started._heard) = (stands, heard);
        self.ask_for(&pane, true, cx);
        redraw(cx);
    }

    /// The shell says that the agent has ended, or that there is none.
    fn said(&mut self, pane: &Entity<TerminalPane>, event: &PaneEvent, cx: &mut Context<Self>) {
        // Without how long it ran it is a prompt that nothing was run at.
        let PaneEvent::Said(Event::Command(CommandMark {
            step: CommandStep::End { exit_code, ran: Some(ran) },
            ..
        })) = event
        else {
            return;
        };
        let id = pane.entity_id();
        // Another command's end: that one is followed by itself.
        if self.started.get(&id).is_some_and(|it| matches!(it.stands, Stands::Aside(_))) {
            return;
        }
        self.tells(id, None);
        let wanted = self.started.get(&id).map(|it| &it.wanted.conversation);
        let goes_on = wanted.is_some_and(|it| *it != Conversation::New);
        if *exit_code == Some(NOT_FOUND) && *ran < GIVES_UP {
            self.stands(&pane.downgrade(), Stands::Not(Why::NotFound), cx);
        } else if let Some(code) = exit_code.filter(|it| FAILED.contains(it) && *ran < GIVES_UP)
            && goes_on
        {
            self.running.remove(&id);
            self.stands(&pane.downgrade(), Stands::Not(Why::Ended(code)), cx);
        } else if self.started.contains_key(&id) {
            // The shell knows it for certain, and a look at a busy computer may not. One that
            // was only stopped is found again by the next.
            self.running.remove(&id);
            let following = self.follows_aside(pane, cx);
            if let Some(started) = self.started.get_mut(&id)
                && let Stands::Runs(holds) = &started.stands
            {
                started.stands = Stands::Aside(holds.clone());
                started._going = Some(following);
            }
            redraw(cx);
        }
    }

    /// The agent of a pane was only stopped, and has its terminal again.
    pub(super) fn is_back(&mut self, pane: EntityId) {
        let Some(started) = self.started.get_mut(&pane) else { return };
        let Stands::Aside(holds) = &started.stands else { return };
        let holds = holds.clone();
        let told = holds.isolation.told();
        started.stands = Stands::Runs(holds);
        self.tells(pane, told);
    }

    /// What the bar of a pane says of the agent that is started in it.
    pub(super) fn says_of_start(&self, pane: EntityId) -> Vec<Word> {
        let Some(started) = self.started.get(&pane) else { return Vec::new() };
        let agent = started.wanted.agent;
        let product = agent.product();
        let word = match &started.stands {
            Stands::Going { is_long: false } | Stands::Aside(_) => return Vec::new(),
            Stands::Going { is_long: true } => Word {
                word: format!("Starting {product}…").into(),
                says: "As soon as the shell waits for a line.".into(),
                is: WordIs::Quiet,
            },
            Stands::Runs(Holds { unguarded, isolation, container }) => {
                let container = container.map(|it| (it.word(), contained(it)));
                let isolation = container.or_else(|| isolation.label().zip(isolation.help()));
                let isolation = isolation.map(|(word, says)| (word, says.into()));
                let unguarded = unguarded.as_ref().map(|it| (it.word, it.says.clone().into()));
                let words = isolation.into_iter().chain(unguarded);
                return words
                    .map(|(word, says)| Word { word: word.into(), says, is: WordIs::Quiet })
                    .collect();
            }
            Stands::Not(why @ Why::NotIsolated(_)) => Word {
                word: format!("{product} wasn’t started").into(),
                says: format!("{} Press to choose.", why.words(agent)).into(),
                is: WordIs::Pressed,
            },
            Stands::Not(Why::Held(why)) => Word {
                word: format!("{product} waits for you").into(),
                says: format!("{why} Press to let it go on.").into(),
                is: WordIs::Pressed,
            },
            Stands::Not(why) if why.is_gone() => Word {
                word: format!("{product} didn’t go on").into(),
                says: format!("{} Press to start a new one.", why.words(agent)).into(),
                is: WordIs::Pressed,
            },
            Stands::Not(why) => Word {
                word: format!("{product} wasn’t started").into(),
                says: format!("{} Press to try again.", why.words(agent)).into(),
                is: WordIs::Pressed,
            },
        };
        vec![word]
    }

    fn takes_long(&mut self, pane: EntityId, cx: &mut Context<Self>) {
        let Some(started) = self.started.get_mut(&pane) else { return };
        if started.stands == (Stands::Going { is_long: false }) {
            started.stands = Stands::Going { is_long: true };
            redraw(cx);
        }
    }

    /// What the agent of a pane is told of itself, once it asks for its tools.
    fn tells(&self, pane: EntityId, told: Option<&'static str>) {
        if let Some(tag) = self.names.get(&pane)
            && let Some(pane) = self.known.panes().get_mut(tag)
        {
            pane.told = told;
        }
    }

    fn found_of(&self, pane: EntityId) -> Found {
        self.names.get(&pane).and_then(|tag| self.found.get(tag)).cloned().unwrap_or_default()
    }

    /// What a line would go by now.
    fn ground(
        &self,
        agent: Agent,
        pane: &Entity<TerminalPane>,
        folder: Option<PathBuf>,
        cx: &App,
    ) -> Ground {
        let settings = self.settings.read(cx);
        // Off only by the person's own word for it.
        let is_on = |key: &str| settings.value(key).and_then(|it| it.as_bool()) != Some(false);
        let text =
            |key: String| settings.value(&key).as_ref().and_then(Value::as_str).map(str::to_owned);
        let name = agent.command();
        let said = || {
            let mut windows = windows(cx).into_iter();
            windows.find_map(|it| it.read(cx).ok()?.folder_of(pane).map(Path::to_owned))
        };
        let guards_terraform = is_on("terraform.enabled") && is_on("terraform.agentWriteGuard");
        Ground {
            folder: folder.or_else(said).unwrap_or_else(|| self.starts.home.clone()),
            arguments: text(format!("agents.{name}Arguments")).unwrap_or_default(),
            mode: text(format!("agents.{name}PermissionMode")),
            hears_hooks: is_on("agents.hooks") && agent == Agent::Claude,
            refused: Kind::ALL.into_iter().filter(|it| is_on(it.setting())).collect(),
            reaches_a_cluster: is_on("kubernetes.enabled")
                && self.known.set().marked.may_reach_a_cluster(),
            has_ports: settings.value("agents.sandboxLoopback").and_then(|it| it.as_bool())
                == Some(true),
            marks: guards_terraform.then(|| self.known.set().marked.marks),
            container: {
                let started = self.started.get(&pane.entity_id());
                let isolated = started.and_then(|it| it.wanted.isolated.as_ref());
                let is_contained = isolated.is_some_and(Isolated::is_contained);
                is_contained.then(|| self.container_set(cx))
            },
        }
    }
}

/// Types an agent's line. What holds it then, or why there is no line. None: the pane is gone, or the app.
async fn types(
    this: &WeakEntity<Agents>,
    pane: &WeakEntity<TerminalPane>,
    wanted: Wanted,
    (mut typed, is_again): (u64, bool),
    mut looked_at: Receiver<()>,
    cx: &mut AsyncApp,
) -> Option<Result<Holds, Why>> {
    // A pane that nobody has seen yet has no shell.
    let shell = loop {
        let shell = pane.read_with(cx, |it, _| it.root().and(it.program()).map(str::to_owned));
        match shell.ok()? {
            Some(shell) => break shell,
            // Its tab may be looked at in a moment or never.
            None => {
                let limit = cx.background_executor().timer(UNSEEN);
                select(looked_at.next(), limit).await;
                cx.background_executor().timer(MOMENT).await;
            }
        }
    };
    let agent = wanted.agent;
    let making = this.read_with(cx, |this, _| Making {
        wanted,
        found: this.found_of(pane.entity_id()),
        shell,
        starts: this.starts.clone(),
        its: this.its(pane.entity_id()),
    });
    let making = making.ok()?;
    let patience = this.read_with(cx, |this, _| this.patience).ok()?;
    let begun = Instant::now();
    let mut limit = begun + patience;
    // What the person had typed stands in the shell's line, and this would come behind it.
    let mut is_cleared = !is_again;
    let mut made: Option<(Ground, Made)> = None;
    loop {
        if limit < Instant::now() {
            return Some(Err(Why::Waited));
        }
        if LONG < begun.elapsed() {
            this.update(cx, |this, cx| this.takes_long(pane.entity_id(), cx)).ok()?;
        }
        let look = pane.read_with(cx, |it, _| (it.typed_into(), it.waits_for_a_line(), it.root()));
        let (typed_now, waits, root) = look.ok()?;
        if typed_now != typed {
            return Some(Err(Why::TypedInto));
        }
        let look = cx.background_executor().spawn(async move {
            let id = root.and_then(system::id_of);
            (waits(), id.and_then(|id| system::here().folder(id)).map(PathBuf::from))
        });
        let Some((waits, folder)) = within(look, limit, cx).await else {
            return Some(Err(Why::Waited));
        };
        let ground = {
            let (pane, folder) = (pane.upgrade()?, folder.clone());
            this.read_with(cx, |this, cx| this.ground(agent, &pane, folder, cx)).ok()?
        };
        // While the shell reads its files there is time for this.
        if made.as_ref().is_none_or(|it| it.0 != ground) {
            let (making, of) = (making.clone(), ground.clone());
            let make = async move { making.starts.make(&making, &of) };
            let is_contained = ground.container.is_some();
            let by = if is_contained { Instant::now() + MADE } else { limit };
            match within(cx.background_executor().spawn(make), by, cx).await {
                Some(Ok(it)) => {
                    made = Some((ground, it));
                    if is_contained {
                        // What Docker took isn't the shell's.
                        limit = Instant::now() + patience;
                    }
                }
                Some(Err(why)) => return Some(Err(why)),
                None if is_contained => {
                    let why = NotIsolated { why: SLOW.to_owned(), help: None };
                    return Some(Err(Why::NotIsolated(why)));
                }
                None => return Some(Err(Why::Waited)),
            }
            continue;
        }
        if !waits {
            cx.background_executor().timer(MOMENT).await;
            continue;
        }
        if !std::mem::replace(&mut is_cleared, true) {
            typed = clears(pane, limit, cx).await?;
            continue;
        }
        let Some((_, Made { line, holds })) = &made else { continue };
        // At once with the last look, so that nobody types in between.
        let is_typed = this.update(cx, |this, cx| {
            let pane = pane.upgrade()?;
            let is_same = pane.read(cx).typed_into() == typed
                && made.as_ref().is_some_and(|it| it.0 == this.ground(agent, &pane, folder, cx));
            if is_same {
                // Before it runs: it asks for its tools at once.
                this.tells(pane.entity_id(), holds.isolation.told());
                if holds.container.is_some() {
                    // No look at this computer's processes finds it in there.
                    this.expects(pane.entity_id(), agent);
                }
                pane.update(cx, |pane, cx| {
                    pane.paste_text(line, cx);
                    pane.press(Key::Enter, Modifiers::NONE, cx);
                });
            }
            Some(is_same)
        });
        if is_typed.ok()?? {
            return Some(Ok(holds.clone()));
        }
    }
}

/// Takes back what stands in the shell's line, and says how often it was typed into by then.
async fn clears(pane: &WeakEntity<TerminalPane>, limit: Instant, cx: &mut AsyncApp) -> Option<u64> {
    let pressed = pane.update(cx, |it, cx| {
        let printed = (!it.is_surely_free()).then(|| it.prints());
        if printed.is_some() {
            it.press(Key::C, Modifiers::CONTROL, cx);
        }
        (printed, it.typed_into())
    });
    let (printed, typed) = pressed.ok()?;
    let Some(printed) = printed else { return Some(typed) };
    // Its next prompt. Until that is there it still says that it waits.
    let mut before = None;
    while Instant::now() < limit {
        let look = pane.read_with(cx, |it, _| {
            let is_there = match it.marks_prompts() {
                true => it.is_surely_free(),
                false => it.prints() != printed,
            };
            (is_there, it.prints())
        });
        let look = look.ok()?;
        // Between two looks a shell says all there is to its prompt.
        if before.replace(look) == Some(look) && look.0 {
            break;
        }
        cx.background_executor().timer(MOMENT).await;
    }
    Some(typed)
}

/// What a task gives, if it does by then.
async fn within<T: Unpin + 'static>(mut task: Task<T>, limit: Instant, cx: &AsyncApp) -> Option<T> {
    loop {
        match select(task, cx.background_executor().timer(MOMENT)).await {
            Either::Left((done, _)) => return Some(done),
            Either::Right(_) if limit < Instant::now() => return None,
            Either::Right((_, rest)) => task = rest,
        }
    }
}

/// The bars say something else.
pub(super) fn redraw(cx: &mut App) {
    // Not yet: it may be asked from a window at work.
    cx.defer(|cx| {
        for window in windows(cx) {
            let _ = window.update(cx, |_, _, cx| cx.notify());
        }
    });
}

impl Agents {
    /// Settings ▸ Agents' table: what a start of each agent would get now, its line as
    /// the shell would type it, made from the starts themselves
    /// (`overterm_agents::table`). It looks into Gemini CLI's administrator's folder
    /// for a few names, so only while the section is drawn.
    pub fn table(&self, cx: &App) -> Vec<overterm_settings_page::AgentRow> {
        use overterm_agents::table;
        let settings = self.settings.read(cx);
        let is_on = |key: &str| settings.value(key).and_then(|it| it.as_bool()) != Some(false);
        let text =
            |key: String| settings.value(&key).as_ref().and_then(Value::as_str).map(str::to_owned);
        let is_windows = cfg!(windows);
        let gemini = Gemini::here(&self.starts);
        let folder = self.starts.folder.as_deref().unwrap_or(Path::new("")).to_string_lossy();
        let home = self.starts.home.to_string_lossy().into_owned();
        let named = |name: &str| match name {
            "HOME" => Some(home.clone()),
            _ => self.starts.variable(name).map(str::to_owned),
        };
        let shell = Shell::named(if is_windows { "pwsh" } else { "zsh" }).unwrap_or(Shell::Posix);
        let mut rows = Vec::new();
        for agent in Agent::ALL {
            let name = agent.command();
            let arguments = text(format!("agents.{name}Arguments")).unwrap_or_default();
            let mode = text(format!("agents.{name}PermissionMode"));
            let facts = table::Facts {
                words: words(&arguments, is_windows, named).unwrap_or_default(),
                mode: mode.as_deref(),
                serving: self.bridge.as_ref().is_some_and(|it| it.port().is_some()),
                hooks: (is_on("agents.hooks") && agent == Agent::Claude)
                    .then(|| hooks::settings(is_windows))
                    .flatten(),
                guards: Kind::ALL.into_iter().filter(|it| is_on(it.setting())).collect(),
                terraform: is_on("terraform.enabled") && is_on("terraform.agentWriteGuard"),
                has_system_defaults: gemini.has_defaults,
                has_system_policies: gemini.has_policies,
                folder: &folder,
                system: walls::SYSTEM,
            };
            let Some(row) = table::row(agent, &facts) else { continue };
            let started = &row.started;
            let variables: Vec<_> =
                started.variables.iter().map(|it| (it.0, it.1.as_str())).collect();
            let line = shell.line(&variables, started.program, &started.words).unwrap_or_default();
            // A pane's own variable, said as the pane's shell reads it.
            let variable =
                if is_windows { "$env:OVERTERM_MCP_CONFIG" } else { "\"$OVERTERM_MCP_CONFIG\"" };
            let line = line.replace("'$OVERTERM_MCP_CONFIG'", variable);
            let (id, name) = (agent.command(), agent.name());
            rows.push(overterm_settings_page::AgentRow { id, name, line, facts: row.facts });
        }
        rows
    }
}
