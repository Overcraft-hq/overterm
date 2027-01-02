//! A made-up agent in a real shell, which writes down every key that it gets: an
//! answer from outside its pane is the one key that was meant, and no more.

use std::path::PathBuf;

use overterm_agents::question::{Asks, Question};
use overterm_agents::screen::Screen;
use overterm_layout::PaneId;
use overterm_window::Answered;

use super::moving::until;
use super::*;

/// Asks as Claude Code does. `twice`: the next question is there as soon as the
/// first is answered. `marks`: a digit moves the mark, and Return takes it.
const AGENT: &str = r##"
keys=$1
stty raw -echo
wide=$(stty size | cut -d' ' -f2)
printf '\033]133;C;cmdline_url=claude\007'
# As an agent does, a screen in one piece: half of one is no question.
ask() { screen=$(draw "$@"; printf .); printf '%s' "${screen%.}"; }
draw() {
    printf '\033[2J\033[H'
    i=0; while [ $i -lt $wide ]; do printf '─'; i=$((i + 1)); done
    printf '\r\n Bash command\r\n\r\n   %s\r\n\r\n Do you want to proceed?\r\n' "$1"
    n=0
    for it in 'Yes' "Yes, and don't ask again" 'No, tell Claude what to do instead'; do
        n=$((n + 1)); mark=' '; [ $n = "$2" ] && mark='❯'
        printf ' %s %s. %s\r\n' "$mark" $n "$it"
    done
    printf '\r\n Esc to cancel'
}
key() { dd bs=1 count=1 2>/dev/null | od -An -tx1 | tr -d ' \n' | tee -a "$keys"; }
ask 'make test' 1
first=$(key)
if [ "$2" = twice ]; then
    ask 'rm -rf build' 1
else
    ask 'make test' 3
fi
second=$(key)
printf '\033[2J\033[Hworking after %s %s\r\n' "$first" "$second"
while :; do third=$(key); done
"##;

struct Bench {
    window: WindowHandle<Workspace>,
    pane: PaneId,
    keys: PathBuf,
    _folder: tempfile::TempDir,
}

impl Bench {
    fn new(how: &str, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(Editing::isolated);
        editing.launch.shell = Some("/bin/sh".into());
        let window =
            cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
        cx.run_until_parked();
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let (script, keys) = (folder.path().join("agent.sh"), folder.path().join("keys"));
        std::fs::write(&script, AGENT).unwrap();
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input(&format!("sh {} {} {how}", script.display(), keys.display()));
        inside.simulate_keystrokes("enter");
        let pane = window.update(cx, |it, _, _| it.front().unwrap()).unwrap();
        Self { window, pane, keys, _folder: folder }
    }

    fn asks(&self, cx: &mut TestAppContext) -> Option<Question> {
        let shows = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).shows()
        };
        let (text, columns) = self.window.update(cx, shows).unwrap()();
        match Screen::new(&text, columns).asks() {
            Asks::Question(question) => Some(question),
            _ => None,
        }
    }

    /// Until it asks about `command`, with that choice marked.
    fn until_it_asks(&self, command: &str, marked: u8, cx: &mut TestAppContext) -> Question {
        let is_it = |it: &Question| it.about == [command] && it.marked().number == marked;
        until(cx, command, |cx| self.asks(cx).as_ref().is_some_and(is_it));
        self.asks(cx).unwrap()
    }

    fn answer(&self, question: &Question, number: u8, cx: &mut TestAppContext) -> Answered {
        // Known as an agent a moment after it has begun.
        let is_agent = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            it.has_agent(self.pane)
        };
        until(cx, "it is an agent", |cx| self.window.update(cx, is_agent).unwrap());
        let answer = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.answer_agent(self.pane, question, number, question.about.len(), cx)
        };
        let task = self.window.update(cx, answer).unwrap();
        let told = std::rc::Rc::new(std::cell::Cell::new(None));
        let tell = told.clone();
        cx.spawn(async move |_| tell.set(Some(task.await))).detach();
        // By the time that really passes: the agent has no other.
        let begun = std::time::Instant::now();
        let mut last = begun;
        while told.get().is_none() {
            assert!(begun.elapsed().as_secs() < 30, "never: something came of it");
            std::thread::sleep(std::time::Duration::from_millis(5));
            cx.executor().advance_clock(last.elapsed());
            last = std::time::Instant::now();
            cx.run_until_parked();
        }
        told.get().unwrap()
    }

    /// In hexadecimal, as the agent wrote them down.
    fn keys(&self, cx: &mut TestAppContext) -> String {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        std::fs::read_to_string(&self.keys).unwrap_or_default()
    }
}

#[gpui::test]
fn a_second_question_is_not_answered_by_the_first(cx: &mut TestAppContext) {
    let bench = Bench::new("twice", cx);
    let first = bench.until_it_asks("make test", 1, cx);
    assert_eq!(bench.answer(&first, 3, cx), Answered::Done);
    let second = bench.until_it_asks("rm -rf build", 1, cx);
    assert_eq!(bench.keys(cx), "33");
    // What was read before doesn't answer it either.
    assert_eq!(bench.answer(&first, 1, cx), Answered::Changed);
    assert_eq!(bench.keys(cx), "33");
    // The marked one is taken by Return.
    assert_eq!(bench.answer(&second, 1, cx), Answered::Done);
    until(cx, "it works", |cx| bench.asks(cx).is_none());
    assert_eq!(bench.keys(cx), "330d");
}

#[gpui::test]
fn a_choice_that_was_only_marked_is_taken(cx: &mut TestAppContext) {
    let bench = Bench::new("marks", cx);
    let question = bench.until_it_asks("make test", 1, cx);
    assert_eq!(bench.answer(&question, 3, cx), Answered::Done);
    until(cx, "it works", |cx| bench.asks(cx).is_none());
    assert_eq!(bench.keys(cx), "330d");
}
