//! What a closed tab left: kept, or stopped all together. Nothing here is a real
//! process.

use overterm_activity::made::{Done, Readings as Read};
use overterm_activity::signal::{Aim, Signal};
use overterm_platform::Folder;

use super::verbs::{Desk, desk};
use super::*;
use crate::verbs::{KEPT, NONE_CERTAIN, Wish};

/// A tab in `checkout` was closed that had the pane `tag`.
fn closed(it: &mut Desk, tag: &str, checkout: &str) {
    let pane = Pane { tag: tag.into(), tab: TabId(90), root: None, terminal: None };
    let tab = Tab {
        checkout: Some(format!("/home/ann/work/{checkout}")),
        ..Tab::new(TabId(90), Title::masked("old", &Bullets))
    };
    it.holding.update(&mut it.cx, |it, cx| {
        it.retire(&pane, tab);
        cx.notify();
    });
}

/// Two of `shop` that are certain and one that chose to live on; one of `ledger`.
fn left(cx: &mut TestAppContext) -> Desk {
    let mut it = desk(cx);
    closed(&mut it, "pane-x", "shop");
    closed(&mut it, "pane-y", "ledger");
    it.add(Program::new(1_500, 1, "acme-api").tag("pane-x").listens("127.0.0.1", 3_000));
    it.add(Program::new(1_501, 1, "acme-jobs").tag("pane-x"));
    it.add(Program::new(1_502, 1, "acme-stays").tag("pane-x").nohup());
    it.add(Program::new(1_503, 1, "acme-other").tag("pane-y").nohup());
    it.cx.simulate_keystrokes("3");
    it.until(|it| it.listed().len() == 4);
    it
}

impl Desk {
    /// The processes of the list in sight.
    pub fn listed(&mut self) -> Vec<u32> {
        self.read(|it| {
            let of = |it: &Item| match it {
                Item::Process(line) => Some(line.row.id().pid),
                _ => None,
            };
            let mut all: Vec<_> = it.items().iter().filter_map(of).collect();
            all.sort_unstable();
            all
        })
    }

    fn offer(&mut self, pid: u32, title: &str) -> Option<Option<String>> {
        self.read(|it| {
            let all = it.offers(it.census_id(pid));
            all.into_iter().find(|it| it.title.starts_with(title)).map(|it| it.why)
        })
    }
}

#[gpui::test]
fn what_the_person_keeps_isnt_left_behind(cx: &mut TestAppContext) {
    let mut it = left(cx);
    assert_eq!(it.offer(1_500, "Keep"), Some(None));
    it.wish(Wish::Keep, 1_500);
    it.until(|it| it.listed() == [1_501, 1_502, 1_503]);
    assert!(it.done().starts_with("Kept “acme-api” (pid 1500)"), "{}", it.done());
    // It is there, and says that it is kept.
    assert_eq!(it.offer(1_500, "Kept"), Some(Some(KEPT.to_owned())));
    assert_eq!(it.offer(1_101, "Keep"), None);
    // Several with one press, and what isn't left behind is none of them.
    it.choose(&[1_501, 1_502]);
    it.page.update_in(&mut it.cx, |it, window, cx| it.wish(Wish::Keep, window, cx));
    it.until(|it| it.listed() == [1_503]);
    it.rest();
    it.cx.simulate_keystrokes("1");
    it.until(|it| it.listed().contains(&1_101));
    it.wish(Wish::Keep, 1_101);
    assert!(it.said().unwrap().starts_with("Keep is for Left Behind"));
    assert_eq!(it.sent(), []);
}

/// Of one checkout, those that are certain; and at the button only those that are
/// still what was shown.
#[gpui::test]
fn all_that_is_certain_goes_with_one_question(cx: &mut TestAppContext) {
    let mut it = left(cx);
    let none = Some(Some(NONE_CERTAIN.to_owned()));
    assert_eq!(it.offer(1_503, "Stop All Certain in This Checkout…"), none);
    // From any row of the checkout, also from one that it leaves alone.
    it.wish(Wish::StopCertain, 1_502);
    assert_eq!(it.question(), "Stop 2 processes left behind in shop?");
    let asked = it.asked().unwrap();
    assert!(asked.is_destructive);
    let line = asked.lines[0].to_string();
    assert!(line.starts_with("acme-api (pid 1500) :3000 — left by “old”, closed at "), "{line}");
    assert!(asked.lines[1].starts_with("acme-jobs (pid 1501) — "));
    assert!(!asked.lines.iter().any(|it| it.contains("1502") || it.contains("1503")));
    it.cx.simulate_keystrokes("enter");
    it.rest();
    assert_eq!(it.sent(), []);

    it.wish(Wish::StopCertain, 1_500);
    it.question();
    let kept = it.read(|it| it.census_id(1_501));
    it.holding.update(&mut it.cx, |it, cx| it.changes(cx, |it| it.keep(&[kept])));
    it.answer("say yes");
    let (title, why) = it.told();
    assert_eq!(title, "Asked to stop: 1 of 2 left behind");
    assert_eq!(why, "Not sent — acme-jobs (pid 1501): you kept it");
    assert_eq!(it.sent(), [Done::Sent(1_500, Signal::Terminate)]);
}

/// The app's end, whether it was asked for or not, forgets neither what was kept
/// nor what is stopped with nobody else who knows.
#[gpui::test]
fn the_next_start_knows_what_was_kept_and_stopped(cx: &mut TestAppContext) {
    let platform = Platform::isolated(App::PREVIEW).unwrap();
    let (computer, context) = computer();
    let kept = computer.add(Program::new(1_500, 1, "acme-api"));
    let stopped = computer.add(Program::new(1_501, 1, "acme-jobs").stopped());
    let went_on = computer.add(Program::new(1_502, 1, "acme-stays"));
    let mut read = Read::of(&computer);
    let first = read.everything(&context);

    let holding = cx.new(|_| Holding::open(&platform));
    holding.update(cx, |it, cx| {
        it.reads(&first, cx);
        it.changes(cx, |it| {
            it.keep(&[kept]);
            for id in [stopped, went_on] {
                it.held.suspended(vec![(Aim::new(id, None), "it".into())], first.now.clock);
            }
        });
    });
    cx.run_until_parked();
    let file = platform.folders().path(Folder::Support).join("activity-identities.json");
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("1500") && !written.contains("acme"), "{written}");

    // It crashed. A reading of one pane says nothing of the others' end.
    let next = cx.new(|_| Holding::open(&platform));
    let again = read.everything(&context);
    next.update(cx, |it, cx| it.reads(&again, cx));
    next.read_with(cx, |it, _| {
        let of = |it: Vec<(Aim, String)>| it.into_iter().map(|it| it.1).collect::<Vec<_>>();
        assert_eq!(of(it.members()), ["acme-jobs"]);
        let mut known = context.clone();
        it.fill(&mut known);
        assert_eq!(known.kept, HashSet::from([kept]));
    });

    // At its end only what the person wants stopped stays written as that.
    next.update(cx, |it, _| it.quits());
    let after = cx.new(|_| Holding::open(&platform));
    after.update(cx, |it, cx| it.reads(&read.everything(&context), cx));
    assert_eq!(after.read_with(cx, |it, _| it.members().len()), 0);
    assert_eq!(computer.done(), []);
}
