//! What each verb does to each kind of process: whether it is there at all,
//! whether the person is asked before, and how gravely. There is no other
//! place that decides it. What sends the signals refuses some things on its
//! own, whatever is said here.

use std::borrow::Cow;

use crate::command::Write;
use crate::process::{Os, User, Users};
use crate::signal::Signal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verb {
    /// Kill from a pane's port pill: whatever ends the port's holder.
    Free,
    /// TERM; an app is asked to quit, a terraform write interrupted.
    Stop,
    /// Ctrl-C typed into its pane.
    Interrupt,
    /// The same for an agent, whose turn it ends.
    InterruptTurn,
    StopAgent,
    /// KILL to it alone.
    ForceQuit,
    /// Under the rule of the verb it amounts to.
    Send(Signal),
    /// It and everything below it, parents first.
    StopTree,
    StopGroup,
    /// Its parent, whose own kind decides.
    StopParent,
    Suspend,
    Resume,
    Background,
    RunNormally,
    /// Only ever lower.
    LowerPriority,
    /// Freeing a port on the page, where each is picked by hand: apps and what
    /// was detached too.
    FreePort,
}

impl Verb {
    /// What ends this one with the least harm: an agent as an agent, a change
    /// of terraform's and a pane's foreground job by Ctrl-C, the rest by being
    /// asked to stop.
    pub fn to_stop(target: &Target) -> Self {
        match target.class {
            Class::Agent => Self::StopAgent,
            _ if target.is_terraform() || target.interrupts_pane() => Self::Interrupt,
            _ => Self::Stop,
        }
    }

    pub fn all() -> impl Iterator<Item = Self> {
        [
            Self::Free,
            Self::Stop,
            Self::Interrupt,
            Self::InterruptTurn,
            Self::StopAgent,
            Self::ForceQuit,
            Self::StopTree,
            Self::StopGroup,
            Self::StopParent,
            Self::Suspend,
            Self::Resume,
            Self::Background,
            Self::RunNormally,
            Self::LowerPriority,
            Self::FreePort,
        ]
        .into_iter()
        .chain(Signal::ALL.into_iter().map(Self::Send))
    }
}

/// What a process is to the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    PaneJob,
    Agent,
    /// Under an agent: its MCP servers, its shells, what those started.
    AgentChild,
    /// It carries the pane's tag and is outside its tree.
    LeftTerminal,
    /// The pane's `login` or its shell: the pane itself.
    PaneSession,
    /// Started by Overterm to work with.
    Helper(Helper),
    /// A container's published port, which the engine holds.
    Container,
    Overterm,
    LeftBehind,
    /// The person's, outside every tab.
    Elsewhere,
    AnotherOverterm,
    Engine,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Helper {
    Forward,
    Tunnel,
    LanguageServer,
    TerraformRun,
    KubectlProxy,
    Other,
}

impl Helper {
    pub const ALL: [Self; 6] = [
        Self::Forward,
        Self::Tunnel,
        Self::LanguageServer,
        Self::TerraformRun,
        Self::KubectlProxy,
        Self::Other,
    ];
}

/// Who stopped a process that is stopped. Only what Activity stopped goes on
/// from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stopper {
    Activity,
    SuspendTab,
    /// Its shell, by Ctrl-Z.
    JobControl,
    Debugger,
    Unknown,
}

/// A process as a verb sees it: what it is, and what else decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub class: Class,
    /// 0 for a container's port.
    pub pid: u32,
    pub users: Users,
    pub is_zombie: bool,
    /// Ctrl-C typed into its pane reaches it.
    pub in_foreground: bool,
    /// Its group has an agent in it, which would be reached too.
    pub group_holds_agent: bool,
    pub write: Option<Write>,
    /// It chose to outlive its terminal: it ignores the hang-up, or was
    /// detached.
    pub is_detached: bool,
    pub is_app: bool,
    /// Part of an app without being it: a helper that is stopped may freeze
    /// the app.
    pub in_app: bool,
    pub stopped: Option<Stopper>,
    /// Activity put it into the background.
    pub is_backgrounded: bool,
    pub leads_group: bool,
    /// Its group has more than its tree.
    pub group_beyond_tree: bool,
    /// What its group has that no signal to a group may reach.
    pub group_holds: Option<&'static str>,
}

impl Target {
    pub fn new(class: Class, pid: u32, users: Users) -> Self {
        Self {
            class,
            pid,
            users,
            is_zombie: false,
            in_foreground: false,
            group_holds_agent: false,
            write: None,
            is_detached: false,
            is_app: false,
            in_app: false,
            stopped: None,
            is_backgrounded: false,
            leads_group: false,
            group_beyond_tree: false,
            group_holds: None,
        }
    }

    pub fn is_terraform(&self) -> bool {
        matches!(self.write, Some(Write::Terraform(_)))
    }

    /// Helm's and Pulumi's: a release stopped midway stays "pending".
    pub fn is_release(&self) -> bool {
        matches!(self.write, Some(Write::Release(_)))
    }

    /// Ctrl-C typed into its pane reaches it and no agent.
    fn interrupts_pane(&self) -> bool {
        self.class == Class::PaneJob && self.in_foreground && !self.group_holds_agent
    }

    fn is_of_app(&self) -> bool {
        self.is_app || self.in_app
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Ctrl-C as a key typed into the pane, never a signal to its group: a
    /// full-screen program reads it as a key.
    InterruptPane,
    Signal(Signal),
    /// To each of the tree on its own, parents first.
    SignalTree(Signal),
    SignalGroup(Signal),
    Suspend,
    Resume,
    Background,
    NormalPriority,
    LowerPriority,
    QuitApp,
    ForceQuitApp,
}

/// Something that has a verb of its own elsewhere in Overterm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    ClosePane,
    StopContainer,
    StopForward,
    Disconnect,
    RestartLanguageServer,
    StopTerraformRun,
    SuspendTab,
    ResumeTab,
    /// Suspended with its pane's shell, which would take the terminal back.
    SuspendPane,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Shown greyed, with why.
    Refused(Cow<'static, str>),
    Allowed {
        action: Action,
        asks: bool,
        is_critical: bool,
    },
    Route {
        route: Route,
        asks: bool,
    },
}

impl Rule {
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Refused(why) => Some(why),
            _ => None,
        }
    }

    fn at_once(action: Action) -> Self {
        Self::Allowed { action, asks: false, is_critical: false }
    }

    fn asked(action: Action) -> Self {
        Self::Allowed { action, asks: true, is_critical: false }
    }

    fn critical(action: Action, is_critical: bool) -> Self {
        Self::Allowed { action, asks: true, is_critical }
    }

    fn route(route: Route) -> Self {
        Self::Route { route, asks: true }
    }

    /// The same, but the person is always asked.
    fn always_asked(self) -> Self {
        match self {
            Self::Allowed { action, is_critical, .. } => {
                Self::Allowed { action, asks: true, is_critical }
            }
            Self::Route { route, .. } => Self::Route { route, asks: true },
            refused @ Self::Refused(_) => refused,
        }
    }
}

const fn no(why: &'static str) -> Rule {
    Rule::Refused(Cow::Borrowed(why))
}

/// What a refusal says.
pub mod words {
    pub const DAEMON: &str = "Part of the system; it would start again.";
    pub const SYSTEM: &str = "The system’s own first process: Overterm never signals it.";
    pub const OVERTERM: &str = "This is Overterm itself.";
    pub const ANOTHER_OVERTERM: &str = "Another Overterm: quit it there.";
    pub const HELPER: &str = "One of Overterm’s own processes: what started it ends it.";
    pub const KUBECTL_PROXY: &str =
        "A kubectl proxy of Overterm’s: it closes when idle, and at quit.";
    pub const ENGINE: &str = "Docker’s engine or its VM: it holds every container’s ports, and \
        containers run inside it — stop a container, or quit the app from its menu.";
    pub const PANE_SESSION: &str = "The pane’s own shell: close the pane or the tab instead.";
    pub const CONTAINER: &str = "A container: stop it on the Docker page.";
    pub const TERRAFORM_KILL: &str = "SIGKILL can leave the state locked and half written; \
        Interrupt asks terraform to stop safely.";
    pub const TERRAFORM_ONLY: &str = "A terraform write: Interrupt only — SIGTERM, SIGKILL or any \
        other signal can leave its state locked and half written.";
    pub const TERRAFORM_SUSPEND: &str =
        "A terraform write: stopped, it holds its state’s lock — Interrupt it instead.";
    pub const TERRAFORM_PRIORITY: &str =
        "A terraform write: Overterm changes nothing of it but Interrupt.";
    pub const TERRAFORM_BULK: &str = "A terraform write is in no bulk Stop: Interrupt it alone.";
    pub const NOT_AN_AGENT: &str = "Not an agent: Stop… instead.";
    pub const AGENT_NOT_FOREGROUND: &str = "The agent isn’t the pane’s foreground job now: ⌃C \
        typed into the pane would reach another.";
    pub const NOT_FOREGROUND: &str = "Not the pane’s foreground job: ⌃C typed into the pane would \
        reach another — Stop… instead.";
    pub const GROUP_HOLDS_AGENT: &str =
        "Its process group holds the agent: ⌃C would reach the agent too — Stop… instead.";
    pub const UNDER_AGENT: &str =
        "It runs under an agent: ⌃C would reach the agent — Stop… instead.";
    pub const NO_PANE: &str = "It runs in no pane: ⌃C reaches only a pane’s foreground job — Send \
        a Signal ▸ INT instead.";
    pub const APP: &str = "An app: quit it from its menu, or from Activity.";
    pub const APP_INTERRUPT: &str = "An app: Quit… instead.";
    pub const APP_BULK: &str = "An app is never in a bulk Stop: Quit… it alone.";
    pub const DETACHED: &str = "It chose to outlive its terminal — it ignores hangups, or was \
        detached on purpose: stop it from Activity, where it is picked alone.";
    pub const NOT_LEADER: &str = "It doesn’t lead its process group: Stop Its Tree… instead.";
    pub const GROUP_IS_TREE: &str = "Its process group is its tree: Stop Its Tree… instead.";
    pub const GROUP_IS_AGENTS: &str = "Its process group holds the agent: Stop Agent… instead.";
    pub const ALREADY_STOPPED: &str = "It is stopped already.";
    pub const NOT_STOPPED: &str = "It isn’t stopped.";
    pub const TRACED: &str = "A debugger holds it: SIGCONT would interfere with the debugger.";
    pub const JOB_CONTROL: &str = "Stopped by its shell (⌃Z): `fg` in its tab — a bare SIGCONT \
        would run it behind a shell that still thinks it stopped.";
    pub const NOT_STOPPED_HERE: &str = "Activity didn’t stop it: resume it where it was stopped.";
    pub const NOT_BACKGROUNDED: &str =
        "Activity didn’t put it in the background: nothing to put back.";
    pub const ENDED: &str = "It has ended: its parent hasn’t collected it yet.";
    pub const PARENT_UNKNOWN: &str = "Its parent isn’t known now.";
    pub const PARENT_SYSTEM: &str = "The system is its parent: it collects it shortly.";
    pub const PARENT_OVERTERM: &str =
        "Overterm is its parent: Overterm will collect it; report it if it stays.";
    pub const PARENT_STOPPED: &str = "Its parent is stopped: Resume it first, or its zombies wait.";
    pub const NO_WAY_BACK: &str =
        "Linux doesn’t let it be put back without an administrator: Lower Priority instead.";
    pub const NO_SIGNALS: &str = "Windows has no signals: Force Quit… ends it.";
    pub const NO_GROUPS: &str = "Windows has no process groups: Stop Its Tree… instead.";
    pub const NO_SUSPEND: &str = "Windows has no way to suspend another program.";
    pub const NO_INTERRUPT: &str = "A terraform write that isn’t its pane’s foreground job: \
        Windows has no way to interrupt it, and ending it can leave its state locked and half \
        written.";
}

use words::*;

/// Decides for one person on one system.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub os: Os,
    pub user: User,
}

impl Policy {
    /// What `verb` does to `target`. `parent`: for [`Verb::StopParent`].
    pub fn rule(self, verb: Verb, target: &Target, parent: Option<&Target>) -> Rule {
        let rule = match verb {
            Verb::Free => self.free(target),
            Verb::StopParent => return self.stop_parent(parent),
            Verb::Send(signal) => self.send(signal, target),
            _ => of_owner(verb, target).or_else(|| self.never(target)).unwrap_or_else(
                || match verb {
                    Verb::Stop => stop(target),
                    Verb::Interrupt => interrupt(target),
                    Verb::InterruptTurn => interrupt_turn(target),
                    Verb::StopAgent if target.class == Class::Agent => stop_agent(),
                    Verb::StopAgent => no(NOT_AN_AGENT),
                    Verb::ForceQuit => force_quit(target),
                    Verb::StopTree => stop_tree(target),
                    Verb::StopGroup => stop_group(target),
                    Verb::Suspend => suspend(target),
                    Verb::Resume => resume(target),
                    Verb::Background | Verb::LowerPriority if target.is_terraform() => {
                        no(TERRAFORM_PRIORITY)
                    }
                    Verb::Background => Rule::at_once(Action::Background),
                    Verb::LowerPriority => Rule::asked(Action::LowerPriority),
                    Verb::RunNormally if target.is_backgrounded => {
                        Rule::at_once(Action::NormalPriority)
                    }
                    Verb::RunNormally => no(NOT_BACKGROUNDED),
                    Verb::FreePort if target.interrupts_pane() && !target.is_terraform() => {
                        Rule::critical(Action::InterruptPane, target.is_release())
                    }
                    Verb::FreePort => stop(target),
                    Verb::Free | Verb::StopParent | Verb::Send(_) => no(HELPER),
                },
            ),
        };
        self.on_this_system(rule)
    }

    /// What the system can't do isn't offered; what stands in for it is said
    /// gravely.
    fn on_this_system(self, rule: Rule) -> Rule {
        let Rule::Allowed { action, asks, is_critical } = rule else { return rule };
        let kills = |action| Rule::Allowed { action, asks: true, is_critical: true };
        match (self.os, action) {
            (Os::Linux, Action::Background | Action::NormalPriority) => no(NO_WAY_BACK),
            (Os::Windows, Action::Signal(Signal::Terminate)) => kills(Action::Signal(Signal::Kill)),
            (Os::Windows, Action::SignalTree(_)) => kills(Action::SignalTree(Signal::Kill)),
            (Os::Windows, Action::SignalGroup(Signal::Interrupt)) => no(NO_INTERRUPT),
            (Os::Windows, Action::SignalGroup(_)) => no(NO_GROUPS),
            (Os::Windows, Action::Suspend | Action::Resume) => no(NO_SUSPEND),
            (Os::Windows, Action::Signal(signal)) if signal != Signal::Kill => no(NO_SIGNALS),
            _ => Rule::Allowed { action, asks, is_critical },
        }
    }

    /// From a pane's port pill. Every one of them asks.
    fn free(self, target: &Target) -> Rule {
        match target.class {
            Class::Container | Class::Engine => return Rule::route(Route::StopContainer),
            Class::PaneSession => return Rule::route(Route::ClosePane),
            Class::Helper(helper) => return of_helper(helper),
            Class::Overterm => return no(OVERTERM),
            Class::AnotherOverterm => return no(ANOTHER_OVERTERM),
            Class::System => return no(of_system(target)),
            _ => {}
        }
        if let Some(never) = self.never(target) {
            return never;
        }
        if target.is_terraform() {
            let alone = Action::Signal(Signal::Interrupt);
            let typed = target.interrupts_pane();
            return self.or_no_interrupt(if typed { Action::InterruptPane } else { alone });
        }
        if target.class == Class::Agent {
            return stop_agent();
        }
        if target.is_app {
            return no(APP);
        }
        if target.is_detached {
            return no(DETACHED);
        }
        let typed = target.interrupts_pane();
        let action = if typed { Action::InterruptPane } else { Action::Signal(Signal::Terminate) };
        Rule::critical(action, target.is_release())
    }

    fn or_no_interrupt(self, action: Action) -> Rule {
        if self.os == Os::Windows && action != Action::InterruptPane {
            return no(NO_INTERRUPT);
        }
        Rule::asked(action)
    }

    /// Those that no verb changes, whatever they are.
    fn never(self, target: &Target) -> Option<Rule> {
        if target.pid <= 1 {
            return Some(no(SYSTEM));
        }
        if !target.users.are_all(self.user) {
            return Some(no(self.not_yours(target)));
        }
        target.is_zombie.then(|| no(ENDED))
    }

    /// Why one that doesn't run as the person alone is refused.
    pub fn not_yours(self, target: &Target) -> &'static str {
        let Users { effective, real, .. } = target.users;
        let (is_yours, for_now) = (real == self.user, effective == self.user);
        match (is_yours, for_now) {
            (true, false) if effective == User::ROOT => {
                "It runs as root — a setuid program you started: Overterm signals only what runs \
                 as you."
            }
            (true, false) => {
                "It runs as another user — a setuid program you started: Overterm signals only \
                 what runs as you."
            }
            (true, true) => {
                "A setuid program you started, running as you for now — it can take its owner’s \
                 rights back: Overterm doesn’t signal it."
            }
            (false, true) if real == User::ROOT => {
                "Root’s, running as you for now: Overterm signals only what runs as you alone."
            }
            (false, true) => {
                "Another user’s, running as you for now: Overterm signals only what runs as you \
                 alone."
            }
            (false, false) if effective == User::ROOT => {
                "Owned by root: Overterm doesn’t signal processes running as root."
            }
            (false, false) => "Owned by another user: Overterm signals only what runs as you.",
        }
    }

    fn stop_parent(self, parent: Option<&Target>) -> Rule {
        let Some(parent) = parent else { return no(PARENT_UNKNOWN) };
        if parent.pid <= 1 {
            return no(PARENT_SYSTEM);
        }
        if parent.class == Class::Overterm {
            return no(PARENT_OVERTERM);
        }
        if parent.stopped.is_some() && parent.users.are_all(self.user) {
            return no(PARENT_STOPPED);
        }
        self.rule(Verb::Stop, parent, None)
    }

    /// Always asked. To a terraform write nothing but INT.
    fn send(self, signal: Signal, target: &Target) -> Rule {
        if target.class == Class::PaneSession {
            return match signal {
                Signal::Stop => Rule::route(Route::SuspendTab),
                Signal::Continue => self.rule(Verb::Resume, target, None).always_asked(),
                _ => Rule::route(Route::ClosePane),
            };
        }
        let refused = of_owner(Verb::Send(signal), target).or_else(|| self.never(target));
        if let Some(refused) = refused {
            return refused;
        }
        if target.is_terraform() {
            return match signal {
                Signal::Interrupt => interrupt(target),
                Signal::Kill => no(TERRAFORM_KILL),
                _ => no(TERRAFORM_ONLY),
            };
        }
        match signal {
            Signal::Kill => force_quit(target),
            Signal::Terminate => stop(target),
            Signal::Stop => suspend(target).always_asked(),
            Signal::Continue => resume(target).always_asked(),
            Signal::Interrupt if target.class == Class::Agent => interrupt_turn(target),
            Signal::Interrupt if target.interrupts_pane() => interrupt(target),
            Signal::Interrupt => Rule::critical(Action::Signal(signal), target.is_release()),
            Signal::HangUp | Signal::Quit | Signal::User1 | Signal::User2 => {
                let is_critical = target.class == Class::Agent || target.is_release();
                Rule::critical(Action::Signal(signal), is_critical)
            }
        }
    }

    /// Why one of a tree is left out when the tree is stopped: it is to be
    /// picked alone, or not at all.
    pub fn bulk_refusal(self, member: &Target) -> Option<&'static str> {
        if member.is_terraform() {
            return Some("a terraform write: Interrupt it alone");
        }
        if member.pid <= 1 || !member.users.are_all(self.user) {
            return Some("not yours alone");
        }
        if member.is_zombie {
            return Some("it has ended");
        }
        match member.class {
            Class::PaneSession => Some("the pane’s shell"),
            Class::Agent => Some("an agent: Stop Agent… alone"),
            Class::Overterm | Class::AnotherOverterm | Class::Helper(_) => Some("Overterm’s own"),
            Class::Engine => Some("Docker’s engine"),
            Class::System => Some("part of the system"),
            _ if member.is_of_app() => Some("an app: Quit… it alone"),
            _ if member.is_detached => Some("it chose to outlive its terminal: stop it alone"),
            _ => None,
        }
    }

    /// What one of a group is, if no signal to the group may reach it: a group
    /// can't leave one out, so it is refused whole.
    pub fn group_blocker(self, member: &Target) -> Option<&'static str> {
        if member.pid <= 1 {
            return Some("part of the system");
        }
        if member.is_terraform() {
            return Some("a terraform write");
        }
        if !member.users.are_all(self.user) {
            return Some("another user’s process");
        }
        match member.class {
            Class::PaneSession => Some("the pane’s shell"),
            Class::Agent => Some("an agent"),
            Class::Overterm | Class::AnotherOverterm | Class::Helper(_) => Some("Overterm’s own"),
            Class::Engine => Some("Docker’s engine"),
            Class::System => Some("part of the system"),
            _ if member.is_of_app() => Some("an app"),
            _ if member.is_detached => Some("a process that chose to outlive its terminal"),
            _ => None,
        }
    }
}

fn of_system(target: &Target) -> &'static str {
    if target.pid <= 1 { SYSTEM } else { DAEMON }
}

/// Those that somebody else has the verb of.
fn of_owner(verb: Verb, target: &Target) -> Option<Rule> {
    let stops = matches!(verb, Verb::Stop | Verb::FreePort);
    Some(match target.class {
        Class::Container if stops => Rule::route(Route::StopContainer),
        Class::Container => no(CONTAINER),
        Class::Overterm => no(OVERTERM),
        Class::AnotherOverterm => no(ANOTHER_OVERTERM),
        Class::Helper(helper) if stops || verb == Verb::Interrupt => of_helper(helper),
        Class::Helper(Helper::KubectlProxy) => no(KUBECTL_PROXY),
        Class::Helper(_) => no(HELPER),
        Class::PaneSession => match verb {
            Verb::Stop | Verb::Interrupt | Verb::ForceQuit | Verb::StopTree => {
                Rule::route(Route::ClosePane)
            }
            Verb::Suspend => Rule::Route { route: Route::SuspendTab, asks: false },
            Verb::Resume if target.stopped.is_none() => no(NOT_STOPPED),
            Verb::Resume => Rule::Route { route: Route::ResumeTab, asks: false },
            _ => no(PANE_SESSION),
        },
        Class::Engine if verb == Verb::FreePort => Rule::route(Route::StopContainer),
        Class::Engine => no(ENGINE),
        Class::System => no(of_system(target)),
        _ => return None,
    })
}

fn of_helper(helper: Helper) -> Rule {
    match helper {
        Helper::Forward => Rule::route(Route::StopForward),
        Helper::Tunnel => Rule::route(Route::Disconnect),
        Helper::LanguageServer => Rule::route(Route::RestartLanguageServer),
        Helper::TerraformRun => Rule::route(Route::StopTerraformRun),
        Helper::KubectlProxy => no(KUBECTL_PROXY),
        Helper::Other => no(HELPER),
    }
}

fn stop_agent() -> Rule {
    Rule::critical(Action::Signal(Signal::Terminate), true)
}

fn stop(target: &Target) -> Rule {
    if target.is_terraform() {
        return interrupt(target);
    }
    if target.class == Class::Agent {
        return stop_agent();
    }
    if target.is_app {
        return Rule::asked(Action::QuitApp);
    }
    Rule::critical(Action::Signal(Signal::Terminate), target.is_release())
}

/// For a pane's foreground job; for a terraform write wherever it runs, whose
/// providers are in its group.
fn interrupt(target: &Target) -> Rule {
    if target.is_terraform() {
        return Rule::asked(if target.interrupts_pane() {
            Action::InterruptPane
        } else if target.leads_group && target.group_holds.is_none() {
            Action::SignalGroup(Signal::Interrupt)
        } else {
            Action::Signal(Signal::Interrupt)
        });
    }
    match target.class {
        Class::Agent => interrupt_turn(target),
        _ if target.is_app => no(APP_INTERRUPT),
        Class::PaneJob if !target.in_foreground => no(NOT_FOREGROUND),
        Class::PaneJob if target.group_holds_agent => no(GROUP_HOLDS_AGENT),
        Class::PaneJob => Rule::critical(Action::InterruptPane, target.is_release()),
        Class::AgentChild => no(UNDER_AGENT),
        _ => no(NO_PANE),
    }
}

fn interrupt_turn(target: &Target) -> Rule {
    if target.class != Class::Agent {
        return no(NOT_AN_AGENT);
    }
    if !target.in_foreground {
        return no(AGENT_NOT_FOREGROUND);
    }
    Rule::asked(Action::InterruptPane)
}

fn force_quit(target: &Target) -> Rule {
    if target.is_terraform() {
        return no(TERRAFORM_KILL);
    }
    let action = if target.is_app { Action::ForceQuitApp } else { Action::Signal(Signal::Kill) };
    Rule::critical(action, true)
}

fn stop_tree(target: &Target) -> Rule {
    if target.is_terraform() {
        return no(TERRAFORM_BULK);
    }
    if target.is_app {
        return no(APP_BULK);
    }
    let is_critical = target.class == Class::Agent || target.is_release();
    Rule::critical(Action::SignalTree(Signal::Terminate), is_critical)
}

/// Only where the group says more than the tree.
fn stop_group(target: &Target) -> Rule {
    if target.is_terraform() {
        return no(TERRAFORM_BULK);
    }
    if target.is_app {
        return no(APP_BULK);
    }
    if target.class == Class::Agent {
        return no(GROUP_IS_AGENTS);
    }
    if !target.leads_group {
        return no(NOT_LEADER);
    }
    if let Some(holds) = target.group_holds {
        let why = format!("Its process group holds {holds}: no group Stop reaches it.");
        return Rule::Refused(why.into());
    }
    if !target.group_beyond_tree {
        return no(GROUP_IS_TREE);
    }
    Rule::critical(Action::SignalGroup(Signal::Terminate), target.is_release())
}

fn suspend(target: &Target) -> Rule {
    if target.is_terraform() {
        return no(TERRAFORM_SUSPEND);
    }
    if target.stopped.is_some() {
        return no(ALREADY_STOPPED);
    }
    if matches!(target.class, Class::PaneJob | Class::Agent) {
        return Rule::Route { route: Route::SuspendPane, asks: false };
    }
    let asks = target.is_of_app() || target.is_release();
    Rule::Allowed { action: Action::Suspend, asks, is_critical: false }
}

fn resume(target: &Target) -> Rule {
    match target.stopped {
        None => no(NOT_STOPPED),
        Some(Stopper::Debugger) => no(TRACED),
        Some(Stopper::JobControl) => no(JOB_CONTROL),
        Some(Stopper::Unknown) => no(NOT_STOPPED_HERE),
        Some(Stopper::SuspendTab) => Rule::Route { route: Route::ResumeTab, asks: false },
        Some(Stopper::Activity) => {
            Rule::Allowed { action: Action::Resume, asks: target.is_of_app(), is_critical: false }
        }
    }
}

#[cfg(test)]
mod tests;
