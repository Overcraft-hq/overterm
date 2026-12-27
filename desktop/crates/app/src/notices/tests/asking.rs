//! An agent that the test draws, in a pane whose shell says nothing: what it asks is on
//! the notice, and the answer from there is the one key that was meant.

use overterm_agents::attention::Source;
use overterm_notify::NoticeId;

use super::*;

const WORKS: &str = "\x1b[2J\x1b[HWorking on it";
const WANTS: &str = "\x1b]9;Claude needs your permission\x07";

struct Bench {
    stage: Stage,
    /// So much was typed there before.
    typed: usize,
}

impl Bench {
    /// Claude Code in the first tab, another in front of it, and he is away.
    fn new(cx: &mut TestAppContext) -> Self {
        let stage = Stage::new(cx);
        let second = Stage::front(stage.window, cx).0;
        stage.goes_to_the_first(cx);
        stage.comes_to_the_front(cx);
        let mut inside = VisualTestContext::from_window(stage.window.into(), cx);
        inside.simulate_input("stty raw -echo; echo rea''dy; sleep 600");
        inside.simulate_keystrokes("enter");
        stage.until_ready(cx);
        stage.window.update(cx, |it, window, cx| it.go_to(second, window, cx)).unwrap();
        cx.run_until_parked();
        stage.goes_behind(cx);
        let mut bench = Self { stage, typed: 0 };
        bench.typed = bench.keys(cx).len();
        bench.draws("\x1b]133;C;cmdline_url=claude\x07", cx);
        bench.pass(1_000, cx);
        bench
    }

    fn draws(&self, text: &str, cx: &mut TestAppContext) {
        let pane = self.stage.first.1.clone();
        let feeds = |_: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            pane.update(cx, |it, cx| it.feed(text.as_bytes(), window, cx));
        };
        self.stage.window.update(cx, feeds).unwrap();
        cx.run_until_parked();
    }

    fn pass(&self, milliseconds: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(milliseconds));
        cx.run_until_parked();
    }

    /// Its dialog about a command, as it draws it.
    fn dialog(&self, command: &str, cx: &mut TestAppContext) -> String {
        let columns = self.stage.first.1.read_with(cx, |it, _| it.grid().cols);
        let across = "─".repeat(columns.into());
        format!(
            "\x1b[2J\x1b[H{across}\r\n Bash command\r\n\r\n   {command}\r\n\r\n \
             Do you want to proceed?\r\n ❯ 1. Yes\r\n   2. Yes, and don't ask again\r\n   \
             3. No, tell Claude what to do\r\n\r\n Esc to cancel"
        )
    }

    fn asks_about(&self, command: &str, cx: &mut TestAppContext) {
        let dialog = self.dialog(command, cx);
        self.draws(&dialog, cx);
    }

    /// He is told of it.
    fn tells(&self, command: &str, cx: &mut TestAppContext) -> Notice {
        self.draws(WANTS, cx);
        self.asks_about(command, cx);
        self.pass(1_000, cx);
        let shown = self.stage.shown();
        assert_eq!(shown.len(), 1, "{shown:?}");
        shown[0].clone()
    }

    fn presses(&self, id: &NoticeId, press: Press, cx: &mut TestAppContext) {
        self.stage.heard.unbounded_send(Heard::Pressed(id.clone(), press)).unwrap();
        cx.run_until_parked();
    }

    /// All that was written to the agent.
    fn keys(&self, cx: &mut TestAppContext) -> String {
        let written = self.stage.first.1.read_with(cx, |it, _| it.written());
        String::from_utf8(written[self.typed..].to_vec()).unwrap()
    }

    /// He is still at the other program, and nothing was said.
    fn is_left_alone(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| cx.active_window()).is_none() && self.words(cx).is_none()
    }

    /// In the corner of the window.
    fn words(&self, cx: &mut TestAppContext) -> Option<String> {
        let words = |it: &Workspace, _: &App| it.corner_words().map(Into::into);
        self.stage.window.read_with(cx, words).unwrap()
    }

    /// His answer went nowhere: he is led to the pane, and told so.
    #[track_caller]
    fn is_led_there(&self, says: &str, cx: &mut TestAppContext) {
        assert_eq!(self.keys(cx), "");
        assert_eq!(Stage::front(self.stage.window, cx).0, self.stage.first.0);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(self.stage.window.into()));
        assert_eq!(self.words(cx).as_deref(), Some(says));
    }
}

fn offers(notice: &Notice) -> Vec<Press> {
    notice.buttons.iter().map(|it| it.press.clone()).collect()
}

#[gpui::test]
fn an_agent_is_answered_from_its_notice(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let notice = bench.tells("make test", cx);
    assert_eq!(notice.body, "make test\nDo you want to proceed?");
    assert_eq!(offers(&notice), [Press::Choice(1), Press::Choice(3), Press::Open]);
    bench.presses(&notice.id, Press::Choice(3), cx);
    assert_eq!(bench.keys(cx), "3");
    bench.draws(WORKS, cx);
    bench.pass(10_000, cx);
    assert_eq!(bench.keys(cx), "3");
    assert!(bench.is_left_alone(cx) && bench.stage.shown().is_empty());

    // The next one, with no other word of it.
    bench.asks_about("make deploy", cx);
    bench.pass(1_500, cx);
    let next = bench.stage.shown().remove(0);
    assert_eq!(next.body, "make deploy\nDo you want to proceed?");
    // The marked one is taken by Return.
    bench.presses(&next.id, Press::Choice(1), cx);
    assert_eq!(bench.keys(cx), "3\r");
    assert!(bench.is_left_alone(cx));
}

/// The same command again right after a no is another question.
#[gpui::test]
fn what_is_asked_again_is_told_again(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let first = bench.tells("make test", cx);
    bench.presses(&first.id, Press::Choice(3), cx);
    bench.draws(WORKS, cx);
    bench.pass(500, cx);
    bench.asks_about("make test", cx);
    bench.pass(1_500, cx);
    let second = bench.stage.shown().remove(0);
    assert_eq!((second.body == first.body, second.id == first.id), (true, false));
}

/// Answered in the pane, by another of its programs or by itself: nobody says so.
#[gpui::test]
fn a_question_takes_its_notice_with_it(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let notice = bench.tells("make test", cx);
    // Read while it is drawn anew.
    bench.draws("\x1b[2J\x1b[H", cx);
    bench.pass(1_500, cx);
    bench.asks_about("make test", cx);
    bench.pass(5_000, cx);
    assert!(bench.stage.taken_back().is_empty() && bench.stage.shown().is_empty());

    bench.draws(WORKS, cx);
    bench.pass(3_000, cx);
    assert_eq!(bench.stage.taken_back(), [notice.tag]);
    // He had it before him all the same.
    bench.presses(&notice.id, Press::Choice(3), cx);
    bench.is_led_there("That question is gone by now. Nothing was answered.", cx);
}

/// Between two looks: the notice still says what was asked before.
#[gpui::test]
fn a_press_answers_only_what_the_notice_says(cx: &mut TestAppContext) {
    for number in [1, 3] {
        let bench = Bench::new(cx);
        let notice = bench.tells("make test", cx);
        bench.asks_about("rm -rf build", cx);
        bench.presses(&notice.id, Press::Choice(number), cx);
        bench.is_led_there("It asks something else by now. Nothing was pressed.", cx);
    }
}

#[gpui::test]
fn a_question_that_gives_way_to_another_gives_its_notice_too(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let first = bench.tells("make test", cx);
    bench.asks_about("make deploy", cx);
    bench.pass(1_500, cx);
    let second = bench.stage.shown().remove(0);
    assert_eq!((&second.tag, second.body.lines().next()), (&first.tag, Some("make deploy")));
    bench.presses(&first.id, Press::Choice(1), cx);
    bench.is_led_there("That question is gone by now. Nothing was answered.", cx);
}

/// A yes to what nobody can read whole there is given in the pane.
#[gpui::test]
fn a_long_command_is_only_refused(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let steps: Vec<String> = (1..=9).map(|it| format!("echo step {it}")).collect();
    let notice = bench.tells(&steps.join("\r\n   "), cx);
    assert_eq!(offers(&notice), [Press::Choice(3), Press::Open]);
    bench.presses(&notice.id, Press::Choice(3), cx);
    assert_eq!(bench.keys(cx), "3");
}

#[gpui::test]
fn an_agent_that_asks_nothing_takes_words(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    bench.draws("\x1b[2J\x1b[HWhat should it be called?\r\n\r\n> ", cx);
    bench.draws(WANTS, cx);
    bench.pass(300, cx);
    assert!(bench.stage.shown().is_empty(), "a dialog may still be drawn");
    bench.pass(1_000, cx);
    let notice = bench.stage.shown().remove(0);
    assert_eq!(
        (notice.reply.as_deref(), offers(&notice)),
        (Some("Reply to Claude"), vec![Press::Open])
    );
    bench.presses(&notice.id, Press::Reply("bank-webhooks".into()), cx);
    let typed = bench.keys(cx);
    assert!(typed.contains("bank-webhooks") && !typed.contains('\r'), "{typed:?}");
    bench.draws("bank-webhooks", cx);
    bench.pass(2_000, cx);
    assert!(bench.keys(cx).ends_with('\r'), "{:?}", bench.keys(cx));
    assert!(bench.is_left_alone(cx));
}

#[gpui::test]
fn answers_can_be_switched_off_while_a_notice_stands(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let notice = bench.tells("make test", cx);
    bench.stage.sets("notifications.answers", r#"{ "notifications.answers": false }"#, cx);
    bench.presses(&notice.id, Press::Choice(1), cx);
    bench.is_led_there("Answers from notifications are switched off. Nothing was answered.", cx);
}

/// A write of Overterm's own tools waits in front of the agent: its yes isn't here.
#[gpui::test]
fn what_waits_elsewhere_takes_the_buttons_away(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let asked = bench.tells("make test", cx);
    let first = bench.stage.first.0;
    let tells = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        let pane = it.tabs().get(first).unwrap().focused;
        it.tell(pane, Source::Tool, Mark::Waiting, "wants to restart web", window, cx);
    };
    bench.stage.window.update(cx, tells).unwrap();
    bench.pass(1_500, cx);
    let notice = bench.stage.shown().remove(0);
    assert_eq!((&notice.tag, notice.body.as_str()), (&asked.tag, "wants to restart web"));
    assert_eq!(offers(&notice), [Press::Open]);
}

/// Of two things that a tab had to say the urgent one is over, and its notice with it.
#[gpui::test]
fn a_mark_that_falls_takes_its_notice_along(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    let first = bench.stage.first.0;
    let says = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        let pane = it.tabs().get(first).unwrap().focused;
        it.tell(pane, Source::Hook, Mark::Done, "Finished", window, cx);
        it.tell(pane, Source::Tool, Mark::Waiting, "wants to restart web", window, cx);
        pane
    };
    let pane = bench.stage.window.update(cx, says).unwrap();
    cx.run_until_parked();
    let notice = bench.stage.shown().remove(0);
    bench.stage.window.update(cx, |it, _, cx| it.tell_no_more(pane, Source::Tool, cx)).unwrap();
    cx.run_until_parked();
    let mark = |it: &Workspace, _: &App| it.tabs().get(first).unwrap().activity.mark();
    assert_eq!(bench.stage.window.read_with(cx, mark).unwrap(), Mark::Done);
    assert_eq!(bench.stage.taken_back(), [notice.tag]);
}

/// Overterm is in front, with another tab.
#[gpui::test]
fn in_the_window_it_goes_with_its_question_too(cx: &mut TestAppContext) {
    let bench = Bench::new(cx);
    bench.stage.comes_to_the_front(cx);
    bench.draws(WANTS, cx);
    bench.asks_about("make test", cx);
    bench.pass(1_000, cx);
    assert_eq!(bench.stage.corner(cx), Some(bench.stage.first.0));
    assert_eq!(bench.words(cx).as_deref(), Some("Do you want to proceed?"));
    bench.draws(WORKS, cx);
    bench.pass(3_000, cx);
    assert_eq!((bench.stage.corner(cx), bench.words(cx)), (None, None));
    assert!(bench.stage.shown().is_empty());
}
