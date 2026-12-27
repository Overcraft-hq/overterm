//! Every kind of process that a pane's pill can name, and what is said after.

use super::*;
use crate::made::{ME, Program, Readings, one_pane};
use crate::policy::{Class, Helper, words};
use crate::process::{Os, User, Users};
use crate::signal::{Aim, Answer, Refusal};
use jiff::tz::TimeZone;

const PORT: u16 = 3_000;

struct Pill {
    computer: crate::made::Computer,
    context: Context,
}

impl Pill {
    fn new() -> Self {
        let (computer, context) = one_pane(Os::Mac);
        Self { computer, context }
    }

    /// A job of the pane.
    fn job(&self, pid: u32, parent: u32, group: u32, words: &str) -> Id {
        let name = words.split(' ').next().unwrap();
        self.computer.add(Program::new(pid, parent, name).words(words).on(3).group(group))
    }

    fn read(&self, id: Id, foreground: Option<u32>) -> Reading {
        let snapshot = Readings::of(&self.computer).everything(&self.context);
        read(id, "pane-a", &snapshot, &self.context, &Known::default(), foreground)
    }

    fn holder(&self, id: Id, foreground: u32) -> Holder {
        match self.read(id, Some(foreground)) {
            Reading::Holder(holder) => *holder,
            other => panic!("{other:?}"),
        }
    }
}

fn policy() -> Policy {
    Policy { os: Os::Mac, user: ME }
}

fn rule(holder: &Holder) -> Rule {
    holder.rule(policy())
}

fn allowed(action: Action, is_critical: bool) -> Rule {
    Rule::Allowed { action, asks: true, is_critical }
}

fn question_in(holder: &Holder, closes: Closes<'_>) -> Option<Question> {
    let questions = Questions { os: Os::Mac, zone: TimeZone::UTC };
    let scope = Some("Tab “web” · acme-repo".to_owned());
    holder.question(&rule(holder), PORT, &questions, scope, closes)
}

fn question(holder: &Holder) -> Question {
    question_in(holder, Closes::Tab("web")).expect("it is asked")
}

fn says(question: &Question, text: &str) {
    assert!(question.detail.contains(text), "{:?} isn't in\n{}", text, question.detail);
}

#[test]
fn the_foreground_job_is_interrupted() {
    let pill = Pill::new();
    let server = pill.job(1_102, 1_101, 1_102, "acme-dev --port 3000");
    let holder = pill.holder(server, 1_102);
    assert_eq!(holder.subject.target.class, Class::PaneJob);
    assert_eq!(rule(&holder), allowed(Action::InterruptPane, false));
    let asked = question(&holder);
    assert_eq!(asked.title, "Interrupt “acme-dev” (pid 1102)?");
    assert_eq!(asked.button, "Interrupt");
    assert_eq!(asked.scope.as_deref(), Some("Tab “web” · acme-repo"));
    says(&asked, "⌃C is typed into the pane");
    says(&asked, "Command: acme-dev --port 3000");
    says(&asked, "Runs /opt/acme/bin/acme-dev");
    says(&asked, "The command it equals: ⌃C in the pane");
}

#[test]
fn without_the_terminals_word_the_reading_says_what_has_the_keyboard() {
    let pill = Pill::new();
    let server = pill.job(1_102, 1_101, 1_102, "acme-dev");
    let Reading::Holder(holder) = pill.read(server, None) else { panic!("it holds it") };
    assert!(holder.subject.target.in_foreground);
}

#[test]
fn a_background_job_is_stopped() {
    let pill = Pill::new();
    let server = pill.job(1_102, 1_101, 1_102, "acme-dev");
    pill.job(1_103, 1_102, 1_102, "acme-worker");
    let holder = pill.holder(server, 1_101);
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Terminate), false));
    assert_eq!(holder.subject.aim, Aim::new(server, Some("/opt/acme/bin/acme-dev".to_owned())));
    let asked = question(&holder);
    assert_eq!((&*asked.title, &*asked.button), ("Stop “acme-dev” (pid 1102)?", "Stop Process"));
    says(&asked, "Its child keeps running.");
    says(&asked, "The command it equals: kill -TERM 1102");
    says(&asked, "pid 1102, started ");
}

#[test]
fn the_agent_is_stopped_gravely_and_can_be_picked_up() {
    let pill = Pill::new();
    let agent = pill.job(1_102, 1_101, 1_102, "claude");
    let holder = pill.holder(agent, 1_102);
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Terminate), true));
    let asked = question(&holder);
    assert_eq!((&*asked.title, &*asked.button), ("Stop Claude (pid 1102)?", "Stop Agent"));
    assert!(asked.is_critical);
    says(&asked, "`claude --continue` picks the conversation up");
}

/// Ctrl-C would reach the agent too.
#[test]
fn what_shares_a_group_with_an_agent_is_never_interrupted() {
    let stop = allowed(Action::Signal(Signal::Terminate), false);
    let pill = Pill::new();
    pill.job(1_102, 1_101, 1_102, "codex");
    let server = pill.job(1_103, 1_102, 1_102, "acme-mcp");
    let holder = pill.holder(server, 1_102);
    assert_eq!(holder.subject.target.class, Class::AgentChild);
    assert_eq!(rule(&holder), stop);

    let pill = Pill::new();
    pill.job(1_102, 1_101, 1_102, "acme-run");
    let node = Program::new(1_103, 1_102, "node").words("/opt/acme/bin/claude").on(3).group(1_102);
    pill.computer.add(node);
    let server = pill.job(1_104, 1_102, 1_102, "acme-dev");
    let holder = pill.holder(server, 1_102);
    assert!(holder.subject.target.group_holds_agent);
    assert_eq!(rule(&holder), stop);
}

#[test]
fn a_provider_holds_the_port_and_terraform_is_interrupted() {
    let pill = Pill::new();
    pill.job(1_102, 1_101, 1_102, "terraform apply -auto-approve");
    let plugin = pill.job(1_103, 1_102, 1_102, "terraform-provider-acme");
    let holder = pill.holder(plugin, 1_102);
    assert_eq!(holder.subject.aim.id.pid, 1_102);
    assert_eq!(holder.holds, Some((1_103, "terraform-provider-acme".to_owned())));
    assert_eq!(holder.subject.target.write, Some(Write::Terraform("terraform apply".to_owned())));
    assert_eq!(rule(&holder), allowed(Action::InterruptPane, false));
    let asked = question(&holder);
    says(&asked, "It holds :3000 under it: “terraform-provider-acme” (pid 1103).");
    says(&asked, "could leave its state locked and half written");

    let holder = pill.holder(plugin, 1_101);
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Interrupt), false));
    says(&question(&holder), "The command it equals: kill -INT 1102");
}

#[test]
fn a_terraform_that_isnt_read_is_a_write_and_a_plan_is_none() {
    let pill = Pill::new();
    let mut unread = Program::new(1_102, 1_101, "terraform").on(3);
    unread.words = None;
    let holder = pill.holder(pill.computer.add(unread), 1_101);
    assert_eq!(holder.subject.target.write, Some(Write::Terraform("terraform".to_owned())));
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Interrupt), false));

    let plan = pill.job(1_103, 1_101, 1_103, "terraform plan");
    assert_eq!(pill.holder(plan, 1_101).subject.target.write, None);
}

#[test]
fn what_runs_under_a_helm_upgrade_is_asked_about_gravely() {
    let pill = Pill::new();
    pill.job(1_102, 1_101, 1_102, "helm upgrade acme ./chart");
    let child = pill.job(1_103, 1_102, 1_102, "acme-plugin");
    let holder = pill.holder(child, 1_101);
    assert_eq!(holder.subject.target.write, Some(Write::Release("helm upgrade".to_owned())));
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Terminate), true));
    says(&question(&holder), "stays pending-upgrade");
}

#[test]
fn the_shells_port_is_freed_by_closing_its_pane() {
    let pill = Pill::new();
    let holder = pill.holder(Id::new(1_101, 1_101_000), 1_101);
    assert_eq!(rule(&holder), Rule::Route { route: Route::ClosePane, asks: true });
    let asked = question(&holder);
    assert_eq!((&*asked.title, &*asked.button), ("Close tab “web”?", "Close Tab"));
    let asked = question_in(&holder, Closes::Pane).unwrap();
    assert_eq!((&*asked.title, &*asked.button), ("Close this pane?", "Close Pane"));
}

#[test]
fn what_outlives_its_terminal_and_an_app_arent_freed_from_a_pill() {
    let pill = Pill::new();
    let nohup = pill.computer.add(Program::new(1_102, 1_101, "acme-dev").on(3).nohup());
    let holder = pill.holder(nohup, 1_101);
    assert_eq!(rule(&holder).refusal(), Some(words::DETACHED));
    assert_eq!(question_in(&holder, Closes::Pane), None);

    let app = Program::new(1_400, 1, "Acme Editor")
        .path("/Applications/Acme Editor.app/Contents/MacOS/Acme Editor")
        .tag("pane-a");
    let app = pill.computer.add(app);
    let helper = pill.computer.add(Program::new(1_401, 1_400, "acme-helper").tag("pane-a"));
    for id in [app, helper] {
        assert_eq!(rule(&pill.holder(id, 1_101)).refusal(), Some(words::APP), "{}", id.pid);
    }
}

#[test]
fn what_left_the_terminal_is_stopped() {
    let pill = Pill::new();
    let left = pill.computer.add(Program::new(1_600, 1, "acme-left").tag("pane-a"));
    let holder = pill.holder(left, 1_101);
    assert_eq!(holder.subject.target.class, Class::LeftTerminal);
    assert_eq!(rule(&holder), allowed(Action::Signal(Signal::Terminate), false));
}

#[test]
fn a_program_that_runs_as_root_and_overterms_own_are_refused() {
    let pill = Pill::new();
    let mut program = Program::new(1_102, 1_101, "acme-root").on(3);
    program.process.users = Users { real: ME, ..Users::all(User::ROOT) };
    let setuid = pill.computer.add(program);
    let rule_of = |id| rule(&pill.holder(id, 1_102));
    assert!(rule_of(setuid).refusal().unwrap().contains("setuid program you started"));

    let helper = pill.computer.add(Program::new(1_200, 1_000, "acme-helper"));
    assert_eq!(pill.holder(helper, 1_102).subject.target.class, Class::Helper(Helper::Other));
    assert_eq!(rule_of(helper).refusal(), Some(words::HELPER));
}

#[test]
fn nothing_is_asked_of_one_that_ended_or_left() {
    let pill = Pill::new();
    pill.job(1_102, 1_101, 1_102, "acme-other");
    let now = Some("acme-other".to_owned());
    assert_eq!(pill.read(Id::new(1_102, 7), None), Reading::Ended { now });
    assert_eq!(pill.read(Id::new(1_999, 7), None), Reading::Ended { now: None });
    let stranger = pill.computer.add(Program::new(1_700, 1, "acme-stranger"));
    assert_eq!(pill.read(stranger, None), Reading::Elsewhere);
}

#[test]
fn ctrl_c_is_typed_only_while_the_one_asked_about_has_the_keyboard() {
    let pill = Pill::new();
    let server = pill.job(1_102, 1_101, 1_102, "acme-dev");
    let asked = pill.holder(server, 1_102).subject;
    let now = Program::new(1_102, 1_101, "acme-dev").on(3).process;
    let refusal = |now, group, leader| interrupt_refusal(&asked, now, group, leader);
    assert_eq!(refusal(Some(&now), Some(1_102), Some("acme-dev")), None);
    let said = refusal(Some(&now), Some(1_300), Some("git"));
    assert_eq!(said.as_deref(), Some("The pane now runs “git”: nothing was typed."));
    let said = refusal(Some(&now), None, None);
    let gone = "It is no longer the pane’s foreground job: nothing was typed.";
    assert_eq!(said.as_deref(), Some(gone));
    let mut reused = now.clone();
    reused.id.start = 9_000_000;
    let ended = Some("It ended before ⌃C was typed: nothing was sent.".to_owned());
    assert_eq!(refusal(Some(&reused), Some(1_102), Some("acme-new")), ended);
    assert_eq!(refusal(None, Some(1_102), None), ended);
}

/// Moved to the foreground while the question was up, it isn't sent the
/// signal it was asked about.
#[test]
fn the_button_asks_the_policy_again() {
    let pill = Pill::new();
    let server = pill.job(1_102, 1_101, 1_102, "acme-dev");
    let asked = pill.holder(server, 1_101);
    let stop = rule(&asked);
    let changed = |now: &Reading| asked.changed(&stop, now, PORT, policy());
    assert_eq!(changed(&pill.read(server, Some(1_101))), None);
    let moved = changed(&pill.read(server, Some(1_102))).unwrap();
    assert!(moved.contains("changed while you were asked"), "{moved}");
    let gone = changed(&Reading::Ended { now: None }).unwrap();
    assert!(gone.contains("nothing was sent"), "{gone}");
}

#[test]
fn what_wasnt_sent_says_so() {
    let questions = Questions::here(Os::Mac);
    let answer = |answer: Answer| questions.answer(&answer, 4_242);
    assert_eq!(answer(Answer::Sent { pinned: true }), None);
    let now = Some("acme-x".to_owned());
    let ended = "It ended — pid 4242 is now “acme-x”. Nothing was sent.";
    assert_eq!(answer(Answer::Ended { now }).as_deref(), Some(ended));
    let ended = "It ended. Nothing was sent.";
    assert_eq!(answer(Answer::Ended { now: None }).as_deref(), Some(ended));
    let path = Some("/opt/acme/bin/acme-y".to_owned());
    assert!(answer(Answer::RunsAnother { path }).unwrap().contains("It became “acme-y”"));
    let isolated = answer(Answer::Refused(Refusal::Isolated));
    assert_eq!(isolated, Some(Refusal::Isolated.to_string()));
}

#[test]
fn a_port_is_watched_until_it_is_free() {
    let (freed, sent) = (Id::new(4_242, 1_000), 9_000);
    let of = |holders: &[Id], is_last| Freeing::of(holders, Some(freed), sent, is_last);
    assert_eq!(of(&[], false), Freeing::Free);
    assert_eq!(of(&[freed], false), Freeing::Waiting);
    assert_eq!(of(&[freed], true), Freeing::StillHeld(Some(4_242)));
    // What had the socket with it didn't come back; what started since did.
    let worker = Id::new(4_243, 1_500);
    assert_eq!(of(&[worker], false), Freeing::Waiting);
    assert_eq!(of(&[worker], true), Freeing::Inherited(4_243));
    assert_eq!(of(&[worker, Id::new(4_400, 9_500)], false), Freeing::CameBack(4_400));
    // A container's names no process.
    assert_eq!(Freeing::of(&[worker], None, sent, false), Freeing::Waiting);
    assert_eq!(Freeing::of(&[worker], None, sent, true), Freeing::StillHeld(Some(4_243)));
    let labels = [
        (Freeing::Free, ":3000 is free"),
        (Freeing::CameBack(4_300), ":3000 came back as pid 4300"),
        (Freeing::StillHeld(Some(4_242)), ":3000 still held — pid 4242"),
        (Freeing::StillHeld(None), ":3000 still held"),
        (
            Freeing::Inherited(4_243),
            ":3000 still held by pid 4243, which held it with the one freed",
        ),
    ];
    for (state, label) in labels {
        assert_eq!(state.label(PORT), label);
    }
}

#[test]
fn a_process_is_watched_until_it_is_gone_or_back() {
    let pill = Pill::new();
    let server = pill.computer.add(Program::new(1_102, 1, "acme-dev").listens("127.0.0.1", PORT));
    let stopped = Stopped {
        id: server,
        name: "acme-dev".to_owned(),
        path: Some("/opt/acme/bin/acme-dev".into()),
        parent: 1,
        ports: vec![PORT],
    };
    let now = |is_last| {
        let snapshot = Readings::of(&pill.computer).everything(&pill.context);
        stopped.now(&snapshot, 5_000_000, is_last)
    };
    assert_eq!(now(false), Stopping::Waiting);
    assert_eq!(now(true), Stopping::StillRunning);
    pill.computer.remove(1_102);
    assert_eq!(now(false), Stopping::Stopped);
    // The same program under the same parent, started before: not its own.
    pill.computer.add(Program::new(1_300, 1, "acme-dev"));
    assert_eq!(now(false), Stopping::Stopped);
    pill.computer.add(Program::new(6_000, 1, "acme-dev"));
    assert_eq!(now(false), Stopping::CameBack(6_000));
    pill.computer.remove(6_000);
    // Another program that took its port.
    pill.computer.add(Program::new(7_000, 1_101, "acme-next").listens("127.0.0.1", PORT));
    assert_eq!(now(false), Stopping::CameBack(7_000));
    assert_eq!(
        stopped.label(Stopping::CameBack(7_000)),
        "“acme-dev” (pid 1102) came back as pid 7000"
    );
}

#[test]
fn a_containers_and_a_forwards_stop_say_what_they_do() {
    let container = container_question("acme-web-1", 58_080);
    assert_eq!(container.title, "Stop container “acme-web-1”?");
    says(&container, "docker stop acme-web-1");
    let forward = forward_question("svc/web", 31_083, None);
    assert_eq!(forward.title, "Stop the forward to svc/web?");
    says(&forward, ":31083");
}

#[test]
fn a_name_hides_nothing() {
    let pill = Pill::new();
    let odd = pill.job(1_102, 1_101, 1_102, "acme\u{202E}ved");
    let asked = question(&pill.holder(odd, 1_101));
    assert!(!format!("{}{}", asked.title, asked.detail).contains('\u{202E}'), "{}", asked.title);
}
