//! Every verb over every kind of process.

use super::*;

const ME: User = User(501);
const MAC: Policy = Policy { os: Os::Mac, user: ME };

fn of(class: Class) -> Target {
    Target::new(class, 4242, Users::all(ME))
}

fn root(class: Class, pid: u32) -> Target {
    Target::new(class, pid, Users::all(User::ROOT))
}

/// Run by the person as `effective`.
fn setuid(effective: User, real: User, saved: User) -> Target {
    Target::new(Class::PaneJob, 4300, Users { effective, real, saved })
}

fn foreground(target: Target) -> Target {
    Target { in_foreground: true, ..target }
}

fn with_agent(target: Target) -> Target {
    Target { group_holds_agent: true, ..target }
}

fn terraform(target: Target) -> Target {
    Target { write: Some(Write::Terraform("terraform apply".into())), ..target }
}

fn release(target: Target) -> Target {
    Target { write: Some(Write::Release("helm upgrade".into())), ..target }
}

fn detached(target: Target) -> Target {
    Target { is_detached: true, ..target }
}

fn app(target: Target) -> Target {
    Target { is_app: true, ..target }
}

fn stopped(stopper: Stopper) -> Target {
    Target { stopped: Some(stopper), ..of(Class::Elsewhere) }
}

fn rule(verb: Verb, target: &Target) -> Rule {
    MAC.rule(verb, target, None)
}

const INTERRUPT: Rule =
    Rule::Allowed { action: Action::InterruptPane, asks: true, is_critical: false };
const INTERRUPT_ALONE: Rule =
    Rule::Allowed { action: Action::Signal(Signal::Interrupt), asks: true, is_critical: false };
const STOP: Rule =
    Rule::Allowed { action: Action::Signal(Signal::Terminate), asks: true, is_critical: false };
const STOP_GRAVELY: Rule =
    Rule::Allowed { action: Action::Signal(Signal::Terminate), asks: true, is_critical: true };
const KILL: Rule =
    Rule::Allowed { action: Action::Signal(Signal::Kill), asks: true, is_critical: true };

fn asked(route: Route) -> Rule {
    Rule::Route { route, asks: true }
}

/// Everything there is, with what makes a difference.
fn everything() -> Vec<(&'static str, Target)> {
    let mut all = vec![
        ("job", of(Class::PaneJob)),
        ("foreground job", foreground(of(Class::PaneJob))),
        ("agent", with_agent(foreground(of(Class::Agent)))),
        ("agent's child", with_agent(of(Class::AgentChild))),
        ("left its terminal", of(Class::LeftTerminal)),
        ("left behind", of(Class::LeftBehind)),
        ("elsewhere", of(Class::Elsewhere)),
        ("terraform", foreground(terraform(of(Class::PaneJob)))),
        ("helm", release(of(Class::Elsewhere))),
        ("detached", detached(of(Class::PaneJob))),
        ("app", app(of(Class::Elsewhere))),
        ("another Overterm", of(Class::AnotherOverterm)),
        ("Overterm", of(Class::Overterm)),
        ("engine", of(Class::Engine)),
        ("system", of(Class::System)),
        ("pane's shell", foreground(of(Class::PaneSession))),
        ("login", Target { users: setuid(User::ROOT, ME, ME).users, ..of(Class::PaneSession) }),
        ("container", Target { pid: 0, ..of(Class::Container) }),
        ("the first process", root(Class::System, 1)),
        ("root's", root(Class::Elsewhere, 4301)),
        ("setuid", setuid(User::ROOT, ME, User::ROOT)),
        ("zombie", Target { is_zombie: true, ..of(Class::PaneJob) }),
        ("suspended", stopped(Stopper::Activity)),
        ("backgrounded", Target { is_backgrounded: true, ..of(Class::Elsewhere) }),
    ];
    all.extend(Helper::ALL.map(|helper| ("helper", of(Class::Helper(helper)))));
    all
}

#[test]
fn what_a_port_pill_ends() {
    let job = || foreground(of(Class::PaneJob));
    for (what, target, expected) in [
        ("the foreground job", job(), INTERRUPT),
        ("another job", of(Class::PaneJob), STOP),
        ("one that left", of(Class::LeftTerminal), STOP),
        ("one that left, never typed at", foreground(of(Class::LeftTerminal)), STOP),
        ("one with an agent in its group", with_agent(job()), STOP),
        ("an agent's child", foreground(of(Class::AgentChild)), STOP),
        ("the agent", foreground(of(Class::Agent)), STOP_GRAVELY),
        ("terraform as the job", terraform(job()), INTERRUPT),
        ("terraform in the background", terraform(of(Class::PaneJob)), INTERRUPT_ALONE),
        ("terraform of an agent", with_agent(terraform(job())), INTERRUPT_ALONE),
        ("terraform that left", terraform(of(Class::LeftTerminal)), INTERRUPT_ALONE),
        ("terraform, detached", detached(terraform(of(Class::PaneJob))), INTERRUPT_ALONE),
        ("terraform in an app", app(terraform(of(Class::PaneJob))), INTERRUPT_ALONE),
        ("helm in the background", release(of(Class::PaneJob)), STOP_GRAVELY),
        ("helm of an agent", release(of(Class::AgentChild)), STOP_GRAVELY),
        ("helm that left", release(of(Class::LeftTerminal)), STOP_GRAVELY),
        ("the shell", foreground(of(Class::PaneSession)), asked(Route::ClosePane)),
        ("a container", of(Class::Container), asked(Route::StopContainer)),
        ("a forward", of(Class::Helper(Helper::Forward)), asked(Route::StopForward)),
        ("a tunnel", of(Class::Helper(Helper::Tunnel)), asked(Route::Disconnect)),
        (
            "a language server",
            of(Class::Helper(Helper::LanguageServer)),
            asked(Route::RestartLanguageServer),
        ),
        (
            "Overterm's terraform",
            terraform(of(Class::Helper(Helper::TerraformRun))),
            asked(Route::StopTerraformRun),
        ),
        ("a proxy", of(Class::Helper(Helper::KubectlProxy)), no(words::KUBECTL_PROXY)),
        ("a helper", of(Class::Helper(Helper::Other)), no(words::HELPER)),
        ("Overterm", of(Class::Overterm), no(words::OVERTERM)),
        ("what outlives its terminal", detached(job()), no(words::DETACHED)),
        ("an app", app(of(Class::PaneJob)), no(words::APP)),
        ("an app that is helm", app(release(of(Class::PaneJob))), no(words::APP)),
        ("a zombie", Target { is_zombie: true, ..job() }, no(words::ENDED)),
        ("pid 0", Target { pid: 0, ..job() }, no(words::SYSTEM)),
        ("pid 1", Target { pid: 1, ..job() }, no(words::SYSTEM)),
    ] {
        assert_eq!(rule(Verb::Free, &target), expected, "{what}");
    }
    let typed = Rule::Allowed { action: Action::InterruptPane, asks: true, is_critical: true };
    assert_eq!(rule(Verb::Free, &release(job())), typed);
}

#[test]
fn only_what_is_the_persons_alone() {
    let other = User(502);
    for (target, begins) in [
        (setuid(User::ROOT, ME, User::ROOT), "It runs as root — a setuid program you started"),
        (setuid(User::ROOT, User::ROOT, User::ROOT), "Owned by root"),
        (setuid(other, other, other), "Owned by another user"),
        // For now only, which the effective user alone wouldn't tell.
        (setuid(ME, ME, User::ROOT), "A setuid program you started, running as you for now"),
        (setuid(ME, User::ROOT, User::ROOT), "Root’s, running as you for now"),
        (setuid(ME, User::ROOT, ME), "Root’s, running as you for now"),
        (setuid(ME, other, ME), "Another user’s, running as you for now"),
    ] {
        for target in [target.clone(), terraform(target.clone()), release(target)] {
            for verb in Verb::all().filter(|verb| *verb != Verb::StopParent) {
                let rule = rule(verb, &target);
                assert!(rule.refusal().is_some_and(|why| why.starts_with(begins)), "{verb:?}");
            }
        }
    }
}

#[test]
fn whatever_ends_something_asks() {
    for os in [Os::Mac, Os::Linux, Os::Windows] {
        let policy = Policy { os, user: ME };
        for verb in Verb::all() {
            for (what, target) in everything() {
                match policy.rule(verb, &target, Some(&target)) {
                    Rule::Refused(why) => assert!(!why.is_empty()),
                    Rule::Route { route, asks } => {
                        let is_quiet = matches!(
                            route,
                            Route::SuspendTab | Route::ResumeTab | Route::SuspendPane
                        );
                        assert!(asks || is_quiet, "{verb:?} {what}");
                        assert!(asks || !matches!(verb, Verb::Send(_)), "{verb:?} {what}");
                    }
                    Rule::Allowed { action, asks, is_critical } => {
                        let is_quiet = matches!(
                            action,
                            Action::Suspend
                                | Action::Resume
                                | Action::Background
                                | Action::NormalPriority
                        ) && !matches!(verb, Verb::Send(_));
                        assert!(asks || is_quiet, "{verb:?} {what}");
                        let kills = matches!(
                            action,
                            Action::Signal(Signal::Kill)
                                | Action::SignalTree(Signal::Kill)
                                | Action::ForceQuitApp
                        );
                        assert!(is_critical || !kills, "{verb:?} {what}");
                        // Never to these, by any verb.
                        assert!(
                            matches!(
                                target.class,
                                Class::PaneJob
                                    | Class::Agent
                                    | Class::AgentChild
                                    | Class::LeftTerminal
                                    | Class::LeftBehind
                                    | Class::Elsewhere
                            ) && target.pid > 1
                                && target.users.are_all(ME)
                                && !target.is_zombie,
                            "{verb:?} {what}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn stop_by_what_it_is() {
    for (target, expected) in [
        (of(Class::PaneJob), STOP),
        (of(Class::LeftTerminal), STOP),
        (detached(of(Class::Elsewhere)), STOP),
        (of(Class::Agent), STOP_GRAVELY),
        (release(of(Class::Elsewhere)), STOP_GRAVELY),
        (app(of(Class::Elsewhere)), Rule::asked(Action::QuitApp)),
        (of(Class::PaneSession), asked(Route::ClosePane)),
        (of(Class::Container), asked(Route::StopContainer)),
        (of(Class::Engine), no(words::ENGINE)),
        (of(Class::System), no(words::DAEMON)),
        (of(Class::AnotherOverterm), no(words::ANOTHER_OVERTERM)),
    ] {
        assert_eq!(rule(Verb::Stop, &target), expected);
    }
}

#[test]
fn interrupt_is_for_a_panes_foreground_job() {
    let gravely = Rule::critical(Action::InterruptPane, true);
    for (target, expected) in [
        (foreground(of(Class::PaneJob)), INTERRUPT),
        (of(Class::PaneJob), no(words::NOT_FOREGROUND)),
        (with_agent(foreground(of(Class::PaneJob))), no(words::GROUP_HOLDS_AGENT)),
        (foreground(of(Class::AgentChild)), no(words::UNDER_AGENT)),
        (foreground(of(Class::LeftTerminal)), no(words::NO_PANE)),
        (foreground(of(Class::LeftBehind)), no(words::NO_PANE)),
        (foreground(of(Class::Elsewhere)), no(words::NO_PANE)),
        (app(of(Class::Elsewhere)), no(words::APP_INTERRUPT)),
        (foreground(release(of(Class::PaneJob))), gravely),
        (foreground(of(Class::Agent)), INTERRUPT),
        (of(Class::Agent), no(words::AGENT_NOT_FOREGROUND)),
    ] {
        assert_eq!(rule(Verb::Interrupt, &target), expected);
    }
}

#[test]
fn an_agent_has_two_verbs_of_its_own() {
    let agent = foreground(of(Class::Agent));
    assert_eq!(rule(Verb::InterruptTurn, &agent), INTERRUPT);
    assert_eq!(rule(Verb::InterruptTurn, &of(Class::Agent)), no(words::AGENT_NOT_FOREGROUND));
    assert_eq!(rule(Verb::StopAgent, &agent), STOP_GRAVELY);
    for class in [Class::PaneJob, Class::AgentChild, Class::Elsewhere] {
        assert_eq!(rule(Verb::InterruptTurn, &foreground(of(class))), no(words::NOT_AN_AGENT));
        assert_eq!(rule(Verb::StopAgent, &of(class)), no(words::NOT_AN_AGENT));
    }
}

#[test]
fn force_quit_never_reaches_a_terraform_write() {
    for class in
        [Class::PaneJob, Class::Agent, Class::AgentChild, Class::LeftTerminal, Class::Elsewhere]
    {
        assert_eq!(rule(Verb::ForceQuit, &of(class)), KILL);
    }
    let app = app(of(Class::Elsewhere));
    assert_eq!(rule(Verb::ForceQuit, &app), Rule::critical(Action::ForceQuitApp, true));
    assert_eq!(rule(Verb::ForceQuit, &terraform(of(Class::PaneJob))), no(words::TERRAFORM_KILL));
    assert_eq!(rule(Verb::ForceQuit, &of(Class::PaneSession)), asked(Route::ClosePane));
}

#[test]
fn a_terraform_write_is_only_ever_interrupted() {
    let pane = foreground(terraform(of(Class::PaneJob)));
    let elsewhere = terraform(of(Class::Elsewhere));
    let of_agent = with_agent(foreground(terraform(of(Class::AgentChild))));
    let int = Verb::Send(Signal::Interrupt);
    for verb in [Verb::Stop, Verb::Interrupt, Verb::FreePort, int] {
        assert_eq!(rule(verb, &pane), INTERRUPT, "{verb:?}");
        assert_eq!(rule(verb, &elsewhere), INTERRUPT_ALONE, "{verb:?}");
        assert_eq!(rule(verb, &of_agent), INTERRUPT_ALONE, "{verb:?}");
    }
    for signal in Signal::ALL.into_iter().filter(|signal| *signal != Signal::Interrupt) {
        assert!(rule(Verb::Send(signal), &pane).refusal().is_some(), "{signal:?}");
    }
    for verb in [
        Verb::ForceQuit,
        Verb::StopTree,
        Verb::StopGroup,
        Verb::Suspend,
        Verb::Background,
        Verb::LowerPriority,
    ] {
        assert!(rule(verb, &elsewhere).refusal().is_some(), "{verb:?}");
    }
    // Its providers are in the group it leads.
    let mut leader = Target { leads_group: true, ..elsewhere };
    let group = Rule::asked(Action::SignalGroup(Signal::Interrupt));
    for verb in [Verb::Stop, Verb::Interrupt, int] {
        assert_eq!(rule(verb, &leader), group, "{verb:?}");
    }
    leader.group_holds = Some("an agent");
    assert_eq!(rule(Verb::Interrupt, &leader), INTERRUPT_ALONE);
    assert_eq!(rule(Verb::Interrupt, &Target { leads_group: true, ..pane }), INTERRUPT);
}

#[test]
fn a_signal_goes_by_the_rule_of_its_verb() {
    let job = foreground(of(Class::PaneJob));
    let elsewhere = of(Class::Elsewhere);
    let shell = of(Class::PaneSession);
    for (signal, target, expected) in [
        (Signal::Kill, &job, KILL),
        (Signal::Terminate, &job, STOP),
        (Signal::Interrupt, &job, INTERRUPT),
        (Signal::Interrupt, &elsewhere, INTERRUPT_ALONE),
        (Signal::Interrupt, &foreground(of(Class::Agent)), INTERRUPT),
        (Signal::Terminate, &of(Class::Agent), STOP_GRAVELY),
        (Signal::Stop, &elsewhere, Rule::asked(Action::Suspend)),
        (Signal::Stop, &job, asked(Route::SuspendPane)),
        (Signal::Continue, &stopped(Stopper::Activity), Rule::asked(Action::Resume)),
        (Signal::Continue, &stopped(Stopper::JobControl), no(words::JOB_CONTROL)),
        (Signal::HangUp, &elsewhere, Rule::asked(Action::Signal(Signal::HangUp))),
        (Signal::User1, &elsewhere, Rule::asked(Action::Signal(Signal::User1))),
        (Signal::HangUp, &shell, asked(Route::ClosePane)),
        (Signal::Stop, &shell, asked(Route::SuspendTab)),
        (Signal::HangUp, &of(Class::Helper(Helper::Forward)), no(words::HELPER)),
    ] {
        assert_eq!(rule(Verb::Send(signal), target), expected, "{signal:?}");
    }
}

#[test]
fn what_no_bulk_and_no_group_reaches() {
    for (member, alone, in_group) in [
        (terraform(of(Class::PaneJob)), "a terraform write: Interrupt", "a terraform write"),
        (detached(of(Class::PaneJob)), "it chose to outlive", "a process that chose to outlive"),
        (app(of(Class::Elsewhere)), "an app", "an app"),
        (Target { in_app: true, ..of(Class::Elsewhere) }, "an app", "an app"),
        (root(Class::Elsewhere, 9), "not yours", "another user’s process"),
        (root(Class::Elsewhere, 1), "not yours", "part of the system"),
        (of(Class::Agent), "an agent: Stop Agent…", "an agent"),
        (of(Class::PaneSession), "the pane’s shell", "the pane’s shell"),
        (of(Class::Helper(Helper::Other)), "Overterm’s own", "Overterm’s own"),
        (of(Class::AnotherOverterm), "Overterm’s own", "Overterm’s own"),
        (of(Class::Engine), "Docker’s engine", "Docker’s engine"),
        (of(Class::System), "part of the system", "part of the system"),
    ] {
        assert!(MAC.bulk_refusal(&member).is_some_and(|why| why.starts_with(alone)), "{alone}");
        let holds = MAC.group_blocker(&member);
        assert!(holds.is_some_and(|holds| holds.starts_with(in_group)), "{in_group}");
        let leader = Target {
            leads_group: true,
            group_beyond_tree: true,
            group_holds: holds,
            ..of(Class::PaneJob)
        };
        let refused = rule(Verb::StopGroup, &leader);
        assert!(refused.refusal().is_some_and(|why| why.contains(in_group)));
    }
    for class in [Class::PaneJob, Class::AgentChild, Class::LeftTerminal, Class::Elsewhere] {
        assert_eq!((MAC.bulk_refusal(&of(class)), MAC.group_blocker(&of(class))), (None, None));
    }
    let tree = |is_critical| Rule::critical(Action::SignalTree(Signal::Terminate), is_critical);
    assert_eq!(rule(Verb::StopTree, &of(Class::PaneJob)), tree(false));
    assert_eq!(rule(Verb::StopTree, &of(Class::Agent)), tree(true));
    assert_eq!(rule(Verb::StopTree, &app(of(Class::Elsewhere))), no(words::APP_BULK));
    let mut leader = of(Class::PaneJob);
    assert_eq!(rule(Verb::StopGroup, &leader), no(words::NOT_LEADER));
    leader.leads_group = true;
    assert_eq!(rule(Verb::StopGroup, &leader), no(words::GROUP_IS_TREE));
    leader.group_beyond_tree = true;
    let group = Rule::asked(Action::SignalGroup(Signal::Terminate));
    assert_eq!(rule(Verb::StopGroup, &leader), group);
}

#[test]
fn a_parents_own_kind_decides() {
    let zombie = Target { is_zombie: true, ..of(Class::PaneJob) };
    let sleeping = Target { class: Class::PaneJob, ..stopped(Stopper::JobControl) };
    for (parent, expected) in [
        (None, no(words::PARENT_UNKNOWN)),
        (Some(of(Class::PaneSession)), asked(Route::ClosePane)),
        (Some(of(Class::Agent)), STOP_GRAVELY),
        (Some(of(Class::PaneJob)), STOP),
        (Some(of(Class::Overterm)), no(words::PARENT_OVERTERM)),
        (Some(root(Class::System, 1)), no(words::PARENT_SYSTEM)),
        (Some(sleeping), no(words::PARENT_STOPPED)),
    ] {
        assert_eq!(MAC.rule(Verb::StopParent, &zombie, parent.as_ref()), expected);
    }
    let roots = root(Class::Elsewhere, 50);
    assert!(MAC.rule(Verb::StopParent, &zombie, Some(&roots)).refusal().is_some());
    assert_eq!(rule(Verb::Stop, &zombie), no(words::ENDED));
}

#[test]
fn only_what_was_suspended_here_goes_on() {
    let suspend = |asks| Rule::Allowed { action: Action::Suspend, asks, is_critical: false };
    let quiet = |route| Rule::Route { route, asks: false };
    assert_eq!(rule(Verb::Suspend, &of(Class::PaneJob)), quiet(Route::SuspendPane));
    assert_eq!(rule(Verb::Suspend, &of(Class::AgentChild)), suspend(false));
    assert_eq!(rule(Verb::Suspend, &app(of(Class::Elsewhere))), suspend(true));
    assert_eq!(rule(Verb::Suspend, &release(of(Class::Elsewhere))), suspend(true));
    assert_eq!(rule(Verb::Suspend, &of(Class::PaneSession)), quiet(Route::SuspendTab));
    assert_eq!(rule(Verb::Suspend, &stopped(Stopper::Activity)), no(words::ALREADY_STOPPED));
    assert_eq!(rule(Verb::Resume, &of(Class::Elsewhere)), no(words::NOT_STOPPED));
    for (stopper, expected) in [
        (Stopper::Activity, Rule::at_once(Action::Resume)),
        (Stopper::SuspendTab, quiet(Route::ResumeTab)),
        (Stopper::JobControl, no(words::JOB_CONTROL)),
        (Stopper::Debugger, no(words::TRACED)),
        (Stopper::Unknown, no(words::NOT_STOPPED_HERE)),
    ] {
        assert_eq!(rule(Verb::Resume, &stopped(stopper)), expected);
    }
}

#[test]
fn how_eagerly_it_runs() {
    let job = of(Class::PaneJob);
    let there = Target { is_backgrounded: true, ..job.clone() };
    assert_eq!(rule(Verb::Background, &job), Rule::at_once(Action::Background));
    assert_eq!(rule(Verb::RunNormally, &job), no(words::NOT_BACKGROUNDED));
    assert_eq!(rule(Verb::RunNormally, &there), Rule::at_once(Action::NormalPriority));
    assert_eq!(rule(Verb::LowerPriority, &job), Rule::asked(Action::LowerPriority));
    let linux = Policy { os: Os::Linux, user: ME };
    assert_eq!(linux.rule(Verb::Background, &job, None), no(words::NO_WAY_BACK));
    assert_eq!(linux.rule(Verb::LowerPriority, &job, None), Rule::asked(Action::LowerPriority));
}

#[test]
fn a_port_freed_on_the_page() {
    for (target, expected) in [
        (foreground(of(Class::PaneJob)), INTERRUPT),
        (of(Class::PaneJob), STOP),
        (detached(of(Class::PaneJob)), STOP),
        (app(of(Class::Elsewhere)), Rule::asked(Action::QuitApp)),
        (of(Class::Agent), STOP_GRAVELY),
        (of(Class::Engine), asked(Route::StopContainer)),
    ] {
        assert_eq!(rule(Verb::FreePort, &target), expected);
    }
}

#[test]
fn windows_ends_but_doesnt_signal() {
    let windows = Policy { os: Os::Windows, user: ME };
    let rule = |verb, target: &Target| windows.rule(verb, target, None);
    let job = of(Class::PaneJob);
    assert_eq!(rule(Verb::Free, &foreground(of(Class::PaneJob))), INTERRUPT);
    assert_eq!(rule(Verb::Free, &job), KILL, "and it is said that nothing can be saved");
    assert_eq!(rule(Verb::Stop, &job), KILL);
    let tree = Rule::critical(Action::SignalTree(Signal::Kill), true);
    assert_eq!(rule(Verb::StopTree, &job), tree);
    assert_eq!(rule(Verb::Stop, &app(of(Class::Elsewhere))), Rule::asked(Action::QuitApp));
    for verb in [Verb::Suspend, Verb::Send(Signal::HangUp), Verb::Send(Signal::Stop)] {
        assert!(rule(verb, &of(Class::Elsewhere)).refusal().is_some(), "{verb:?}");
    }
    // It is never ended halfway.
    for verb in Verb::all().filter(|verb| *verb != Verb::StopParent) {
        let rule = rule(verb, &terraform(of(Class::PaneJob)));
        assert!(rule.refusal().is_some(), "{verb:?} {rule:?}");
    }
}

/// One key for all of them, and it never does more harm than it has to.
#[test]
fn what_ends_each_with_the_least_harm() {
    let job = || foreground(of(Class::PaneJob));
    for (what, target, verb, expected) in [
        ("the foreground job", job(), Verb::Interrupt, INTERRUPT),
        ("a job in the background", of(Class::PaneJob), Verb::Stop, STOP),
        ("one with an agent in its group", with_agent(job()), Verb::Stop, STOP),
        ("the agent", with_agent(foreground(of(Class::Agent))), Verb::StopAgent, STOP_GRAVELY),
        (
            "terraform out of sight",
            terraform(of(Class::Elsewhere)),
            Verb::Interrupt,
            INTERRUPT_ALONE,
        ),
        (
            "the pane's shell",
            foreground(of(Class::PaneSession)),
            Verb::Stop,
            asked(Route::ClosePane),
        ),
    ] {
        assert_eq!(Verb::to_stop(&target), verb, "{what}");
        assert_eq!(rule(verb, &target), expected, "{what}");
    }
}
