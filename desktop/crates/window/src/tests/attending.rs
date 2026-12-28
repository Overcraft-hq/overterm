//! What a tab has to tell, by all who say something of it.

use std::path::PathBuf;
use std::time::Duration;

use gpui::TestAppContext;
use overterm_agents::attention::{Event, Source};
use overterm_agents::card::Agent;
use overterm_layout::{Direction, Mark, PaneId, TabId};

use super::support::{Scripted, Stage};
use crate::commands::{MarkUnread, MoveTabOut};
use crate::{Bell, Moment, Wishes};

/// As Codex asks, on a cleared screen.
pub(super) const ASKS: &str = "\x1b[2J\x1b[H\
Would you like to run the following command?\r\n\r\n\
  $ make test\r\n\r\n\
› 1. Yes, proceed (y)\r\n\
  2. No, and tell Codex what to do differently (esc)\r\n\r\n\
  Press enter to confirm or esc to cancel\r\n";
pub(super) const CLEAR: &str = "\x1b[2J\x1b[H• Working on it\r\n";

fn pass(seconds: u64, stage: &mut Stage) {
    for _ in 0..seconds {
        stage.cx.executor().advance_clock(Duration::from_secs(1));
        stage.cx.run_until_parked();
    }
}

fn runs(command: &str, tab: TabId, stage: &mut Stage) {
    stage.feed(tab, &format!("\x1b]133;C;cmdline_url={command}\x07"));
    pass(1, stage);
}

/// Its mark and its words.
fn says(tab: TabId, stage: &mut Stage) -> (Mark, Option<String>) {
    stage.cx.run_until_parked();
    stage.read(|it, _| {
        let activity = &it.tabs.get(tab).unwrap().activity;
        (activity.mark(), activity.note().map(str::to_owned))
    })
}

const NOTHING: (Mark, Option<String>) = (Mark::None, None);

fn asked() -> (Mark, Option<String>) {
    (Mark::Waiting, Some("Would you like to run the following command?".into()))
}

/// Codex without its notices: it is found out by its screen.
#[gpui::test]
fn an_agent_that_says_nothing_is_looked_at(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [quiet, front] = stage.ids()[..] else { panic!() };
    // A question on the screen of what is no agent is nobody's.
    stage.feed(quiet, ASKS);
    pass(7, &mut stage);
    assert_eq!(says(quiet, &mut stage), NOTHING);
    assert!(stage.read(|it, _| it.watching.is_none()));
    runs("codex", quiet, &mut stage);
    pass(4, &mut stage);
    assert_eq!(says(quiet, &mut stage), asked());
    // Answered: it goes on, and so does the watching.
    stage.feed(quiet, CLEAR);
    pass(4, &mut stage);
    assert_eq!(says(quiet, &mut stage), NOTHING);
    stage.feed(quiet, ASKS);
    pass(4, &mut stage);
    assert_eq!(says(quiet, &mut stage), asked());
    // Or it says itself that it goes on: at once.
    stage.feed(quiet, "\x1b]9;4;3;0\x07");
    assert_eq!(says(quiet, &mut stage), NOTHING);
    stage.feed(quiet, "\x1b]133;D;0\x07");
    runs("codex", quiet, &mut stage);
    stage.feed(quiet, ASKS);
    pass(4, &mut stage);
    assert_eq!(says(quiet, &mut stage), asked());
    // Looked at, it isn't marked again for the same question.
    stage.update(|it, window, cx| it.go_to(quiet, window, cx));
    pass(4, &mut stage);
    stage.update(|it, window, cx| it.go_to(front, window, cx));
    pass(4, &mut stage);
    assert_eq!(says(quiet, &mut stage), NOTHING);
    // The agent ends, and nobody is watched any more.
    stage.feed(quiet, "\x1b]133;D;0\x07");
    pass(4, &mut stage);
    assert!(stage.read(|it, _| it.watching.is_none()));
}

/// One that tells of its work tells too when it asks.
#[gpui::test]
fn an_agent_that_gives_signs_isnt_read(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    runs("claude", tab, &mut stage);
    stage.feed(tab, "\x1b]9;4;3;0\x07");
    stage.feed(tab, ASKS);
    pass(7, &mut stage);
    assert_eq!(says(tab, &mut stage), NOTHING);
    let is_read = stage.read(|it, _| it.panes.values().any(|it| it.looked.is_some()));
    assert!(!is_read && stage.read(|it, _| it.watching.is_none()));
    // Another one in the same shell is another matter.
    stage.feed(tab, "\x1b]133;D;0\x07");
    runs("codex", tab, &mut stage);
    pass(4, &mut stage);
    assert_eq!(says(tab, &mut stage), asked());
}

/// Two of them in one tab: that the one asks nothing takes nothing from the
/// other's question.
#[gpui::test]
fn whichever_pane_asks_speaks_for_the_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [tab, front] = stage.ids()[..] else { panic!() };
    let first = stage.pane_id(tab);
    stage.update(|it, window, cx| {
        it.go_to(tab, window, cx);
        it.split(first, Some(Direction::Right), window, cx);
    });
    let second = stage.pane_id(tab);
    let feed = |pane: PaneId, bytes: &str, stage: &mut Stage| {
        let terminal = stage.read(|it, _| it.panes[&pane].terminal().unwrap().clone());
        stage.cx.update(|window, cx| {
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        });
        stage.cx.run_until_parked();
    };
    for pane in [first, second] {
        feed(pane, "\x1b]133;C;cmdline_url=codex\x07", &mut stage);
    }
    pass(1, &mut stage);
    stage.update(|it, window, cx| it.go_to(front, window, cx));
    feed(second, ASKS, &mut stage);
    feed(first, "at work\r\n", &mut stage);
    pass(4, &mut stage);
    assert_eq!(says(tab, &mut stage), asked());
    assert_eq!(stage.read(|it, _| it.tabs.get(tab).unwrap().told_by()), second);
    feed(first, "still at work\r\n", &mut stage);
    pass(4, &mut stage);
    assert_eq!(says(tab, &mut stage), asked());
    feed(second, CLEAR, &mut stage);
    pass(4, &mut stage);
    assert_eq!(says(tab, &mut stage), NOTHING);
}

/// The hooks' word over the terminal's: better words, and once.
#[gpui::test]
fn others_say_something_of_a_pane_too(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let pane = stage.pane_id(tab);
    let tell = |from, words: &str, stage: &mut Stage| {
        stage.update(|it, window, cx| it.tell(pane, from, Mark::Waiting, words, window, cx))
    };
    assert!(tell(Source::Hook, "Bash: make test", &mut stage));
    let hooks = (Mark::Waiting, Some("Bash: make test".to_owned()));
    assert_eq!(says(tab, &mut stage), hooks);
    // The same question by its terminal: nothing is new.
    stage.feed(tab, "\x1b]9;Claude needs your permission\x07");
    assert_eq!(says(tab, &mut stage), hooks);
    // A write that waits for a yes comes before both, and goes by itself.
    assert!(tell(Source::Tool, "wants to restart web", &mut stage));
    let tool = (Mark::Waiting, Some("wants to restart web".to_owned()));
    assert_eq!(says(tab, &mut stage), tool);
    stage.update(|it, _, cx| it.tell_no_more(pane, Source::Tool, cx));
    assert_eq!(says(tab, &mut stage), hooks);
    // Looked at, it is over; and back, words and all, as the person asks.
    stage.update(|it, window, cx| it.go_to(tab, window, cx));
    assert_eq!(says(tab, &mut stage), NOTHING);
    stage.cx.dispatch_action(MarkUnread);
    assert_eq!(says(tab, &mut stage), hooks);
    // It works again: what it asked was answered.
    stage.feed(tab, "\x1b]9;4;3;0\x07");
    assert_eq!(says(tab, &mut stage), NOTHING);
    assert!(stage.read(|it, _| it.tabs.get(tab).unwrap().activity.is_working()));
}

/// Into another window with its tab; and gone with it.
#[gpui::test]
fn it_goes_with_the_tab(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let tab = first.ids()[0];
    let pane = first.pane_id(tab);
    first.update(|it, window, cx| {
        it.tell(pane, Source::Tool, Mark::Waiting, "wants to restart web", window, cx);
        it.go_to(tab, window, cx);
    });
    runs("codex", tab, &mut first);
    first.cx.dispatch_action(MoveTabOut);
    assert!(first.read(|it, _| it.attention.contains_key(&tab)));
    let takes = first.host.takes.borrow_mut().pop().unwrap();
    let mut second = Stage::with(Scripted::colored(true), cx, 0);
    assert!(second.update(|it, window, cx| takes.put_into(it, window, cx)));
    second.cx.run_until_parked();
    assert!(first.read(|it, _| !it.attention.contains_key(&tab)));
    // Seen, and still standing.
    let stands = second
        .read(|it, _| it.attention(tab).unwrap().standing(Source::Tool).map(|it| it.0.to_owned()));
    assert_eq!(stands.as_deref(), Some("wants to restart web"));
    // The agent in it is watched there.
    assert!(second.read(|it, _| it.watching.is_some()));
    second.update(|it, window, cx| {
        it.new_tab(window, cx);
        it.pane_ended(pane, window, cx);
    });
    assert!(second.read(|it, _| !it.attention.contains_key(&tab)));
}

/// For who tells of the agents elsewhere: what nobody can tell isn't told as none.
#[gpui::test]
fn what_isnt_known_of_a_tabs_agent_is_said_so(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let stands = |stage: &mut Stage| stage.read(|it, _| it.standing(tab));
    let known = |it: crate::Standing| (it.agent.is_some(), it.knows_agent, it.knows_waiting);
    // Its shell says nothing of itself: an agent may run in it.
    assert_eq!(known(stands(&mut stage)), (false, false, false));
    let place = if cfg!(windows) { "/C:/work" } else { "/work" };
    stage.feed(tab, &format!("\x1b]7;file://localhost{place}\x07"));
    assert_eq!(known(stands(&mut stage)), (false, true, true));
    runs("claude", tab, &mut stage);
    let agent = stands(&mut stage).agent;
    assert_eq!(agent, Some(overterm_agents::card::Agent::Claude));
    let pane = stage.pane_id(tab);
    stage.update(|it, window, cx| {
        it.tell(pane, Source::Hook, Mark::Waiting, "Bash: make test", window, cx)
    });
    let waits = stands(&mut stage);
    assert!(waits.waiting.is_some() && waits.knows_waiting);
}

/// A turn's end, and only an agent's: whoever keeps the checkout as it was hears of it once.
#[gpui::test]
fn the_end_of_an_agents_turn_is_told(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let root = if cfg!(windows) { "/C:" } else { "" };
    let folder = PathBuf::from(if cfg!(windows) { "C:/work/shop" } else { "/work/shop" });
    let (begins, ends) = ("\x1b]9;4;3;0\x07", "\x1b]9;4;0;0\x07");
    stage.feed(tab, &format!("\x1b]7;file://localhost{root}/work/shop\x07"));
    // A build's progress is no turn.
    stage.feed(tab, begins);
    stage.feed(tab, ends);
    runs("claude", tab, &mut stage);
    // It says so again: there was no turn between.
    for said in [ends, begins, begins] {
        stage.feed(tab, said);
    }
    assert!(stage.host.moments.borrow().is_empty());
    stage.feed(tab, ends);
    stage.feed(tab, ends);
    let ended = (Moment::TurnEnded, Agent::Claude, folder);
    assert_eq!(stage.host.moments.take(), std::slice::from_ref(&ended));
    // It asks something in the middle of one.
    stage.feed(tab, "\x1b]9;May I?\x07");
    assert_eq!(stage.host.moments.take(), std::slice::from_ref(&ended));
    // Its words alone are no end, nor is a bell.
    stage.feed(tab, "done\r\n\x07");
    assert!(stage.host.moments.borrow().is_empty());
}

/// What the person set is asked as it happens.
#[gpui::test]
fn a_bell_and_a_long_command_do_what_the_person_set(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [away, front] = stage.ids()[..] else { panic!() };
    let set = |marks, sounds, stage: &mut Stage| {
        stage.host.wishes.set(Wishes { bell: Bell { marks, sounds }, ..Wishes::default() });
    };
    // Heard of the tab one looks at, marked on the other.
    for (marks, sounds) in [(true, true), (true, false), (false, true), (false, false)] {
        set(marks, sounds, &mut stage);
        stage.host.rung.set(0);
        stage.feed(front, "\x07");
        assert_eq!(stage.host.rung.get(), usize::from(sounds), "{marks} {sounds}");
        assert_eq!(says(front, &mut stage), NOTHING);
        stage.feed(away, "\x07");
        assert_eq!(stage.host.rung.get(), usize::from(sounds), "{marks} {sounds}");
        assert_eq!(says(away, &mut stage).0 == Mark::Waiting, marks, "{marks} {sounds}");
        stage.update(|it, _, cx| it.look_at(away, cx));
    }
    set(true, true, &mut stage);
    stage.host.rung.set(0);
    stage.update(|it, window, cx| it.change(front, |tab| tab.muted = true, window, cx));
    stage.feed(front, "\x07");
    assert_eq!(stage.host.rung.get(), 0);

    let ran = |seconds, stage: &mut Stage| {
        let long_command = Duration::from_secs(20);
        stage.host.wishes.set(Wishes { long_command, ..Wishes::default() });
        let (exit_code, ran) = (Some(0), Duration::from_secs(seconds));
        let pane = stage.pane_id(away);
        let ended = Event::CommandEnded { exit_code, ran };
        stage.update(|it, window, cx| it.hears(pane, ended, window, cx));
        says(away, stage).0
    };
    assert_eq!(ran(19, &mut stage), Mark::None);
    assert_eq!(ran(20, &mut stage), Mark::Done);
}
