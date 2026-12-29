//! What ran in a tab and ended, under the list. Nothing here is a real process.

use overterm_activity::ended::Ending;
use overterm_activity::signal::Signal;
use overterm_activity::system::System as _;

use super::verbs::{Desk, OPENS, desk};
use super::*;
use crate::Minds;

const LOOKS: Minds = Minds { looks: true, tells: true };

impl Desk {
    /// The ended ones, with how each did.
    fn endings(&mut self) -> Vec<(u32, Option<Ending>)> {
        self.read(|it| it.ended().iter().map(|it| (it.process.id.pid, it.ending.clone())).collect())
    }

    /// The agent's tab says how its commands end from now on.
    fn listens_to_its_shell(&mut self) {
        let (reads, pane) = (self.reads.clone(), self.pane("pane-b"));
        self.cx.update(|_, cx| reads.follows(&pane, "pane-b".into(), |_| LOOKS, cx));
    }

    /// The made-up computer's clock is set by the real one, which times what a
    /// shell says and what is sent. Its process clock then.
    fn is_now(&mut self) -> u64 {
        let read = |it: &mut Self| {
            let readings = it.reads.readings.clone();
            readings.read_with(&it.cx, |it, _| it.sampler().latest().unwrap()).now
        };
        // Again and again, for it stands still by itself and a reading may be long in coming.
        self.until(|it| {
            let behind = |wall| jiff::Timestamp::now().duration_since(wall);
            let by = behind(it.computer.now().wall);
            it.computer.advance(by.try_into().unwrap_or_default());
            behind(read(it).wall).as_secs() < 1
        });
        read(self).clock
    }

    fn filters(&mut self, text: &str) {
        self.page.update(&mut self.cx, |it, cx| it.set_filter(text, cx));
        self.cx.run_until_parked();
    }
}

/// An agent, which has the keyboard, and what it began.
#[gpui::test]
fn one_that_ended_says_how_once_its_shell_did(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.listens_to_its_shell();
    let clock = it.is_now();
    for pid in [1_201, 1_202] {
        it.computer.remove(pid);
    }
    let start = |pid, parent, name| {
        let mut program = Program::new(pid, parent, name).on(4).while_in_foreground(1_251);
        program.process.id.start = clock;
        program
    };
    it.computer.add(start(1_251, 1_200, "claude"));
    it.computer.add(start(1_252, 1_251, "cargo"));
    it.feed("\x1b]133;C;cmdline_url=claude\x07");
    let has_both = |it: &ActivityPage| {
        let census = it.census().unwrap();
        census.rows.iter().filter(|it| [1_251, 1_252].contains(&it.id().pid)).count() == 2
    };
    it.until(|it| it.read(has_both));
    it.computer.remove(1_252);
    it.computer.remove(1_251);
    let of = |it: &mut Desk, pid| it.endings().into_iter().find(|it| it.0 == pid);
    it.until(|it| of(it, 1_251).is_some());
    // Its parent wasn't the shell: nobody learns it.
    assert!(matches!(of(&mut it, 1_252), Some((_, Some(Ending::Unknown(_))))));
    assert_eq!(of(&mut it, 1_251), Some((1_251, None)));
    it.feed("\x1b]133;D;2\x07");
    it.until(|it| of(it, 1_251) == Some((1_251, Some(Ending::Exited(2)))));
}

#[gpui::test]
fn one_that_was_ended_from_here_says_so_over_a_hide(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.is_now();
    it.press(1_202, "k");
    it.question();
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    it.is_now();
    it.computer.remove(1_202);
    it.until(|it| !it.endings().is_empty());
    let expected = vec![(1_202, Some(Ending::Sent(format!("SIG{}", Signal::Terminate.name()))))];
    it.until(|it| it.endings() == expected);
    // What was seen to end is there when the page is looked at again.
    it.cx.simulate_keystrokes(OPENS);
    it.cx.run_until_parked();
    assert_eq!(it.endings(), []);
    it.cx.simulate_keystrokes(OPENS);
    it.until(|it| it.endings() == expected);
}

#[gpui::test]
fn it_is_looked_at_closely_and_the_filter_reaches_it(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.computer.remove(1_102);
    it.computer.remove(1_202);
    it.until(|it| it.endings().len() == 2);
    it.filters("name:cargo");
    it.until(|it| it.endings().len() == 1 && it.read(|it| it.items().is_empty()));
    let id = it.read(|it| it.ended()[0].process.id);
    let choose = |it: &mut Desk| it.page.update(&mut it.cx, |it, cx| it.choose_ended(id, cx));
    choose(&mut it);
    it.cx.run_until_parked();
    assert_eq!(it.read(|it| it.chosen_ended().map(|it| it.process.id)), Some(id));
    assert!(it.read(|it| it.shows_detail));
    // Closed by the key as any detail, by a second press, and by a row of the list.
    it.cx.simulate_keystrokes("escape");
    it.cx.run_until_parked();
    assert!(it.read(|it| it.chosen_ended().is_none() || !it.shows_detail));
    it.read(|it| assert!(!it.part().filter.is_empty() || it.chosen_ended().is_none()));
    it.page.update(&mut it.cx, |it, _| it.chosen_ended = None);
    choose(&mut it);
    choose(&mut it);
    assert_eq!(it.read(|it| it.chosen_ended), None);
    choose(&mut it);
    it.filters("");
    it.until(|it| it.read(|it| !it.items().is_empty()));
    it.choose(&[1_201]);
    assert_eq!(it.read(|it| it.chosen_ended), None);
}

#[test]
fn it_is_counted_as_the_filter_leaves_them() {
    assert_eq!(crate::ended::how_many(5, 5), "(5)");
    assert_eq!(crate::ended::how_many(3, 5), "(3 of 5)");
}
