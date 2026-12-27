use super::*;
use crate::caches::{Cache, Docker};
use crate::made::GB;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn zoned(text: &str) -> ZonedDateTime {
    at(text).to_zoned_datetime(jiff::tz::TimeZone::UTC)
}

const NOW: &str = "2026-12-01T12:00:00Z";

fn figures(build: u64, dependencies: u64, source: u64) -> Figures {
    let sizes =
        [(Class::Build, build), (Class::Dependencies, dependencies), (Class::Source, source)];
    Figures {
        size: build + dependencies + source,
        by_class: sizes.into_iter().filter(|(_, size)| *size > 0).collect(),
        ..Figures::default()
    }
}

fn known() -> Vec<Checkout> {
    let one = |path: &str, branch: &str| Checkout {
        path: path.into(),
        repository: "/w/shop".into(),
        branch: Some(branch.to_owned()),
        ..Checkout::default()
    };
    vec![one("/w/shop", "main"), one("/w/api", "api")]
}

fn taken(main: Figures, api: Figures, when: &str) -> Checkpoint {
    let figures = [("/w/shop".into(), main), ("/w/api".into(), api)].into();
    Checkpoint::of(&known(), &figures, None, at(when))
}

fn part(id: &str, name: &str, size: u64) -> Part {
    Part { id: id.to_owned(), name: name.to_owned(), size }
}

fn one(build: u64, when: Timestamp) -> Checkpoint {
    let figures = [("/w/api".into(), figures(build, 0, 0))].into();
    Checkpoint::of(&known(), &figures, None, when)
}

fn empty(when: Timestamp) -> Checkpoint {
    Checkpoint { checkouts: vec![], ..one(1, when) }
}

#[test]
fn two_readings_say_what_grew_by_checkout_and_class() {
    let then = taken(figures(GB, 2 * GB, GB / 2), figures(2 * GB, GB, 0), "2026-11-30T12:00:00Z");
    let now = taken(figures(GB, GB, GB / 2 + 50_000_000), figures(11_100_000_000, GB, 0), NOW);
    assert_eq!(then.checkouts[1].name, "shop · api");
    let lines = lines(&now, &then);
    let names: Vec<&str> = lines.iter().map(|line| &*line.name).collect();
    assert_eq!(names, ["shop · api — Build output", "shop · main — Dependencies"]);
    assert_eq!(lines[0].delta(), Some(9_100_000_000));
    assert_eq!(lines[1].copied(), "shop · main — Dependencies\t−1 GB");
    let said = summary(&lines, then.at, &zoned(NOW));
    assert_eq!(said, "+9.1 GB of build output since yesterday");
    let said = summary(&lines[1..], then.at, &zoned(NOW));
    assert_eq!(said, "Nothing grew by 104.9 MB or more since yesterday — some shrank");
}

#[test]
fn a_reading_that_was_cut_short_or_changed_is_in_no_checkpoint() {
    let cut = Figures { is_partial: true, ..figures(GB, 0, 0) };
    let stale = Figures { is_stale: true, ..figures(GB, 0, 0) };
    assert!(taken(cut, stale, NOW).is_empty());
    let kept = Figures { kept: Some(at(NOW)), ..figures(GB, 0, 0) };
    let one = taken(kept, figures(GB, 0, 0), NOW);
    assert_eq!(one.checkouts.len(), 1);
    let only = [PathBuf::from("/w/shop")].into();
    let figures = [("/w/api".into(), figures(GB, 0, 0))].into();
    assert!(Checkpoint::of(&known(), &figures, Some(&only), at(NOW)).is_empty());
}

#[test]
fn tools_agents_and_the_rest_are_compared_when_both_have_them() {
    let mut then = empty(at("2026-11-20T12:00:00Z"));
    then.tools = Some(vec![part("docker-build", "Docker build cache", GB)]);
    then.agents = Some(vec![part("agent:claude", "Claude Code transcripts", 100_000_000)]);
    then.elsewhere = Some(300 * GB);
    let mut now = one(2 * GB, at(NOW));
    now.tools = Some(vec![
        part("docker-build", "Docker build cache", 7 * GB),
        part("npm", "npm cache", 3 * GB),
    ]);
    now.agents = Some(vec![part("agent:claude", "Claude Code transcripts", 500_000_000)]);
    now.elsewhere = Some(302_300_000_000);
    let all = lines(&now, &then);
    let names: Vec<&str> = all.iter().map(|line| &*line.name).collect();
    let expected = [
        "Docker build cache",
        "Elsewhere — not read",
        "Claude Code transcripts",
        "npm cache",
        "shop · api",
    ];
    assert_eq!(names, expected);
    assert_eq!((all[3].delta(), all[4].delta()), (None, None), "they weren't listed then");
    let said = summary(&all, then.at, &zoned(NOW));
    assert_eq!(said, "Docker build cache +6 GB since Nov 20");
    then.tools = None;
    then.elsewhere = None;
    assert!(
        lines(&now, &then)
            .iter()
            .all(|line| { !matches!(line.subject, Subject::Tool(_) | Subject::Elsewhere) })
    );
    let said = summary(&[], at(NOW), &zoned(NOW));
    assert_eq!(said, "Nothing grew or shrank by 104.9 MB or more since today 12:00");
}

#[test]
fn one_an_hour_is_kept_and_what_the_newer_one_didnt_read_stays() {
    let now = zoned(NOW);
    let ago = |minutes| at(NOW) - SignedDuration::from_mins(minutes);
    let mut all = Checkpoints::default();
    assert!(all.add(one(1, ago(120)), &now));
    assert!(all.add(one(2, ago(90)), &now));
    assert_eq!((all.list().len(), all.list()[0].checkouts[0].total), (1, 2));
    assert!(!all.add(one(2, ago(72)), &now), "nothing is new");
    let tools = Checkpoint { tools: Some(vec![part("npm", "npm cache", 5)]), ..empty(ago(66)) };
    assert!(all.add(tools, &now));
    assert_eq!((all.list().len(), all.list()[0].checkouts.len()), (1, 1));
    assert!(all.list()[0].tools.is_some());
    assert!(all.add(one(2, ago(0)), &now));
    assert_eq!(all.list().len(), 2);
    assert!(!all.add(empty(ago(0)), &now));
}

#[test]
fn hours_for_two_days_then_days_for_ninety() {
    let now = zoned(NOW);
    let hours = (0..24 * 100).rev().map(|hour| one(1, at(NOW) - SignedDuration::from_hours(hour)));
    let mut all = Checkpoints { list: hours.collect() };
    all.prune(&now);
    let ages: Vec<i64> =
        all.list().iter().map(|one| at(NOW).duration_since(one.at).as_hours()).collect();
    assert!(ages.len() <= MOST && ages.is_sorted_by(|a, b| a > b), "{ages:?}");
    assert_eq!(ages.iter().filter(|age| **age <= 48).count(), 49);
    // The last hour of its day.
    assert_eq!(ages[0], 90 * 24 - 11);
    let baseline = |list: &[i64]| {
        let list = list.iter().map(|hours| one(1, at(NOW) - SignedDuration::from_hours(*hours)));
        let all = Checkpoints { list: list.collect() };
        all.baseline(at(NOW)).map(|one| at(NOW).duration_since(one.at).as_hours())
    };
    assert_eq!(baseline(&[50, 30, 2]), Some(30));
    assert_eq!(baseline(&[5, 2]), Some(5));
    assert_eq!(baseline(&[-3]), None);
}

#[test]
fn one_keeps_the_largest() {
    let many = (0..500).map(|number| Sizes {
        path: format!("/w/{number}").into(),
        name: number.to_string(),
        by_class: BTreeMap::new(),
        total: number,
    });
    let one = Checkpoint { checkouts: many.collect(), ..empty(at(NOW)) }.bounded();
    assert_eq!((one.checkouts.len(), one.checkouts[0].total), (MOST_CHECKOUTS, 499));
}

#[test]
fn they_are_there_in_the_next_run() {
    let folder = tempfile::tempdir().unwrap();
    let now = zoned(NOW);
    let mut all = Checkpoints::load(folder.path(), &now);
    let mut one = one(3 * GB, at(NOW));
    one.agents = Some(vec![part("agent:codex", "Codex sessions", 1)]);
    one.elsewhere = Some(7);
    all.add(one, &now);
    all.save(folder.path()).unwrap();
    assert_eq!(Checkpoints::load(folder.path(), &now), all);
    Checkpoints::forget(folder.path()).unwrap();
    assert_eq!(Checkpoints::load(folder.path(), &now), Checkpoints::default());
}

#[test]
fn one_goes_from_one_to_the_next() {
    let times = ["2026-11-29T12:00:00Z", "2026-11-30T12:00:00Z", NOW].map(at);
    let all = Checkpoints { list: times.iter().map(|when| one(1, *when)).collect() };
    assert_eq!(all.step(times[1], true).unwrap().at, times[2]);
    assert_eq!(all.step(times[1], false).unwrap().at, times[0]);
    assert_eq!(all.step(times[2], true), Err("Already the latest checkpoint"));
    assert_eq!(all.step(times[0], false), Err("Already the earliest checkpoint kept"));
    assert_eq!(Checkpoints::default().step(times[0], true), Err(NONE));
}

#[test]
fn since_when_in_words() {
    let now = zoned("2026-12-01T14:45:00Z");
    assert_eq!(since(at("2026-12-01T14:44:00Z"), &now), "since today 14:44");
    assert_eq!(since(at("2026-11-30T00:01:00Z"), &now), "since yesterday");
    assert_eq!(since(at("2026-11-04T14:44:00Z"), &now), "since Nov 4");
}

#[test]
fn a_checkpoint_has_the_tools_the_agents_and_the_rest() {
    let row = |id: &str, clean: Clean, size: u64| {
        Row::of_size(Cache::new(id, id, vec!["/h/x".into()], clean, ""), size)
    };
    let no = || Clean::Nothing(String::new());
    let mut tools = List::default();
    let all = [
        row("npm", no(), 3 * GB),
        row("lib-caches", no(), 9 * GB),
        row("docker-build", Clean::Docker, 5 * GB),
        Row { is_partial: true, ..row("gradle", no(), GB) },
        Row { size: None, ..row("downloads-installers", Clean::Look(String::new()), 0) },
    ];
    tools.list(all.iter().map(|row| row.cache.clone()).collect());
    tools.set_docker(Some(Docker { build_cache: 5 * GB, ..Docker::default() }));
    all.into_iter().filter(|row| row.cache.clean != Clean::Docker).for_each(|row| tools.take(row));
    assert_eq!(tools.listed(), 4 * GB);

    let space = Space { available: 80 * GB, total: 100 * GB, plain: None };
    let read = taken(figures(GB, 0, 0), figures(2 * GB, 0, 0), NOW);
    let now = read.clone().with_tools(&tools).with_rest(&space, &tools, 2);
    let ids: Vec<&str> = now.tools.iter().flatten().map(|part| &*part.id).collect();
    assert_eq!(ids, ["npm", "lib-caches", "docker-build"], "whole ones only");
    assert_eq!(now.elsewhere, Some(13 * GB));
    let one_more = read.clone().with_tools(&tools).with_rest(&space, &tools, 3);
    assert_eq!(one_more.elsewhere, None, "a checkout isn't read yet");
    assert_eq!(read.clone().with_rest(&space, &tools, 2).elsewhere, None);

    let kept = |all: Vec<Row>| {
        let mut list = List::default();
        list.list(all.iter().map(|row| row.cache.clone()).collect());
        all.into_iter().for_each(|row| list.take(row));
        read.clone().with_agents(&list).agents
    };
    let rows = || vec![row("agent:claude:a", no(), GB), row("agent:claude:b", no(), GB)];
    let mut more = rows();
    more.push(row("agent:worktree:/w/x", no(), 7 * GB));
    assert_eq!(kept(more), Some(vec![part("agent:claude", "Claude Code transcripts", 2 * GB)]));
    let mut cut = rows();
    cut[1].is_partial = true;
    assert_eq!(kept(cut), None);
    assert_eq!(kept(Vec::new()), Some(Vec::new()));
}
