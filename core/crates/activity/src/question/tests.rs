//! A process read, what the policy says of it, and what the person is asked.

use super::*;
use crate::context::Context;
use crate::made::{Computer, ME, Program, Readings, one_pane};
use crate::owner::Owners;
use crate::policy::{Policy, Target};
use crate::process::Status;
use crate::subject::{Known, Reader};

struct Page {
    computer: Computer,
    context: Context,
    known: Known,
}

impl Page {
    fn new() -> Self {
        let (computer, context) = one_pane(Os::Mac);
        Self { computer, context, known: Known::default() }
    }

    /// A job of the pane, while `foreground` has the keyboard.
    fn job(&self, pid: u32, parent: u32, group: u32, foreground: u32, words: &str) -> Id {
        let name = words.split(' ').next().unwrap();
        let mut program = Program::new(pid, parent, name).words(words).on(3).group(group);
        program.process.terminal_group = Some(foreground);
        self.computer.add(program)
    }

    /// One outside every tab.
    fn elsewhere(&self, pid: u32, parent: u32, words: &str) -> Id {
        let name = words.split(' ').next().unwrap();
        self.computer.add(Program::new(pid, parent, name).words(words).group(1_183))
    }

    fn stop(&self, id: Id) {
        self.computer.update(id.pid, |program| program.process.status = Status::Stopped);
    }

    fn subject(&self, id: Id) -> Subject {
        let snapshot = Readings::of(&self.computer).everything(&self.context);
        let owners = Owners::of(&snapshot, &self.context);
        let reader = Reader::new(&snapshot, &owners, &self.context, &self.known);
        reader.subject(id).expect("it runs")
    }
}

fn rule(verb: Verb, target: &Target) -> Rule {
    Policy { os: Os::Mac, user: ME }.rule(verb, target, None)
}

fn questions() -> Questions {
    Questions { os: Os::Mac, zone: TimeZone::UTC }
}

fn asked(verb: Verb, subject: &Subject) -> Question {
    let rule = rule(verb, &subject.target);
    let question = questions().of(verb, &rule, subject, None, Closes::Pane);
    question.unwrap_or_else(|| panic!("{verb:?} isn't asked: {rule:?}"))
}

fn says(question: &Question, text: &str) {
    assert!(question.detail.contains(text), "{:?} isn't in\n{}", text, question.detail);
}

fn pids<'a>(members: impl Iterator<Item = &'a Member>) -> Vec<u32> {
    members.map(|member| member.aim.id.pid).collect()
}

#[test]
fn the_shell_the_jobs_and_overterm_are_told_apart() {
    let page = Page::new();
    let server = page.subject(page.job(1_102, 1_101, 1_102, 1_102, "acme-dev"));
    assert_eq!((server.target.class, server.target.in_foreground), (Class::PaneJob, true));
    assert_eq!(server.pane.as_deref(), Some("pane-a"));
    let worker = page.subject(page.job(1_103, 1_101, 1_103, 1_102, "acme-worker"));
    assert!(!worker.target.in_foreground);
    let interrupt = rule(Verb::Interrupt, &worker.target);
    assert_eq!(interrupt.refusal(), Some(words::NOT_FOREGROUND));
    let class = |pid: u32| page.subject(Id::new(pid, u64::from(pid) * 1_000)).target.class;
    assert_eq!(class(1_101), Class::PaneSession);
    assert_eq!(class(1_100), Class::PaneSession);
    assert_eq!(class(1_000), Class::Overterm);
}

#[test]
fn an_agents_turn_is_interrupted_plainly_and_the_agent_stopped_gravely() {
    let page = Page::new();
    let agent = page.subject(page.job(1_110, 1_101, 1_110, 1_110, "claude"));
    assert_eq!((agent.target.class, agent.agent), (Class::Agent, Some(Agent::Claude)));
    let turn = asked(Verb::InterruptTurn, &agent);
    assert_eq!(turn.title, "Interrupt Claude’s turn?");
    assert!(!turn.is_critical);
    let stop = asked(Verb::StopAgent, &agent);
    assert_eq!((&*stop.button, stop.is_critical), ("Stop Agent", true));
    says(&stop, "claude --continue");
    let force = asked(Verb::ForceQuit, &agent);
    assert_eq!(force.title, "Force Quit “claude” (pid 1110)?");
    let child = page.subject(page.job(1_111, 1_110, 1_110, 1_110, "acme-mcp"));
    assert_eq!(child.target.class, Class::AgentChild);
    assert_eq!(rule(Verb::Interrupt, &child.target).refusal(), Some(words::UNDER_AGENT));
}

#[test]
fn a_tree_names_whom_it_leaves_out_and_who_may_start_one_again() {
    let page = Page::new();
    let supervisor = page.job(1_130, 1_101, 1_130, 1_101, "acme-supervisor");
    let server = page.job(1_131, 1_130, 1_130, 1_101, "acme-server");
    page.job(1_132, 1_131, 1_130, 1_101, "acme-worker");
    page.job(1_133, 1_131, 1_130, 1_101, "terraform apply");
    page.job(1_134, 1_101, 1_130, 1_101, "acme-sibling");
    let root = page.subject(supervisor);
    assert_eq!(pids(root.tree.iter()), [1_131, 1_132, 1_133]);
    assert_eq!(pids(root.stopped_with_it()), [1_131, 1_132]);
    assert!(root.target.leads_group && root.target.group_beyond_tree);
    assert_eq!(root.target.group_holds, Some("a terraform write"));
    assert!(rule(Verb::StopGroup, &root.target).refusal().is_some());
    let tree = asked(Verb::StopTree, &root);
    assert_eq!(tree.title, "Stop “acme-supervisor” (pid 1130) and its tree — 3 processes?");
    assert_eq!(tree.button, "Stop 3 Processes");
    says(&tree, "  pid 1133 terraform — a terraform write");
    says(&tree, "The command it equals: kill -TERM 1130 1131 1132");

    let child = page.subject(server);
    assert_eq!(child.supervisor, Some((1_130, "acme-supervisor".to_owned())));
    let stop = asked(Verb::Stop, &child);
    assert_eq!(stop.title, "Stop “acme-server” (pid 1131)?");
    assert!(!stop.is_critical);
    says(&stop, "“acme-supervisor” (pid 1130), its parent, may start it again");
    says(&stop, "Its 2 children keep running");
    says(&stop, "The command it equals: kill -TERM 1131");
}

#[test]
fn a_zombies_parent_is_stopped_under_its_own_rule() {
    let page = Page::new();
    let parent = page.job(1_140, 1_101, 1_140, 1_101, "acme-parent");
    let zombie = page.job(1_141, 1_140, 1_140, 1_101, "acme-child");
    page.computer.update(1_141, |program| program.process.status = Status::Zombie);
    let policy = Policy { os: Os::Mac, user: ME };
    let zombie = page.subject(zombie);
    assert_eq!(rule(Verb::Stop, &zombie.target).refusal(), Some(words::ENDED));
    assert_eq!(zombie.parent, Some(parent));
    let of_parent = policy.rule(Verb::StopParent, &zombie.target, zombie.parent_target.as_ref());
    let stop = Action::Signal(Signal::Terminate);
    assert_eq!(of_parent, Rule::Allowed { action: stop, asks: true, is_critical: false });
    let child = page.subject(parent);
    let of_shell = policy.rule(Verb::StopParent, &child.target, child.parent_target.as_ref());
    assert_eq!(of_shell, Rule::Route { route: Route::ClosePane, asks: true });
}

#[test]
fn who_stopped_a_process_is_known_only_where_overterm_did() {
    let mut page = Page::new();
    let job = page.job(1_150, 1_101, 1_150, 1_101, "acme-job");
    let daemon = page.elsewhere(1_182, 1, "acme-daemon");
    page.stop(job);
    page.stop(daemon);
    assert_eq!(page.subject(job).target.stopped, Some(Stopper::JobControl));
    let stopped = page.subject(daemon);
    assert_eq!(stopped.target.stopped, Some(Stopper::Unknown));
    assert_eq!(rule(Verb::Resume, &stopped.target).refusal(), Some(words::NOT_STOPPED_HERE));
    says(&asked(Verb::Stop, &stopped), "It is stopped: it is continued right after");
    page.known.suspended.insert(job);
    page.known.stopped.insert(daemon);
    assert_eq!(page.subject(job).target.stopped, Some(Stopper::SuspendTab));
    let kept = page.subject(daemon);
    assert_eq!(kept.target.stopped, Some(Stopper::Activity));
    let resume = Rule::Allowed { action: Action::Resume, asks: false, is_critical: false };
    assert_eq!(rule(Verb::Resume, &kept.target), resume);
}

#[test]
fn a_signal_says_what_it_does_to_the_one_it_goes_to() {
    let page = Page::new();
    let node = page.subject(page.job(1_160, 1_101, 1_160, 1_101, "node server.js"));
    let user = asked(Verb::Send(Signal::User1), &node);
    assert_eq!(user.title, "Send SIGUSR1 to “node” (pid 1160)?");
    says(&user, "127.0.0.1:9229");
    let kill = asked(Verb::ForceQuit, &node);
    assert_eq!((&*kill.button, kill.is_critical), ("Force Quit", true));
    says(&kill, "kill -KILL 1160");
    let (title, _) = questions().stop_first(&node);
    assert_eq!(title, "SIGKILL skips its cleanup: pid files, children. Stop it first?");
}

#[test]
fn an_app_is_asked_to_quit_and_a_helper_of_it_warned_about() {
    let mut page = Page::new();
    let app = page.elsewhere(1_190, 1, "Acme");
    let helper = page.elsewhere(1_191, 1_190, "Acme-Helper");
    let path = "/Applications/Acme.app/Contents/Frameworks/Acme Helper";
    page.computer.update(1_191, |program| program.path = Some(path.to_owned()));
    page.context.running_apps.insert(1_190, "Acme".to_owned());
    let app = page.subject(app);
    assert!(app.target.is_app);
    assert_eq!(rule(Verb::StopTree, &app.target).refusal(), Some(words::APP_BULK));
    let quit = asked(Verb::Stop, &app);
    assert_eq!((&*quit.title, &*quit.button), ("Quit “Acme” (pid 1190)?", "Quit"));
    assert_eq!(quit, asked(Verb::Send(Signal::Terminate), &app));
    says(&quit, "as its Quit menu item does");
    says(&quit, "Its child keeps running");
    assert!(quit.detail.ends_with("kill -TERM 1190 if it can’t be asked"), "{}", quit.detail);
    let force = asked(Verb::ForceQuit, &app);
    assert!(force.is_critical);
    says(&force, "what it hasn’t saved is lost");
    assert!(force.detail.ends_with("kill -KILL 1190 if it can’t be asked"), "{}", force.detail);
    let helper = page.subject(helper);
    assert!(helper.target.in_app);
    says(&asked(Verb::Stop, &helper), "It runs inside an app");
}

#[test]
fn suspend_reaches_the_tree_but_for_what_must_run_on() {
    let page = Page::new();
    let root = page.elsewhere(1_183, 1, "acme-runner");
    let worker = page.elsewhere(1_184, 1_183, "acme-worker");
    let held = page.elsewhere(1_185, 1_183, "acme-held");
    page.stop(held);
    page.elsewhere(1_186, 1_183, "terraform apply");
    let subject = page.subject(root);
    let members = subject.to_suspend();
    assert_eq!(members.iter().map(|aim| aim.id).collect::<Vec<_>>(), [root, worker]);
    let sheet = questions().suspend(&subject, &members, None);
    assert_eq!(sheet.title, "Suspend “acme-runner” (pid 1183) and its tree — 2 processes?");
    assert_eq!(sheet.button, "Suspend 2 Processes");
    says(&sheet, "pid 1184 acme-worker");
    says(&sheet, "pid 1186 terraform — ");
    says(&sheet, "kill -STOP 1183 1184");
    let alone = page.subject(worker);
    let sheet = questions().suspend(&alone, &alone.to_suspend(), None);
    assert_eq!(sheet.title, "Suspend “acme-worker” (pid 1184)?");
    let members = members.into_iter().map(|aim| (aim, "acme".to_owned())).collect::<Vec<_>>();
    let sheet = questions().resume("Resume both?".to_owned(), &members, None);
    assert_eq!(sheet.button, "Resume 2 Processes");
    says(&sheet, "kill -CONT 1184 1183");
}

#[test]
fn a_panes_job_is_suspended_with_its_pane() {
    let page = Page::new();
    let job = page.subject(page.job(1_189, 1_101, 1_189, 1_101, "acme-job"));
    let route = |asks| Rule::Route { route: Route::SuspendPane, asks };
    assert_eq!(rule(Verb::Send(Signal::Stop), &job.target), route(true));
    assert_eq!(rule(Verb::Suspend, &job.target), route(false));
    let sheet = questions().suspend_pane(&job, "acme-web", None);
    assert_eq!(sheet.title, "Suspend “acme-job” (pid 1189) with its pane?");
    says(&sheet, "a pane of “acme-web”");
    says(&sheet, "kill -STOP 1189");
}

#[test]
fn a_priority_that_cant_be_raised_back_says_so() {
    let page = Page::new();
    let batch = page.subject(page.elsewhere(1_187, 1, "acme-batch"));
    let sheet = questions().lower_priority(&batch, 10, None);
    assert_eq!(sheet.title, "Lower the priority of “acme-batch” (pid 1187) to nice 10?");
    says(&sheet, "without an administrator");
    says(&sheet, "renice 10 -p 1187");
    let windows = Questions { os: Os::Windows, zone: TimeZone::UTC };
    let sheet = windows.lower_priority(&batch, 10, None);
    assert_eq!(sheet.title, "Lower the priority of “acme-batch” (pid 1187)?");
    assert!(!sheet.detail.contains("nice"), "{}", sheet.detail);
}

/// One that runs another program by now keeps the file that was shown, so
/// that what sends to it can tell; one that is gone is left out.
#[test]
fn a_tree_is_stopped_as_it_was_shown() {
    let page = Page::new();
    let root = page.job(1_190, 1_101, 1_190, 1_101, "acme-make");
    page.job(1_191, 1_190, 1_190, 1_101, "acme-cc");
    page.job(1_192, 1_190, 1_190, 1_101, "acme-ld");
    let asked = page.subject(root);
    page.job(1_191, 1_190, 1_190, 1_101, "globex-push");
    page.computer.remove(1_192);
    let now = page.subject(root);
    assert_eq!(now.tree[0].aim.path.as_deref(), Some("/opt/acme/bin/globex-push"));
    let sent = Subject::tree_to_send(&asked, &now);
    assert_eq!(sent.iter().map(|aim| aim.id.pid).collect::<Vec<_>>(), [1_190, 1_191]);
    assert_eq!(sent[1].path.as_deref(), Some("/opt/acme/bin/acme-cc"));
}

#[test]
fn a_terraform_write_that_leads_its_group_is_interrupted_with_it() {
    let page = Page::new();
    let apply = page.job(1_195, 1_101, 1_195, 1_101, "terraform apply");
    page.job(1_196, 1_195, 1_195, 1_101, "terraform-provider-acme");
    let sheet = asked(Verb::Interrupt, &page.subject(apply));
    let title = "Interrupt the process group 1195 of “terraform” (pid 1195) — 2 processes?";
    assert_eq!((&*sheet.title, &*sheet.button), (title, "Interrupt Group"));
    says(&sheet, "kill -INT -- -1195");
}

/// There is no signal to name on Windows, and no way to ask.
#[test]
fn windows_says_what_it_does_in_its_own_words() {
    let page = Page::new();
    let server = page.subject(page.elsewhere(1_131, 1, "acme-server"));
    let policy = Policy { os: Os::Windows, user: ME };
    let questions = Questions { os: Os::Windows, zone: TimeZone::UTC };
    for verb in [Verb::Stop, Verb::StopTree] {
        let rule = policy.rule(verb, &server.target, None);
        let asked = questions.of(verb, &rule, &server, None, Closes::Pane).unwrap();
        assert!(asked.is_critical, "{verb:?}");
        assert!(!asked.detail.contains("SIG"), "{}", asked.detail);
        says(&asked, "taskkill /F");
    }
}
