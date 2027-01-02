use jiff::tz::TimeZone;

use super::*;
use crate::quota::{Meter, Taken};
use crate::spending::Why;
use crate::totals::tests::{Made, spending, time, unread, zone};

const NOW: &str = "2026-10-15T12:00:00Z";
const TODAY: &str = "2026-10-15T09:00:00Z";
const YESTERDAY: &str = "2026-10-14T09:00:00Z";

/// A million of these tokens is $1.25.
const PRICED: &str = "gpt-5.1";
const MILLION: u32 = 1_000_000;

fn codex(made: &[Made]) -> Totals {
    of(&[spending(Agent::Codex, NOW, made)], &TimeZone::UTC)
}

fn of(spendings: &[crate::spending::Spending], zone: &TimeZone) -> Totals {
    let now = time(NOW);
    Totals::of(spendings, Budget::PERIOD.start(now, zone), now, zone)
}

fn a_day(dollars: f64) -> Budget {
    Budget::new(Some(dollars), None)
}

fn a_task(dollars: f64) -> Budget {
    Budget::new(None, Some(dollars))
}

fn passed(budget: Budget, totals: &Totals) -> Vec<Passed> {
    Notices::default().of_budget(&budget, totals)
}

#[test]
fn no_budget_is_never_passed() {
    let totals = codex(&[("a", Some("/w/web"), &[(TODAY, PRICED, 100 * MILLION)])]);
    for none in [None, Some(0.0), Some(-3.0), Some(f64::NAN), Some(1e-12)] {
        let budget = Budget::new(none, none);
        assert!(!budget.is_set(), "{none:?}");
        assert_eq!(passed(budget, &totals), []);
    }
    assert!(a_day(5.0).is_set() && a_task(5.0).is_set());
    // More than can be counted is only a budget that nobody passes.
    assert_eq!(passed(a_day(f64::INFINITY), &totals), []);
    assert_eq!(a_day(1e300).a_day.unwrap().words(), "$1,000,000,000");
    assert_eq!(passed(a_day(1.0), &codex(&[])), []);
}

#[test]
fn a_day_is_todays_spending_alone_and_said_once() {
    let totals = codex(&[
        ("a", Some("/w/web"), &[(TODAY, PRICED, 4 * MILLION)]),
        ("b", Some("/w/api"), &[(YESTERDAY, PRICED, 40 * MILLION)]),
    ]);
    let mut notices = Notices::default();
    let found = notices.of_budget(&a_day(4.0), &totals);
    let [day] = &found[..] else { panic!("{found:?}") };
    assert_eq!(day.what, What::Day("2026-10-15".parse().unwrap()));
    assert_eq!(day.title(), "Agents today: ≈ $5.00, past your $4.00 a day");
    assert_eq!(
        day.body(),
        "An estimate at list API prices from the agents’ own logs, not your bill."
    );
    let web =
        Session { agent: Agent::Codex, session: "a".to_owned(), folder: Some("/w/web".to_owned()) };
    assert_eq!(day.by, [web], "only who spent today");
    assert_eq!(day.id(), "day|2026-10-15|$4.00");

    assert_eq!(notices.of_budget(&a_day(4.0), &totals), [], "said");
    assert_eq!(notices.of_budget(&a_day(6.0), &totals), [], "not passed");
    assert_eq!(notices.of_budget(&a_day(5.0), &totals).len(), 1, "another one, reached");
}

#[test]
fn a_day_is_the_persons() {
    // Late in the evening there, and long the next day by Greenwich.
    let made: &[Made] = &[("a", None, &[("2026-10-15T01:00:00Z", PRICED, 4 * MILLION)])];
    let spent = [spending(Agent::Codex, NOW, made)];
    assert_eq!(passed(a_day(4.0), &of(&spent, &TimeZone::UTC)).len(), 1);
    assert_eq!(passed(a_day(4.0), &of(&spent, &zone("America/New_York"))), []);
}

#[test]
fn a_task_is_a_session_with_all_its_logs_and_days() {
    let totals = codex(&[
        ("s1", Some("/w/web"), &[(YESTERDAY, PRICED, MILLION)]),
        ("s1", Some("/w/web/sub"), &[(TODAY, PRICED, MILLION)]),
        ("s2", Some("/w/api"), &[(TODAY, PRICED, MILLION)]),
        ("s3", Some("/w/old"), &[(YESTERDAY, PRICED, 9 * MILLION)]),
    ]);
    let mut notices = Notices::default();
    let found = notices.of_budget(&a_task(2.0), &totals);
    let [task] = &found[..] else { panic!("one that nobody goes on with is no news: {found:?}") };
    assert_eq!(task.what, What::Task);
    assert_eq!(task.title(), "Codex session in web: ≈ $2.50, past your $2.00 a task");
    assert_eq!(task.id(), "task|Codex|s1|$2.00");
    assert_eq!(notices.of_budget(&a_task(2.0), &totals), []);
    // Two of them, what cost the most first, behind the day.
    let both = passed(Budget::new(Some(1.0), Some(1.0)), &totals);
    let titles: Vec<String> = both.iter().map(Passed::title).collect();
    assert_eq!(
        titles,
        [
            "Agents today: ≈ $2.50, past your $1.00 a day",
            "Codex session in web: ≈ $2.50, past your $1.00 a task",
            "Codex session in api: ≈ $1.25, past your $1.00 a task",
        ]
    );
}

#[test]
fn two_agents_sessions_of_one_name_are_two() {
    let made: &[Made] = &[("s", None, &[(TODAY, PRICED, MILLION)])];
    let spendings = [Agent::Claude, Agent::Codex].map(|agent| spending(agent, NOW, made));
    let found = passed(a_task(1.0), &of(&spendings, &TimeZone::UTC));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].title(), "Claude session: ≈ $1.25, past your $1.00 a task");
    assert_eq!(passed(a_task(2.0), &of(&spendings, &TimeZone::UTC)), []);
    assert_eq!(passed(a_day(2.0), &of(&spendings, &TimeZone::UTC)).len(), 1, "both together");
    // And one that goes on doesn't mean that the other does.
    let before: &[Made] = &[("s", None, &[(YESTERDAY, PRICED, MILLION)])];
    let spendings = [spending(Agent::Claude, NOW, before), spending(Agent::Codex, NOW, made)];
    let found = passed(a_task(1.0), &of(&spendings, &TimeZone::UTC));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].by[0].agent, Agent::Codex);
}

#[test]
fn what_has_no_price_is_said_and_never_counted() {
    let unknown = ("b", None, &[(TODAY, "some-new-model", 30 * MILLION)][..]);
    let totals = codex(&[("a", None, &[(TODAY, PRICED, 4 * MILLION)]), unknown]);
    let found = passed(a_day(1.0), &totals);
    assert_eq!(found[0].title(), "Agents today: ≈ $5.00 or more, past your $1.00 a day");
    assert!(found[0].body().ends_with("30M tokens have no price here and aren’t counted."));
    assert_eq!(passed(Budget::new(Some(1.0), Some(1.0)), &codex(&[unknown])), []);
}

#[test]
fn what_could_not_be_read_makes_it_no_less() {
    let folder = tempfile::tempdir().unwrap();
    let title = |modified: &str| {
        let made: &[Made] = &[("a", None, &[(TODAY, PRICED, 4 * MILLION)])];
        let mut spent = spending(Agent::Codex, NOW, made);
        spent.missing.logs.push(unread(folder.path(), Some("b"), modified, Why::Unreadable));
        passed(a_day(1.0), &of(&[spent], &TimeZone::UTC))[0].title()
    };
    assert_eq!(title(TODAY), "Agents today: ≈ $5.00 or more, past your $1.00 a day");
    // Nobody wrote to it today.
    assert_eq!(title("2026-10-12T09:00:00Z"), "Agents today: ≈ $5.00, past your $1.00 a day");
}

#[test]
fn which_panes_it_is_about() {
    let pane = |agent, session, folder| Pane { agent, session, folder };
    let (claude, codex) = (Agent::Claude, Agent::Codex);
    let made: &[Made] = &[("s1", Some("/w/web/sub"), &[(TODAY, PRICED, 4 * MILLION)])];
    let totals = of(&[spending(claude, NOW, made)], &TimeZone::UTC);
    for budget in [a_task(1.0), a_day(1.0)] {
        let passed = &passed(budget, &totals)[0];
        for (pane, is_about, why) in [
            (pane(claude, Some("s1"), Some("/elsewhere")), true, "its session, wherever it is"),
            (pane(claude, Some("s2"), Some("/w/web/sub")), false, "another one beside it"),
            (pane(codex, Some("s1"), Some("/w/web/sub")), false, "another agent's of that name"),
            (pane(claude, None, Some("/w/web/sub")), true, "its folder"),
            (pane(claude, None, Some("/w/web/")), true, "the one above it"),
            (pane(claude, None, Some("/w/we")), false, "one that is called like it"),
            (pane(claude, None, Some("/w/web/sub/deeper")), false, "one below it"),
            (pane(codex, None, Some("/w/web/sub")), false, "another agent there"),
            (pane(claude, None, None), false, "nobody knows"),
        ] {
            assert_eq!(passed.is_about(pane), is_about, "{why}");
        }
    }
    let nowhere: &[Made] = &[("s1", None, &[(TODAY, PRICED, 4 * MILLION)])];
    let totals = of(&[spending(claude, NOW, nowhere)], &TimeZone::UTC);
    assert!(!passed(a_task(1.0), &totals)[0].is_about(pane(claude, None, Some("/"))));
}

#[test]
fn a_session_beside_its_budget() {
    let spent = |dollars| Estimate { dollars: Dollars::of(dollars), ..Estimate::default() };
    let budget = a_task(10.0);
    let said = |spent| budget.of_task(&spent);
    assert_eq!(said(spent(3.1)).unwrap(), "≈ $3.10 of your $10.00 a task");
    assert_eq!(said(spent(10.0)).unwrap(), "≈ $10.00 of your $10.00 a task — past it");
    let more = Estimate { unpriced: 5, ..spent(3.1) };
    assert_eq!(said(more).unwrap(), "≈ $3.10 or more of your $10.00 a task");
    assert_eq!(said(Estimate { dollars: None, ..more }), None);
    assert_eq!(a_day(10.0).of_task(&spent(3.1)), None);
}

#[test]
fn a_folders_name_hides_nothing() {
    let made: &[Made] = &[("s", Some("/w/we\u{202e}b\u{200b}"), &[(TODAY, PRICED, MILLION)])];
    let title = passed(a_task(1.0), &codex(made))[0].title();
    assert_eq!(title, "Codex session in web: ≈ $1.25, past your $1.00 a task");
}

fn after(seconds: i64) -> Timestamp {
    time(NOW).checked_add(SignedDuration::from_secs(seconds)).unwrap()
}

/// Taken ten minutes ago.
fn quota(used: f64, resets: Option<i64>) -> Quota {
    let taken = Taken { at: after(-600), or_before: false };
    let meter = Meter::new("Session".to_owned(), used, resets.map(after), None, taken);
    Quota { name: None, plan: None, taken, meters: vec![meter] }
}

const HOUR: i64 = 3600;

#[test]
fn a_limit_is_said_once_in_its_window() {
    let mut notices = Notices::default();
    let mut said = |quota: Quota, now| notices.of_limits(Agent::Claude, &[quota], 80.0, now);
    let first = said(quota(86.0, Some(2 * HOUR)), time(NOW));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].title, "Claude: Session at 86%");
    assert_eq!(
        first[0].body,
        "It resets in 2 h — figures from 10 min ago, as Claude wrote them down."
    );
    assert_eq!(said(quota(86.0, Some(2 * HOUR)), time(NOW)), []);
    // Nor when the end is said a little differently, before it or after it.
    for seconds in [-61, 1, 61, 500] {
        assert_eq!(said(quota(97.0, Some(2 * HOUR + seconds)), time(NOW)), [], "{seconds}");
    }
    let next = said(quota(81.0, Some(7 * HOUR)), after(3 * HOUR));
    assert_eq!(next.len(), 1, "another window");
    assert_ne!(next[0].id, first[0].id);
}

#[test]
fn a_limit_that_says_nothing_of_now_is_not_said() {
    let said = |quota| Notices::default().of_limits(Agent::Claude, &[quota], 80.0, time(NOW));
    assert_eq!(said(quota(79.9, Some(HOUR))), []);
    assert_eq!(said(quota(99.0, Some(-60))), [], "it has begun anew");
    assert_eq!(said(quota(99.0, None)), [], "nobody knows whether it has");
    assert_eq!(said(quota(80.0, Some(HOUR))).len(), 1);
}

#[test]
fn whose_limit_it_is() {
    let work = Quota { name: Some("work".to_owned()), ..quota(90.0, Some(HOUR)) };
    let quotas = [quota(90.0, Some(HOUR)), work];
    let mut notices = Notices::default();
    let titles = |notices: Vec<Notice>| -> Vec<String> {
        notices.into_iter().map(|notice| notice.title).collect()
    };
    assert_eq!(
        titles(notices.of_limits(Agent::Claude, &quotas, 80.0, time(NOW))),
        ["Claude: Session at 90%", "Claude (work): Session at 90%"]
    );
    let codex = notices.of_limits(Agent::Codex, &quotas[..1], 80.0, time(NOW));
    assert_eq!(titles(codex), ["Codex: Session at 90%"]);
}
