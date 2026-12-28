//! What agents are given of the clusters, with the settings of now.

use futures::FutureExt as _;

use super::*;
use crate::Asker;

fn is_production(clusters: &overterm_kube_agents::Clusters, name: &str) -> bool {
    clusters.contexts.get(name).expect(name).is_production()
}

/// The files are read on another thread. Whenever the person marks a context meanwhile, no
/// agent hears that it is nobody's production.
#[gpui::test]
fn a_mark_that_comes_while_the_files_are_read_counts(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = server();
    let mut was_before = 0;
    for steps in 0..30 {
        let (clusters, _) = cx.update(|cx| made(&fake, options(), cx));
        let asker = cx.update(|cx| Asker::new(&clusters, cx));
        let mut asked = asker.clusters();
        for _ in 0..steps {
            cx.executor().tick();
        }
        let early = (&mut asked).now_or_never();
        let mut marked = options();
        marked.contexts.insert("fake-dev".into(), marked.contexts["fake-prod"].clone());
        clusters.update(cx, |it, cx| it.set(marked, cx));
        if let Some(early) = early {
            assert!(!is_production(&early.unwrap(), "fake-dev"), "nobody had marked it");
            continue;
        }
        was_before += 1;
        cx.run_until_parked();
        let given = asked.now_or_never().expect("an answer").unwrap();
        assert!(is_production(&given, "fake-dev"), "after {steps} steps");
        assert!(is_production(&given, "fake-prod"));
    }
    assert!(was_before > 1, "it was always there already");
}

#[gpui::test]
fn what_is_switched_off_gives_agents_nothing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = server();
    let off = Options { is_on: false, ..options() };
    let (clusters, doors) = cx.update(|cx| made(&fake, off, cx));
    let asker = cx.update(|cx| Asker::new(&clusters, cx));
    let asked = asker.clusters();
    cx.run_until_parked();
    let why = asked.now_or_never().expect("an answer").err().unwrap();
    assert!(why.contains("Kubernetes is off"), "{why}");
    assert!(doors.lock().unwrap().opened.is_empty());
}

/// So it is for whoever has them read before a change: an older reading that comes late
/// takes no mark away.
#[gpui::test]
fn an_older_reading_that_comes_late_is_none(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = server();
    for steps in 0..12 {
        let (clusters, _) = cx.update(|cx| made(&fake, options(), cx));
        let first = clusters.update(cx, |it, cx| it.look_once(cx)).unwrap();
        cx.run_until_parked();
        drop(first);
        let again = clusters.update(cx, |it, cx| it.read_now(cx));
        for _ in 0..steps {
            cx.executor().tick();
        }
        let mut marked = options();
        marked.contexts.insert("fake-dev".into(), marked.contexts["fake-prod"].clone());
        clusters.update(cx, |it, cx| it.set(marked, cx));
        let look = clusters.update(cx, |it, cx| it.look_once(cx)).unwrap();
        cx.run_until_parked();
        let is_so = |it: &Clusters, _: &App| it.contexts.get("fake-dev").unwrap().is_production();
        assert!(clusters.read_with(cx, is_so), "after {steps} steps");
        drop((again, look));
    }
}

/// Where the page tries no way to a cluster, an agent doesn't either.
#[gpui::test]
fn where_no_cluster_can_be_reached_agents_hear_why(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = server();
    let (clusters, doors) = cx.update(|cx| made(&fake, options(), cx));
    clusters.update(cx, |it, _| it.cannot = Some(clusters::NOT_ON_WINDOWS));
    let asker = cx.update(|cx| Asker::new(&clusters, cx));
    let asked = asker.clusters();
    cx.run_until_parked();
    let why = asked.now_or_never().expect("an answer").err().unwrap();
    assert_eq!(why, clusters::NOT_ON_WINDOWS);
    assert!(doors.lock().unwrap().opened.is_empty());
}
