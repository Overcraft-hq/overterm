use proptest::prelude::*;

use super::*;

const START: i64 = 1_800_000_000_000;
const APART: Duration = Duration::from_secs(15);

fn now(seconds: u64) -> Now {
    Now { since: Duration::from_secs(1_000 + seconds), clock: START + seconds as i64 * 1_000 }
}

fn point(seconds: u64, cpu: f64) -> Point {
    Point { at: now(seconds).clock, usage: Usage { cpu, memory: cpu * 1024.0 } }
}

fn pod(name: &str) -> Key {
    Key::Pod(PodKey::new("shop", name))
}

fn take(ring: &mut Ring, key: &Key, kept: Kept, seconds: u64, cpu: f64) -> bool {
    ring.take(key, kept, point(seconds, cpu), APART, now(seconds))
}

/// When each sample was, in seconds, a run after another.
fn times(runs: &[Vec<Point>]) -> Vec<Vec<i64>> {
    let of = |run: &Vec<Point>| run.iter().map(|point| (point.at - START) / 1_000).collect();
    runs.iter().map(of).collect()
}

#[test]
fn the_same_sample_is_taken_once_and_a_pause_is_a_gap() {
    let mut ring = Ring::default();
    let api = pod("api");
    for (at, is_new) in
        [(0, true), (0, false), (15, true), (10, false), (30, true), (67, true), (105, true)]
    {
        assert_eq!(take(&mut ring, &api, Kept::Page, at, 1.0), is_new, "{at}");
    }
    // Two and a half times fifteen seconds are none yet.
    assert_eq!(times(&ring.runs(&api, now(105))), [vec![0, 15, 30, 67], vec![105]]);
    // One that comes once a minute has no gaps for that.
    let slow = Duration::from_secs(60);
    for at in [0, 60, 120] {
        ring.take(&Key::Cluster, Kept::List, point(at, 1.0), slow, now(at));
    }
    assert_eq!(ring.runs(&Key::Cluster, now(120)).len(), 1);
}

#[test]
fn each_goes_back_as_far_as_it_is_shown() {
    let mut ring = Ring::default();
    let (api, node) = (pod("api"), Key::Node("node-1".into()));
    for at in (0..3_600).step_by(5) {
        for (key, kept) in [(&api, Kept::Page), (&api, Kept::List), (&node, Kept::List)] {
            take(&mut ring, key, kept, at, at as f64);
        }
    }
    let count = |runs: Vec<Vec<Point>>| runs.iter().map(Vec::len).sum::<usize>();
    assert_eq!(count(ring.runs(&api, now(3_600))), SAMPLES);
    assert_eq!((count(ring.row(&api)), count(ring.row(&node))), (ROW, SAMPLES));
    let mut ring = Ring::default();
    for at in (0..3_600).step_by(60) {
        ring.take(&api, Kept::Page, point(at, 1.0), Duration::from_secs(60), now(at));
    }
    let runs = times(&ring.runs(&api, now(3_600)));
    assert_eq!((runs[0][0], runs[0].len()), (3_540 - 900, 16), "fifteen minutes");
}

#[test]
fn a_minute_is_its_least_its_mean_and_its_most() {
    let mut ring = Ring::default();
    let api = pod("api");
    for (at, cpu) in [(1, 1.0), (15, 4.0), (59, 1.0), (60, 7.0)] {
        take(&mut ring, &api, Kept::Page, at, cpu);
    }
    let minutes = ring.minutes(&api, now(60));
    let [first, second] = &minutes[..] else { panic!("{minutes:?}") };
    let cpu = |minute: &Minute| (minute.least.cpu, minute.mean.cpu, minute.most.cpu);
    assert_eq!((first.at, first.samples, cpu(first)), (START, 3, (1.0, 2.0, 4.0)));
    assert_eq!((second.at - START, cpu(second)), (60_000, (7.0, 7.0, 7.0)));
    assert_eq!(first.most.memory, 4_096.0);
    // For six hours, and of a list's row none.
    for at in (0..8 * 3_600).step_by(60) {
        take(&mut ring, &api, Kept::Page, at, 1.0);
        take(&mut ring, &pod("web"), Kept::List, at, 1.0);
    }
    assert_eq!(ring.minutes(&api, now(8 * 3_600)).len(), MINUTES);
    assert_eq!(ring.minutes(&pod("web"), now(8 * 3_600)), []);
}

#[test]
fn a_sum_is_of_what_was_sampled() {
    let mut ring = Ring::default();
    let shop = Key::Workload(WorkloadKey::new("shop", "Deployment", "api"));
    let mut sum = |members: &[(&'static str, u64, f64)], at| {
        let members: Vec<_> =
            members.iter().map(|(name, at, cpu)| (*name, point(*at, *cpu))).collect();
        ring.take_sum(&shop, Kept::Page, members, APART, now(at))
    };
    assert!(sum(&[("a", 0, 1.0), ("b", 5, 2.0)], 10));
    assert!(!sum(&[("b", 5, 2.0), ("a", 0, 1.0)], 25), "the same, in another order");
    assert!(sum(&[("a", 15, 1.0), ("b", 5, 3.0)], 25), "one of them is newer");
    // One that came with an older sample, and one that went.
    assert!(sum(&[("a", 15, 1.0), ("b", 5, 3.0), ("c", 2, 5.0)], 30));
    assert!(sum(&[("a", 15, 1.0)], 40));
    assert!(!sum(&[], 50));
    let runs = ring.runs(&shop, now(50));
    let said: Vec<_> =
        runs[0].iter().map(|point| ((point.at - START) / 1_000, point.usage.cpu)).collect();
    assert_eq!(said, [(5, 3.0), (15, 4.0), (16, 9.0), (17, 1.0)]);
}

#[test]
fn a_page_is_remembered_for_an_hour_and_a_row_for_as_long_as_it_shows() {
    let mut ring = Ring::default();
    let (api, web) = (pod("api"), pod("web"));
    take(&mut ring, &api, Kept::Page, 0, 1.0);
    take(&mut ring, &api, Kept::List, 0, 9.0);
    take(&mut ring, &web, Kept::List, 0, 1.0);
    take(&mut ring, &Key::Cluster, Kept::List, 0, 1.0);
    ring.tidy(now(900));
    assert_eq!((ring.row(&web).len(), ring.row(&Key::Cluster).len()), (1, 1));
    // The page's before the row's, while it is remembered.
    assert_eq!(ring.runs(&api, now(3_600))[0][0].usage.cpu, 1.0);
    assert_eq!(ring.runs(&api, now(3_601))[0][0].usage.cpu, 9.0);
    assert_eq!((ring.minutes(&api, now(3_601)), ring.pages(now(3_601)).count()), (vec![], 0));
    ring.tidy(now(3_601));
    assert!(ring.is_empty());
}

#[test]
fn the_pages_that_were_left_first_make_room() {
    let mut ring = Ring::default();
    let name = |at: usize| pod(&format!("api-{at}"));
    for at in 0..PAGES {
        take(&mut ring, &name(at), Kept::Page, at as u64, 1.0);
    }
    take(&mut ring, &name(0), Kept::Page, 900, 1.0);
    take(&mut ring, &pod("new"), Kept::Page, 901, 1.0);
    let has = |key: &Key| !ring.minutes(key, now(901)).is_empty();
    assert!(has(&name(0)) && !has(&name(1)) && has(&name(2)) && has(&pod("new")));
}

#[test]
fn all_of_it_has_an_end() {
    let mut ring = Ring::default();
    let name = |at: usize| pod(&format!("a-deployment-of-some-length-7d9f8c6b5-{at:05}"));
    // As many rows as a big cluster has, each with all it may have: that is within bounds.
    for tick in 0..ROW as u64 {
        for at in 0..5_000 {
            take(&mut ring, &name(at), Kept::List, tick * 15, 1.0);
        }
    }
    ring.tidy(now(900));
    assert_eq!(ring.lists.len(), 5_000, "{}", ring.size());
    // More than there is room for: the ones with the shortest story go first.
    for at in 5_000..30_000 {
        take(&mut ring, &name(at), Kept::List, 901, 1.0);
    }
    take(&mut ring, &Key::Cluster, Kept::List, 901, 1.0);
    take(&mut ring, &pod("mine"), Kept::Page, 901, 1.0);
    ring.tidy(now(901));
    let long = ring.lists.values().filter(|series| series.samples.len() == ROW).count();
    assert!(ring.lists.len() < 30_000, "{}", ring.size());
    assert!(long == 5_000 || long == ring.lists.len() - 1, "{long} of {}", ring.lists.len());
    assert!(
        !ring.row(&Key::Cluster).is_empty() && !ring.minutes(&pod("mine"), now(901)).is_empty()
    );
}

#[test]
fn a_clock_that_is_nonsense_ends_nothing() {
    let mut ring = Ring::default();
    let api = pod("api");
    for at in [i64::MIN, -5, 0, i64::MAX] {
        ring.take(&api, Kept::Page, Point { at, usage: Usage::default() }, APART, now(0));
        ring.take_sum(
            &Key::Cluster,
            Kept::Page,
            [("a", Point { at, usage: Usage::default() })],
            APART,
            now(0),
        );
    }
    assert!(!ring.runs(&api, now(0)).is_empty());
}

proptest! {
    /// Whatever comes: in order, no more than fits, and no more than there is room for.
    #[test]
    fn what_is_kept_is_in_order(
        samples in prop::collection::vec((0..40_u64, 0..3_u8, 0.0..9.0_f64), 0..300),
    ) {
        let mut ring = Ring::default();
        let mut at = 0;
        for (after, which, cpu) in samples {
            at += after;
            let key = pod(["a", "b", "c"][usize::from(which)]);
            take(&mut ring, &key, Kept::Page, at, cpu);
        }
        for name in ["a", "b", "c"] {
            let runs = ring.runs(&pod(name), now(at));
            prop_assert!(runs.iter().all(|run| !run.is_empty()));
            let all: Vec<_> = runs.concat();
            prop_assert!(all.is_sorted_by(|a, b| a.at < b.at) && all.len() <= SAMPLES);
            for pair in runs.windows(2) {
                let (before, after) = (pair[0].last().unwrap(), pair[1][0]);
                prop_assert!(after.at - before.at > 37_500);
            }
            let minutes = ring.minutes(&pod(name), now(at));
            prop_assert!(minutes.is_sorted_by(|a, b| a.at < b.at));
            for minute in minutes {
                let Minute { least, mean, most, .. } = minute;
                prop_assert!(least.cpu <= mean.cpu + 1e-5 && mean.cpu <= most.cpu + 1e-5);
            }
        }
    }
}
