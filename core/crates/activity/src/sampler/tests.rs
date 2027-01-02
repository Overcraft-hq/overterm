//! Over a made-up computer, in real time: an hour is a pace that never comes.

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;
use crate::context::{Pane, Tab, TabId, Title};
use crate::made::{Program, one_pane};
use crate::process::{Id, Os};
use crate::snapshot::Level;
#[cfg(unix)]
use crate::system::child::Own;
use crate::system::child::eventually;

const NEVER: Duration = Duration::from_secs(3_600);
const OFTEN: Duration = Duration::from_millis(5);
const WEB: TabId = TabId(1);
const LOGS: TabId = TabId(2);

struct Watched {
    computer: Computer,
    sampler: Sampler,
    woken: Arc<AtomicUsize>,
}

/// Two panes: `pane-a` of the tab “web” and `pane-b` of “logs”.
fn watched() -> Watched {
    let (computer, mut context) = one_pane(Os::Mac);
    let login = computer.add(Program::new(1_200, 1_000, "login").root().on(4));
    computer.add(Program::new(1_201, 1_200, "zsh").on(4));
    context.tabs.push(Tab::new(LOGS, Title::masked("logs", &Bullets)));
    let root = Some(login);
    context.panes.push(Pane { tag: "pane-b".into(), tab: LOGS, root, terminal: Some(4) });
    let woken = Arc::new(AtomicUsize::new(0));
    let wakes = woken.clone();
    let wake = move || {
        wakes.fetch_add(1, Ordering::Relaxed);
    };
    let sampler = Sampler::made(&computer, wake);
    sampler.set_context(context);
    Watched { computer, sampler, woken }
}

impl Watched {
    /// How many readings there have been.
    fn made(&self) -> u64 {
        self.sampler.latest().map_or(0, |latest| latest.number)
    }

    fn reaches(&self, number: u64) -> bool {
        eventually(|| self.made() >= number)
    }

    fn tags(&self) -> Vec<Arc<str>> {
        self.sampler.latest().unwrap().panes.iter().map(|pane| pane.tag.clone()).collect()
    }

    /// The next reading waits inside until what this returns is dropped, and
    /// has begun when this returns.
    fn hold(&self, read: impl FnOnce()) -> mpsc::Sender<()> {
        let (begun, has_begun) = mpsc::channel();
        let (release, is_released) = mpsc::channel::<()>();
        self.computer.before("processes", move |_| {
            begun.send(()).unwrap();
            let _ = is_released.recv();
        });
        read();
        has_begun.recv().unwrap();
        release
    }
}

fn panes(of: TabId) -> Demand {
    Demand::of([&Level::Panes(Some(BTreeSet::from([of])))])
}

fn all_panes() -> Demand {
    Demand::of([&Level::Panes(None)])
}

#[test]
fn one_reading_serves_all_who_look_as_often_as_one_of_them_wants() {
    let watched = watched();
    let window = watched.sampler.want(panes(WEB), NEVER);
    assert!(watched.reaches(1));
    assert_eq!(watched.tags(), ["pane-a".into()]);
    let details = watched.sampler.want(panes(LOGS), OFTEN);
    assert!(watched.reaches(6));
    assert_eq!(watched.tags(), ["pane-a".into(), "pane-b".into()]);
    drop((window, details));
    assert!(eventually(|| !watched.sampler.is_running()));
    let made = watched.made();
    assert_eq!(watched.computer.asked("processes") as u64, made, "one list a reading");
    assert_eq!(watched.woken.load(Ordering::Relaxed) as u64, made);
}

#[test]
fn nothing_is_read_while_nobody_looks() {
    let watched = watched();
    assert!(!watched.sampler.is_running());
    let want = watched.sampler.want(all_panes(), OFTEN);
    assert!(watched.reaches(2));
    drop(want);
    assert!(eventually(|| !watched.sampler.is_running()), "its thread is gone");
    watched.computer.asked("processes");
    thread::sleep(OFTEN * 10);
    assert_eq!(watched.computer.asked("processes"), 0);
    // Another who looks begins anew.
    let made = watched.made();
    let _want = watched.sampler.want(all_panes(), OFTEN);
    assert!(watched.reaches(made + 1));
}

#[test]
fn only_who_wants_more_is_answered_early_and_once_for_a_burst() {
    let watched = watched();
    let shell = Id::new(1_101, 1_101_000);
    let page = watched.sampler.want(panes(WEB), NEVER);
    assert!(watched.reaches(1));
    let mut scrolled = panes(WEB);
    scrolled.add(&Level::Focus(HashSet::from([shell])));
    page.change(scrolled, NEVER);
    // As often, and less.
    let _more = watched.sampler.want(panes(WEB), NEVER);
    assert!(watched.sampler.0.state().schedule.next.unwrap() > Instant::now() + NEVER / 2);
    let window = watched.sampler.want(panes(WEB), NEVER);
    for _ in 0..3 {
        window.change(panes(LOGS), NEVER);
    }
    assert!(watched.reaches(2));
    let latest = watched.sampler.latest().unwrap();
    assert!(latest.pane("pane-b").is_some());
    assert_eq!(latest.demand.focus, HashSet::from([shell]), "read with it");
    let next = watched.sampler.0.state().schedule.next.unwrap();
    assert!(next > Instant::now() + NEVER / 2, "one reading for the burst");
    assert_eq!(watched.computer.asked("processes"), 2);
}

#[test]
fn a_panes_shell_is_read_as_soon_as_it_is_known() {
    let watched = watched();
    let known = watched.sampler.context();
    let mut context = (*known).clone();
    context.panes[0].root = None;
    watched.sampler.set_context(context);
    let _want = watched.sampler.want(panes(WEB), NEVER);
    assert!(watched.reaches(1));
    assert!(watched.sampler.latest().unwrap().pane("pane-a").unwrap().tree.is_empty());
    // Another tab's title is no reason, nor is a pane that nobody looks at.
    let mut other = (*watched.sampler.context()).clone();
    other.tabs[1].title = Title::masked("other", &Bullets);
    other.panes[1].root = None;
    watched.sampler.set_context(other);
    let next = || watched.sampler.0.state().schedule.next;
    assert!(next().unwrap() > Instant::now() + NEVER / 2);
    watched.sampler.set_context((*known).clone());
    assert!(watched.reaches(2));
    assert!(!watched.sampler.latest().unwrap().pane("pane-a").unwrap().tree.is_empty());
}

#[test]
fn whoever_comes_during_a_reading_gets_one_of_their_own() {
    let watched = watched();
    let mut want = None;
    let held = watched.hold(|| want = Some(watched.sampler.want(panes(WEB), NEVER)));
    let _more = watched.sampler.want(panes(LOGS), NEVER);
    drop(held);
    assert!(watched.reaches(2));
    assert_eq!(watched.tags(), ["pane-a".into(), "pane-b".into()]);
}

#[test]
fn a_question_is_answered_by_the_last_reading_while_that_is_young() {
    let watched = watched();
    let Watched { computer, sampler, .. } = &watched;
    let second = Duration::from_secs(1);
    let first = sampler.census(second).unwrap();
    assert!(Arc::ptr_eq(&first, &sampler.census(second).unwrap()));
    // What only the panes' reading has isn't asked for: everything has it.
    assert!(Arc::ptr_eq(&first, &sampler.look_up(&panes(WEB), second, |_| true).unwrap()));
    computer.advance(second);
    let later = sampler.census(second).unwrap();
    assert_eq!((first.number, later.number), (1, 2));
    // The computer slept: what ran before says nothing of now.
    computer.sleep(second * 60);
    assert_eq!(sampler.census(second).unwrap().number, 3);
    // It says nothing of what is asked.
    let answers = |snapshot: &Snapshot| snapshot.number > 3;
    assert_eq!(sampler.look_up(&panes(WEB), second, answers).unwrap().number, 4);
    assert!(!sampler.is_running(), "a question leaves nothing behind");
    // A census a moment old is still one, though less was read since.
    assert_eq!(sampler.census(second).unwrap().number, 3);
}

#[test]
fn those_who_ask_at_once_share_a_reading() {
    let watched = watched();
    let (count, sampler) = (4, &watched.sampler);
    thread::scope(|scope| {
        let mut asked = Vec::new();
        let held = watched.hold(|| {
            for _ in 0..count {
                asked.push(scope.spawn(|| sampler.census(NEVER).unwrap().number));
            }
        });
        drop(held);
        for one in asked {
            assert_eq!(one.join().unwrap(), 1);
        }
    });
    assert_eq!(watched.computer.asked("processes"), 1);
}

#[test]
fn a_question_during_a_reading_of_less_reads_everything_once() {
    let watched = watched();
    let mut want = None;
    let held = watched.hold(|| want = Some(watched.sampler.want(panes(WEB), NEVER)));
    thread::scope(|scope| {
        let asked = scope.spawn(|| watched.sampler.census(NEVER).unwrap());
        drop(held);
        let snapshot = asked.join().unwrap();
        assert!(snapshot.demand.everything && snapshot.number == 2);
        assert_eq!(snapshot.panes.len(), 2);
    });
    let next = watched.sampler.0.state().schedule.next.unwrap();
    assert!(next > Instant::now() + NEVER / 2, "it serves those who look too");
}

#[test]
fn a_question_is_answered_in_full_however_many_run() {
    let watched = watched();
    for pid in 2_000..2_900 {
        watched.computer.add(Program::new(pid, 1, "acme-worker"));
    }
    let snapshot = watched.sampler.census(NEVER).unwrap();
    assert_eq!(snapshot.unread, 0);
    assert!((5..=Sampler::ROUNDS as u64).contains(&snapshot.number), "{}", snapshot.number);
    assert_eq!(watched.woken.load(Ordering::Relaxed), 1);
}

#[test]
fn what_a_reading_had_no_time_for_is_read_soon() {
    let watched = watched();
    for pid in 2_000..2_300 {
        watched.computer.add(Program::new(pid, 1, "acme-worker"));
    }
    let _want = watched.sampler.want(Demand::everything(), NEVER);
    assert!(watched.reaches(2));
    assert_eq!(watched.sampler.latest().unwrap().unread, 0);
    assert!(watched.sampler.0.state().schedule.next.unwrap() > Instant::now() + NEVER / 2);
}

#[test]
fn the_schedule_never_hurries_more_than_it_may() {
    let begun = Instant::now();
    let after = |milliseconds| begun + Duration::from_millis(milliseconds);
    let two = Duration::from_secs(2);
    let mut schedule = Schedule::default();
    schedule.hurry(begun);
    assert_eq!(schedule.next, Some(begun), "the first at once");
    schedule.begin(begun);
    schedule.landed(after(10), two, false);
    assert_eq!(schedule.next, Some(after(2_010)));
    schedule.hurry(after(50));
    schedule.hurry(after(60));
    assert_eq!(schedule.next, Some(after(250)));
    schedule.begin(after(250));
    // Hurried while it was being made: it isn't what they asked for.
    schedule.hurry(after(255));
    schedule.landed(after(260), two, false);
    assert_eq!(schedule.next, Some(after(500)));
    schedule.begin(after(4_000));
    schedule.landed(after(4_010), two, false);
    schedule.hurry(after(5_000));
    assert_eq!(schedule.next, Some(after(5_000)), "long enough after the last");
    // Much began: soon again, but not for ever.
    let mut schedule = Schedule::default();
    for _ in 0..Schedule::QUICK {
        schedule.begin(begun);
        schedule.landed(begun, two, true);
        assert_eq!(schedule.next, Some(after(250)));
    }
    schedule.begin(begun);
    schedule.landed(begun, two, true);
    assert_eq!(schedule.next, Some(after(2_000)));
}

#[test]
fn a_busy_computer_is_read_less_often() {
    let watched = watched();
    let mut snapshot = (*watched.sampler.census(NEVER).unwrap()).clone();
    snapshot.is_slowed = true;
    let mut state = State { latest: Some(Arc::new(snapshot)), ..State::default() };
    state.wants.insert(1, (all_panes(), Sampler::EVERY));
    assert_eq!(state.pace(), Sampler::BUSY);
    state.wants.insert(1, (all_panes(), NEVER));
    assert_eq!(state.pace(), NEVER, "who wants less gets less");
}

#[test]
fn an_old_census_is_let_go() {
    let watched = watched();
    let Watched { computer, sampler, .. } = &watched;
    let census = Arc::downgrade(&sampler.census(NEVER).unwrap());
    let read = || sampler.look_up(&panes(WEB), NEVER, |snapshot| !snapshot.demand.everything);
    read().unwrap();
    assert!(census.upgrade().is_some(), "an agent may ask next");
    computer.advance(Sampler::EVERY * 3);
    sampler.look_up(&panes(LOGS), Duration::ZERO, |_| true).unwrap();
    assert!(census.upgrade().is_none());
}

#[test]
fn a_computer_that_lists_nothing_says_so() {
    let watched = watched();
    watched.computer.refuse_list(true);
    assert!(watched.sampler.census(NEVER).is_none());
    let _want = watched.sampler.want(all_panes(), OFTEN);
    for _ in 0..3 {
        assert!(eventually(|| watched.computer.asked("processes") > 0), "it goes on trying");
    }
    assert!(watched.sampler.latest().is_none());
    watched.computer.refuse_list(false);
    assert!(watched.reaches(1));
}

#[test]
fn the_meters_alone_read_no_process() {
    let watched = watched();
    let _want = watched.sampler.want(Demand::of([&Level::Meters]), NEVER);
    assert!(watched.reaches(1));
    let snapshot = watched.sampler.latest().unwrap();
    assert!(snapshot.panes.is_empty() && snapshot.facts.is_empty());
    assert_eq!(watched.computer.asked("usage"), 0);
}

/// This computer, and a program of the test's own that does nothing but count.
#[test]
#[cfg(unix)]
fn a_busy_program_is_seen_to_be() {
    let mut own = Own::start(
        std::process::Command::new("/bin/sh").args(["-c", "echo r; while :; do :; done"]),
    );
    own.says(2);
    let sampler = Sampler::new(Arc::new(Bullets), || ());
    let id = own.process(&*system::here()).id;
    let demand = Demand::of([&Level::Focus(HashSet::from([id]))]);
    let _want = sampler.want(demand, Sampler::EARLIEST);
    let cpu = || {
        let snapshot = sampler.latest()?;
        Some(snapshot.facts.get(&id)?.rates?.cpu)
    };
    // Others may be busy too.
    assert!(eventually(|| cpu().is_some_and(|cpu| cpu > 10.0)), "{:?}", cpu());
    assert!(cpu().unwrap() < 130.0, "{:?}", cpu());
}
