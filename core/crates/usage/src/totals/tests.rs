use std::fs;
use std::path::Path;

use proptest::prelude::*;

use super::*;
use crate::places::Places;
use crate::scan::{Listed, Reply};
use crate::spending::Gathering;

const HOUR: i64 = 3600;
const EPOCH: Timestamp = Timestamp::UNIX_EPOCH;

pub(crate) fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

pub(crate) fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

/// A log and its replies: a session, its folder, and when which model used how
/// much.
pub(crate) type Made<'a> = (&'a str, Option<&'a str>, &'a [(&'a str, &'a str, u32)]);

pub(crate) fn spending(agent: Agent, now: &str, made: &[Made]) -> Spending {
    let mut models: Vec<String> = Vec::new();
    let mut found = Gathering::new(agent, EPOCH, time(now));
    let mut number = 0;
    for (session, folder, replies) in made {
        let replies = replies.iter().map(|(at, model, input)| {
            number += 1;
            let model = (!model.is_empty()).then(|| {
                models.iter().position(|it| it == model).unwrap_or_else(|| {
                    models.push((*model).to_owned());
                    models.len() - 1
                })
            });
            Reply::made(number, moment::seconds(time(at)), model, [*input, 0, 0, 0, 0])
        });
        let (session, folder) = ((*session).to_owned(), folder.map(str::to_owned));
        let path = format!("/logs/{session}.jsonl").into();
        found.add(replies, || Log { session, folder, path });
    }
    found.done(&models, Missing::default())
}

/// A log that can't be read, last written to at `modified`.
pub(crate) fn unread(folder: &Path, session: Option<&str>, modified: &str, why: Why) -> Unread {
    let path = folder.join(session.unwrap_or("some"));
    fs::write(&path, "").unwrap();
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(moment::on_disk(time(modified))).unwrap();
    Unread { file: Listed::at(path).unwrap(), why, session: session.map(str::to_owned) }
}

fn said(rows: &[Row]) -> Vec<(String, u64)> {
    rows.iter().map(|row| (row.title(), row.sum.tokens().total())).collect()
}

fn owned<const N: usize>(all: [(&str, u64); N]) -> Vec<(String, u64)> {
    all.map(|(name, count)| (name.to_owned(), count)).into()
}

const NOON: &str = "2026-10-15T12:00:00Z";
const EARLIER: &str = "2026-10-15T09:00:00Z";

/// What is used in the most tests: two agents in three folders.
fn both() -> Totals {
    let claude = spending(
        Agent::Claude,
        NOON,
        &[
            ("4f1c2a90-aaaa", Some("/src/api"), &[(EARLIER, "claude-opus-5", 100)]),
            // An agent that the first one started, in a folder below.
            ("4f1c2a90-aaaa", Some("/src/api/core"), &[(NOON, "claude-sonnet-5", 20)]),
            ("77777777-bbbb", Some("/src/apiary"), &[(EARLIER, "claude-opus-5", 300)]),
            ("88888888-cccc", None, &[(EARLIER, "", 7)]),
        ],
    );
    let codex = spending(
        Agent::Codex,
        NOON,
        &[("0199a1b2-dddd", Some("/src/api"), &[(EARLIER, "gpt-5.6-sol", 50)])],
    );
    Totals::of(&[claude, codex], time("2026-10-15T00:00:00Z"), time(NOON), &TimeZone::UTC)
}

#[test]
fn a_folder_below_a_checkout_counts_as_the_checkouts() {
    let rows = both().by_project(&["/src/api".to_owned()]);
    assert_eq!(said(&rows), owned([("apiary", 300), ("api", 170), ("No folder in its log", 7)]));
    assert_eq!(rows[1].of, Of::Project(Some("/src/api".to_owned())));
    assert_eq!(rows[1].detail("/src").as_deref(), Some("~/api"));
    assert_eq!(rows[2].detail("/src"), None);
    assert_eq!(rows[1].sum.models.len(), 3);
    assert_eq!(rows[1].sum.last, Some(time(NOON)));
    // No checkout is known: each folder is its own.
    let names = [("apiary", 300), ("api", 150), ("core", 20), ("No folder in its log", 7)];
    assert_eq!(said(&both().by_project(&[])), owned(names));
}

#[test]
fn a_session_has_what_the_agents_that_it_started_used() {
    let rows = both().by_session(&["/src/api".to_owned()]);
    let names = [
        ("apiary · 77777777", 300),
        ("api · 4f1c2a90", 120),
        ("api · 0199a1b2", 50),
        ("No folder · 88888888", 7),
    ];
    assert_eq!(said(&rows), owned(names));
    let Of::Session { agent, session, project, folder } = &rows[1].of else { panic!() };
    assert_eq!((*agent, session.as_str()), (Agent::Claude, "4f1c2a90-aaaa"));
    assert_eq!((project.as_deref(), folder.as_deref()), (Some("/src/api"), Some("/src/api")));
    assert!(matches!(&rows[2].of, Of::Session { agent: Agent::Codex, .. }));
}

#[test]
fn two_agents_may_call_their_sessions_the_same() {
    let made: &[Made] = &[("one", None, &[(EARLIER, "a", 1)])];
    let spendings = [Agent::Claude, Agent::Codex].map(|agent| spending(agent, NOON, made));
    let totals = Totals::of(&spendings, EPOCH, time(NOON), &TimeZone::UTC);
    assert_eq!(totals.by_session(&[]).len(), 2);
}

#[test]
fn every_model_and_all_of_it() {
    let totals = both();
    let names = [("opus 5", 400), ("gpt 5.6 sol", 50), ("sonnet 5", 20), ("No model named", 7)];
    assert_eq!(said(&totals.by_model()), owned(names));
    assert_eq!(totals.by_model()[0].detail("").as_deref(), Some("claude-opus-5"));
    assert_eq!(totals.sum().tokens().total(), 477);
    assert_eq!(totals.of_agent(Agent::Codex).tokens().total(), 50);
    assert_eq!(totals.of_agent(Agent::Claude).words(), "427");
    assert_eq!((totals.sum().is_at_least, totals.missing()), (false, vec![]));

    let nothing = Totals::of(&[], EPOCH, time(NOON), &TimeZone::UTC);
    assert!(nothing.is_empty() && nothing.by_model().is_empty());
    assert_eq!(nothing.sum(), Sum::default());
}

#[test]
fn a_week_has_eight_days_and_the_empty_ones_too() {
    let made: &[Made] = &[(
        "one",
        None,
        &[
            ("2026-10-08T13:00:00Z", "a", 1),
            ("2026-10-10T23:59:59Z", "a", 2),
            ("2026-10-11T00:00:00Z", "b", 4),
            (NOON, "a", 8),
        ],
    )];
    let now = time(NOON);
    let since = Period::Week.start(now, &TimeZone::UTC);
    assert_eq!(since, time("2026-10-08T12:00:00Z"));
    let totals = Totals::of(&[spending(Agent::Codex, NOON, made)], since, now, &TimeZone::UTC);
    let days = totals.by_day();
    let counts: Vec<u64> = days.iter().map(|day| day.sum.tokens().total()).collect();
    assert_eq!(counts, [1, 0, 2, 4, 0, 0, 0, 8]);
    assert_eq!(days[0].date.to_string(), "2026-10-08");
    assert_eq!(days[7].date.to_string(), "2026-10-15");
    assert_eq!(days[1].sum, Sum::default());

    let month = Period::Month.start(now, &TimeZone::UTC);
    assert_eq!(month, time("2026-09-15T12:00:00Z"));
    assert_eq!(Totals::of(&[], month, now, &TimeZone::UTC).by_day().len(), 31);
}

/// The midnight of the person, wherever it is.
#[test]
fn a_day_begins_at_the_persons_midnight() {
    for (name, before, midnight) in [
        ("UTC", "2026-10-14T23:59:59Z", "2026-10-15T00:00:00Z"),
        ("Europe/Istanbul", "2026-10-14T20:59:59Z", "2026-10-14T21:00:00Z"),
        ("Asia/Kolkata", "2026-10-14T18:29:59Z", "2026-10-14T18:30:00Z"),
        ("Asia/Kathmandu", "2026-10-14T18:14:59Z", "2026-10-14T18:15:00Z"),
        ("America/St_Johns", "2026-10-15T02:29:59Z", "2026-10-15T02:30:00Z"),
        ("Australia/Eucla", "2026-10-14T15:14:59Z", "2026-10-14T15:15:00Z"),
        ("Pacific/Kiritimati", "2026-10-15T09:59:59Z", "2026-10-15T10:00:00Z"),
        ("Pacific/Marquesas", "2026-10-15T09:29:59Z", "2026-10-15T09:30:00Z"),
    ] {
        let (zone, now) = (zone(name), time(NOON));
        assert_eq!(Period::Today.start(now, &zone), time(midnight), "{name}");
        let made: &[Made] = &[("one", None, &[(before, "a", 1), (midnight, "a", 2)])];
        let since = Period::Week.start(now, &zone);
        let days = Totals::of(&[spending(Agent::Claude, NOON, made)], since, now, &zone).by_day();
        let counts: Vec<u64> = days.iter().map(|day| day.sum.tokens().total()).collect();
        assert_eq!(counts.iter().rev().take(2).collect::<Vec<_>>(), [&2, &1], "{name}");
        assert_eq!(days.last().unwrap().date, zone.to_datetime(now).date(), "{name}");
    }
}

/// How many hours each day has, from the first to the last.
fn hours(name: &str, first: &str, last: &str) -> Vec<(String, i64)> {
    let zone = zone(name);
    let at = |date: &str| {
        let noon = date.parse::<Date>().unwrap().at(12, 0, 0, 0);
        noon.to_zoned_datetime(zone.clone()).unwrap().timestamp()
    };
    let all = days(at(first), at(last), &zone);
    let length = |two: &[(Date, u32)]| (two[0].0.to_string(), i64::from(two[1].1 - two[0].1));
    all.windows(2).map(length).map(|(date, seconds)| (date, seconds / 60)).collect()
}

#[test]
fn a_day_on_which_the_clocks_change_is_shorter_or_longer() {
    let is = |hours: Vec<(String, i64)>, expected: [(&str, i64); 3]| {
        assert_eq!(hours, expected.map(|(date, minutes)| (date.to_owned(), minutes)));
    };
    let day = 24 * 60;
    is(
        hours("Europe/Berlin", "2026-03-28", "2026-03-31"),
        [("2026-03-28", day), ("2026-03-29", day - 60), ("2026-03-30", day)],
    );
    is(
        hours("Europe/Berlin", "2026-10-24", "2026-10-27"),
        [("2026-10-24", day), ("2026-10-25", day + 60), ("2026-10-26", day)],
    );
    // By half an hour.
    is(
        hours("Australia/Lord_Howe", "2026-04-04", "2026-04-07"),
        [("2026-04-04", day), ("2026-04-05", day + 30), ("2026-04-06", day)],
    );
    // At midnight: the day begins at one o'clock.
    is(
        hours("America/Santiago", "2026-09-05", "2026-09-08"),
        [("2026-09-05", day), ("2026-09-06", day - 60), ("2026-09-07", day)],
    );
    // Samoa went over the date line and had no 30 December.
    is(
        hours("Pacific/Apia", "2011-12-28", "2012-01-01"),
        [("2011-12-28", day), ("2011-12-29", day), ("2011-12-31", day)],
    );
}

#[test]
fn a_sum_that_may_be_more_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let mut claude = spending(
        Agent::Claude,
        NOON,
        &[
            ("one", Some("/src/api"), &[(EARLIER, "claude-opus-5", 5)]),
            ("two", Some("/src/web"), &[("2026-10-14T09:00:00Z", "claude-opus-5", 3)]),
        ],
    );
    let codex = spending(Agent::Codex, NOON, &[("one", None, &[(EARLIER, "gpt-5.6-sol", 1)])]);
    let now = time(NOON);
    let since = Period::Week.start(now, &TimeZone::UTC);
    let totals = |claude: &Spending, codex: &Spending| {
        Totals::of(&[claude.clone(), codex.clone()], since, now, &TimeZone::UTC)
    };

    // Session two, which nobody wrote to after the 13th.
    let two = unread(folder.path(), Some("two"), "2026-10-13T10:00:00Z", Why::Unreadable);
    claude.missing.logs.push(two);
    let found = totals(&claude, &codex);
    assert_eq!(found.sum().words(), "≥ 9");
    assert_eq!(found.of_agent(Agent::Claude).words(), "≥ 8");
    assert_eq!(found.of_agent(Agent::Codex).words(), "1");
    let at_least = |rows: Vec<Row>| -> Vec<(String, bool)> {
        rows.iter().map(|row| (row.title(), row.sum.is_at_least)).collect()
    };
    let sessions = [("api · one", false), ("web · two", true), ("No folder · one", false)];
    assert_eq!(at_least(found.by_session(&[])), sessions.map(|(it, is)| (it.to_owned(), is)));
    let models = [("opus 5", true), ("gpt 5.6 sol", false)];
    assert_eq!(at_least(found.by_model()), models.map(|(it, is)| (it.to_owned(), is)));
    assert!(found.by_project(&[]).iter().all(|row| row.sum.is_at_least));
    let days: Vec<bool> = found.by_day().iter().map(|day| day.sum.is_at_least).collect();
    let until = if cfg!(windows) { 7 } else { 6 };
    assert_eq!(days, (0..8).map(|day| day < until).collect::<Vec<_>>(), "up to the 13th");
    assert_eq!(found.missing(), ["One of Claude’s logs can’t be read."]);

    // A log of Codex's that doesn't say whose it is, and a reading that ended.
    let mut other = codex.clone();
    other.missing.logs.push(unread(folder.path(), None, NOON, Why::Compressed));
    let found = totals(&claude, &other);
    assert!(found.by_session(&[])[2].sum.is_at_least);
    assert_eq!(found.missing()[1], "One of Codex’s logs is compressed and isn’t read.");
    let mut stopped = codex;
    stopped.missing.is_cancelled = true;
    let found = totals(&claude, &stopped);
    assert!(found.by_day().iter().all(|day| day.sum.is_at_least));
    assert_eq!(found.missing()[0], "Not all logs are read yet.");
}

#[test]
fn what_has_no_price_is_said_and_never_guessed() {
    let million = 1_000_000;
    let made: &[Made] = &[
        ("little", Some("/src/a"), &[(EARLIER, "claude-opus-5", million / 10)]),
        ("much", Some("/src/b"), &[(EARLIER, "nobody-knows-1", 2 * million)]),
        (
            "both",
            Some("/src/c"),
            &[
                (EARLIER, "claude-opus-5", million),
                (EARLIER, "nobody-knows-1", million),
                (NOON, "", 5),
            ],
        ),
    ];
    let since = time("2026-10-14T00:00:00Z");
    let totals = |made| {
        Totals::of(&[spending(Agent::Claude, NOON, made)], since, time(NOON), &TimeZone::UTC)
    };
    let found = totals(made);
    let all = found.sum().estimate();
    assert_eq!(all.words().as_deref(), Some("≈ $5.50 or more"));
    assert_eq!(all.unpriced, 3_000_005);
    // What cost the most is the first, and what has no price the last.
    let rows = found.by_project(&[]);
    let costs = [("c", Some("≈ $5.00 or more")), ("a", Some("≈ $0.50")), ("b", None)];
    let words = |row: &Row| (row.title(), row.sum.estimate().words());
    let expected = costs.map(|(name, words)| (name.to_owned(), words.map(str::to_owned)));
    assert_eq!(rows.iter().map(words).collect::<Vec<_>>(), expected);

    // Days are compared in money only where all of it has a price.
    assert!(!is_in_dollars(&found.by_day()));
    let days = totals(&made[..1]).by_day();
    assert!(is_in_dollars(&days));
    assert_eq!(days[0].sum.estimate().words().as_deref(), Some("≈ $0.00"));
    assert!(!is_in_dollars(&totals(&[]).by_day()));
}

/// Two requests of 60,000 tokens are no long one, however they are added up.
#[test]
fn a_long_request_is_told_before_anything_is_added_up() {
    let made: &[Made] = &[(
        "one",
        None,
        &[
            (EARLIER, "claude-haiku-5-5", 60_000),
            (EARLIER, "claude-haiku-5-5", 60_000),
            (EARLIER, "claude-haiku-5-5", 120_000),
        ],
    )];
    let totals =
        Totals::of(&[spending(Agent::Claude, NOON, made)], EPOCH, time(NOON), &TimeZone::UTC);
    let dollars = totals.sum().estimate().dollars.unwrap();
    assert_eq!(dollars.amount(), 0.006 + 0.006 + 0.06);
}

/// A folder may be called anything, and so may a model.
#[test]
fn names_have_nothing_in_them_that_is_not_seen() {
    let folder = Some("/src/\u{202e}ipa\u{200b}\n");
    let made: &[Made] = &[("\u{2066}abc", folder, &[(EARLIER, "opus\u{1b}[31m\u{202e}", 1)])];
    let totals =
        Totals::of(&[spending(Agent::Claude, NOON, made)], EPOCH, time(NOON), &TimeZone::UTC);
    assert_eq!(totals.by_session(&[])[0].title(), "ipa  · abc");
    assert_eq!(totals.by_project(&[])[0].detail("").as_deref(), Some("/src/ipa "));
    assert_eq!(totals.by_model()[0].title(), "opus[31m");
}

/// From the files on, both agents.
#[test]
fn what_is_in_the_logs_is_in_the_totals() {
    let home = tempfile::tempdir().unwrap();
    let write = |path: &str, lines: &[&str]| {
        let path = home.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, lines.concat()).unwrap();
    };
    write(
        ".claude/projects/-src-api/one.jsonl",
        &[
            r#"{"type":"user","cwd":"relative","sessionId":"one"}"#,
            "\n",
            r#"{"type":"user","cwd":"/src/api/core","sessionId":"one"}"#,
            "\n",
            r#"{"type":"assistant","timestamp":"2026-10-14T20:30:00Z","message":{"id":"a","model":"claude-opus-5","usage":{"input_tokens":3}}}"#,
            "\n",
            r#"{"type":"assistant","timestamp":"2026-10-14T21:30:00Z","message":{"id":"b","model":"claude-opus-5","usage":{"output_tokens":4}}}"#,
            "\n",
        ],
    );
    write(
        ".codex/sessions/2026/10/15/rollout-2026-10-15T09-00-00-two.jsonl",
        &[
            r#"{"timestamp":"2026-10-15T09:00:00Z","type":"session_meta","payload":{"id":"two","cwd":"/src/api"}}"#,
            "\n",
            r#"{"timestamp":"2026-10-15T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.6-sol"}}"#,
            "\n",
            r#"{"timestamp":"2026-10-15T09:00:09Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":10,"output_tokens":2,"total_tokens":12},"last_token_usage":{"input_tokens":10,"output_tokens":2,"total_tokens":12}}}}"#,
            "\n",
        ],
    );
    let places = Places::find(home.path(), |_| None);
    let (mut claude, mut codex) = (Claude::new(places.claude), Codex::new(places.codex));
    let mut read = |period| {
        let never = AtomicBool::new(false);
        let zone = zone("Europe/Istanbul");
        Totals::read((&mut claude, &mut codex), period, time(NOON), &zone, &never)
    };
    // The first reply was yesterday, there.
    let roots = ["/src/api".to_owned()];
    assert_eq!(said(&read(Period::Today).by_project(&roots)), owned([("api", 16)]));
    let week = read(Period::Week);
    let counts: Vec<u64> = week.by_day().iter().map(|day| day.sum.tokens().total()).collect();
    assert_eq!(counts, [0, 0, 0, 0, 0, 0, 3, 16]);
    assert_eq!(said(&week.by_session(&roots)), owned([("api · one", 7), ("api · two", 12)]));
    // 3 × $5 and 4 × $25, 10 × $5 and 2 × $30, for a million.
    let costs = week.by_session(&roots).into_iter().map(|row| row.sum.estimate().dollars.unwrap());
    assert_eq!(costs.map(|dollars| dollars.amount()).collect::<Vec<_>>(), [115e-6, 110e-6]);
}

proptest! {
    /// However it is cut, it is the same tokens.
    #[test]
    fn no_cut_loses_or_doubles_anything(
        replies in proptest::collection::vec((0..5u8, 0..4u8, 0..40 * 24 * HOUR, 1..1000u32), 0..60),
        zone_number in 0..4usize,
    ) {
        let now = time(NOON);
        let models = ["claude-opus-5", "claude-haiku-5-5", "a"].map(str::to_owned);
        let period = Period::Month;
        let zone = zone(["UTC", "Asia/Kathmandu", "America/New_York", "Europe/Berlin"][zone_number]);
        let since = period.start(now, &zone);
        let mut found = Gathering::new(Agent::Claude, since, now);
        for (number, (log, model, ago, input)) in replies.iter().enumerate() {
            let at = (now.as_second() - ago) as u32;
            let model = (*model < 3).then_some(usize::from(*model));
            let reply = Reply::made(number as u64, at, model, [*input, 0, 1, 0, 0]);
            found.add([reply].into_iter(), || Log {
                session: format!("s{}", log / 2),
                folder: (*log > 0).then(|| format!("/src/{log}/x")),
                path: "/logs/one".into(),
            });
        }
        let spending = found.done(&models, Missing::default());
        let expected = spending.tokens();
        let totals = Totals::of(&[spending], since, now, &zone);
        prop_assert_eq!(totals.sum().tokens(), expected);
        let cost = |sums: &[&Sum]| {
            let all = sums.iter().map(|sum| sum.estimate());
            all.fold((Dollars::default(), 0), |(dollars, unpriced), it| {
                (dollars + it.dollars.unwrap_or_default(), unpriced + it.unpriced)
            })
        };
        let costs = cost(&[&totals.sum()]);
        let roots = ["/src/1".to_owned(), "/src".to_owned()];
        let rows = [totals.by_project(&roots), totals.by_session(&roots), totals.by_model()];
        for rows in &rows {
            prop_assert_eq!(rows.iter().map(|row| row.sum.tokens()).sum::<Tokens>(), expected);
            prop_assert_eq!(cost(&rows.iter().map(|row| &row.sum).collect::<Vec<_>>()), costs);
            let dollars = rows.iter().map(|row| row.sum.estimate().dollars);
            prop_assert!(dollars.is_sorted_by(|one, other| one >= other));
        }
        let days = totals.by_day();
        prop_assert_eq!(days.iter().map(|day| day.sum.tokens()).sum::<Tokens>(), expected);
        prop_assert_eq!(cost(&days.iter().map(|day| &day.sum).collect::<Vec<_>>()), costs);
        prop_assert_eq!(days.len(), 31);
        for day in days {
            let last = day.sum.last.map(|at| zone.to_datetime(at).date());
            prop_assert!(last.is_none_or(|date| date == day.date));
        }
    }
}
