//! What an earlier run left or stopped: asked about once, and nothing without
//! a yes. Nothing here is a real process.

use overterm_activity::made::Done;
use overterm_activity::process::Status;
use overterm_activity::signal::Signal;

use super::verbs::{Desk, desk};
use super::*;

const AFTER: Duration = Duration::from_secs(10);

impl Desk {
    /// Three that the run before left: two to stop, one that chose to live on.
    fn leave(&mut self) -> [Id; 3] {
        [
            Program::new(1_900, 1, "kubectl").run("release.77.123"),
            Program::new(1_901, 1, "kubectl").run("release.77.123"),
            Program::new(1_903, 1, "acme-worker").run("release.77.123").nohup(),
        ]
        .map(|it| self.computer.add(it))
    }

    /// As at the app's start.
    fn starts(&mut self) {
        let reads = self.reads.clone();
        self.cx.update(|_, cx| reads.asks_about_an_earlier_run(AFTER, |_| true, cx));
        self.cx.run_until_parked();
        assert_eq!(self.corner(), None);
        self.cx.executor().advance_clock(AFTER);
    }

    /// What is asked in the corner: its title, its words, its answers.
    fn corner(&mut self) -> Option<(String, String, Vec<String>)> {
        let of = |it: &overterm_window::Question| {
            let answers = it.answers.iter().map(ToString::to_string).collect();
            (it.title.to_string(), it.words.to_string(), answers)
        };
        self.window.update(&mut self.cx, |it, _, _| it.question().map(of)).unwrap()
    }

    fn asked_in_corner(&mut self) -> (String, String, Vec<String>) {
        self.until(|it| it.corner().is_some());
        self.corner().unwrap()
    }

    fn says(&mut self, answer: Option<usize>) {
        self.window.update(&mut self.cx, |it, window, cx| it.answer(answer, window, cx)).unwrap();
        self.cx.run_until_parked();
    }

    fn knows(&mut self, id: Id) -> bool {
        self.holding.read_with(&self.cx, |it, _| it.is_known(id))
    }

    /// Long enough for a question that would come.
    fn waits(&mut self) {
        for _ in 0..60 {
            self.cx.executor().advance_clock(Duration::from_millis(250));
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn what_it_left_is_stopped_after_two_yeses_and_never_asked_again(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let left = it.leave();
    it.starts();
    let (title, words, answers) = it.asked_in_corner();
    assert_eq!(title, "Overterm’s earlier run left 2 kubectl, 1 acme-worker");
    assert!(words.contains("Not in Stop All"), "{words}");
    assert_eq!(answers, ["Stop 2…", "Show", "Leave Running"]);
    it.says(Some(0));
    // Now by name, and one of them is another program by then.
    let asked = it.question();
    assert!(asked.contains('2'), "{asked}");
    assert_eq!(it.sent(), []);
    it.read(|it| assert_eq!(it.section, Section::LeftBehind));
    it.computer.remove(1_901);
    let mut other = Program::new(1_901, 1, "backup");
    other.process.id.start += 7_000;
    it.computer.add(other);
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    assert_eq!(it.sent(), [Done::Sent(1_900, Signal::Terminate)]);
    assert!(left.into_iter().all(|id| it.knows(id)));
    // What still runs of it isn't asked about again.
    it.starts();
    it.waits();
    assert_eq!(it.corner(), None);
}

#[gpui::test]
fn a_no_ends_nothing_and_later_asks_at_the_next_start(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let left = it.leave();
    it.starts();
    it.asked_in_corner();
    it.says(None);
    assert!(!it.knows(left[0]));
    it.starts();
    it.asked_in_corner();
    it.says(Some(2));
    assert!(it.knows(left[0]));
    it.starts();
    it.waits();
    assert_eq!((it.corner(), it.asked(), it.sent()), (None, None, vec![]));
}

/// Another question stands in the corner: it isn't pushed out, and one that
/// takes this one's place is waited out.
#[gpui::test]
fn it_waits_for_the_corner(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.leave();
    let other = |it: &mut Desk| {
        let question = overterm_window::Question {
            title: "Another".into(),
            words: "".into(),
            answers: vec!["Yes".into()],
        };
        let ask = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
            it.ask_corner(question, |_, _, _, _| (), window, cx);
        };
        it.window.update(&mut it.cx, ask).unwrap();
    };
    it.starts();
    it.asked_in_corner();
    other(&mut it);
    it.waits();
    assert_eq!(it.corner().unwrap().0, "Another");
    it.says(Some(0));
    it.until(|it| {
        it.cx.executor().advance_clock(Duration::from_millis(250));
        it.corner().is_some()
    });
    assert!(it.corner().unwrap().0.contains("earlier run"));
}

/// What an earlier run stopped comes from its file, and so does what was
/// answered there.
#[gpui::test]
fn what_it_stopped_goes_on_after_a_yes(cx: &mut TestAppContext) {
    use overterm_activity::kept::{Record, Records};

    let folder = Platform::isolated(App::PREVIEW).unwrap();
    let path = folder.folders().path(overterm_platform::Folder::Support).join("held.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut it = desk(cx);
    let stopped = it.computer.add(Program::new(1_910, 1, "acme-build").stopped());
    let gone_on = it.computer.add(Program::new(1_911, 1, "acme-tests").stopped());
    let answered = it.computer.add(Program::new(1_912, 1, "kubectl").run("release.77.123"));
    let boot = overterm_activity::system::here().constants().boot;
    let record = Record {
        stopped: [stopped, gone_on].into(),
        answered: [answered].into(),
        ..Record::default()
    };
    Records::open(path.clone(), boot.clone()).write(&record).unwrap();
    it.holding.update(&mut it.cx, |it, _| *it = Holding::over(path.clone()));

    it.starts();
    let (title, words, answers) = it.asked_in_corner();
    assert_eq!(title, "Activity stopped 2 processes before Overterm ended");
    assert!(words.contains("acme-build (pid 1910)"), "{words}");
    assert_eq!(answers, ["Resume", "Leave Stopped"]);
    assert_eq!(it.sent(), []);
    // Somebody else let that one go on meanwhile.
    it.computer.update(1_911, |it| it.process.status = Status::Alive);
    it.says(Some(0));
    it.until(|it| !it.sent().is_empty());
    it.waits();
    assert_eq!(it.sent(), [Done::Sent(1_910, Signal::Continue)]);
    // The one that was answered in the run before isn't asked about.
    assert_eq!(it.corner(), None);

    // And a next run finds it all in the file.
    it.until(|_| {
        let snapshot = table_of(&[(stopped, "acme-build"), (answered, "kubectl")]);
        let was = Records::open(path.clone(), boot.clone()).restore(&snapshot);
        was.answered == [stopped, answered].into()
    });
}

fn table_of(all: &[(Id, &str)]) -> overterm_activity::table::Table {
    let of = |(id, name): &(Id, &str)| {
        let mut it = Program::new(id.pid, 1, name).process;
        it.id = *id;
        it
    };
    overterm_activity::table::Table::new(all.iter().map(of).collect())
}
