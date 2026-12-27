//! What is said without being asked, each once: that a budget was passed, and
//! that a limit is nearly used up.
//!
//! A budget is in dollars at list prices and so an estimate, which is said
//! beside every number. What has no price is never counted, and a sum that may be
//! more than is known passes a budget only with what is known. Nothing here stops
//! anybody: it says what was passed and which agents it was.

use std::collections::HashSet;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};

use crate::place;
use crate::plain::plain;
use crate::prices::{Dollars, Estimate};
use crate::quota::{Quota, State};
use crate::spending::Agent;
use crate::totals::{Of, Period, Row, Totals};

/// What the agents are to spend at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Budget {
    /// All of them together, from midnight to midnight.
    a_day: Option<Dollars>,
    /// One session, with the agents that it started, in [`Budget::PERIOD`].
    a_task: Option<Dollars>,
}

impl Budget {
    /// The totals to ask with. A task takes longer than a day.
    pub const PERIOD: Period = Period::Week;

    /// In dollars. Nothing, or less, is no budget.
    pub fn new(a_day: Option<f64>, a_task: Option<f64>) -> Self {
        Self { a_day: a_day.and_then(Dollars::of), a_task: a_task.and_then(Dollars::of) }
    }

    /// Without one there is nothing to read the logs for.
    pub fn is_set(&self) -> bool {
        *self != Self::default()
    }

    /// What a session cost beside what it may: "≈ $3.10 of your $10.00 a task".
    pub fn of_task(&self, spent: &Estimate) -> Option<String> {
        let (limit, dollars) = (self.a_task?, spent.dollars?);
        let past = if dollars >= limit { " — past it" } else { "" };
        Some(format!("{} of your {} a task{past}", spent.words()?, limit.words()))
    }
}

/// A budget that was passed.
#[derive(Debug, Clone, PartialEq)]
pub struct Passed {
    pub what: What,
    pub limit: Dollars,
    pub spent: Estimate,
    /// Who spent it. What cost the most first.
    pub by: Vec<Session>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Day(Date),
    /// It has one session.
    Task,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub agent: Agent,
    pub session: String,
    /// Where it runs, as its log says.
    pub folder: Option<String>,
}

/// An agent in a pane, as far as the app knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pane<'a> {
    pub agent: Agent,
    pub session: Option<&'a str>,
    pub folder: Option<&'a str>,
}

impl Passed {
    /// The same for the same budget on the same day or of the same session.
    pub fn id(&self) -> String {
        let limit = self.limit.words();
        match self.what {
            What::Day(date) => format!("day|{date}|{limit}"),
            What::Task => {
                let of = |it: &Session| format!("{}|{}", it.agent.name(), it.session);
                format!("task|{}|{limit}", self.by.first().map(of).unwrap_or_default())
            }
        }
    }

    /// "Agents today: ≈ $5.00, past your $4.00 a day".
    pub fn title(&self) -> String {
        let spent = self.spent.words().unwrap_or_default();
        let limit = self.limit.words();
        match (self.what, self.by.first()) {
            (What::Task, Some(Session { agent, folder, .. })) => {
                let name = |folder: &String| format!(" in {}", plain(place::name(folder)));
                let place = folder.as_ref().map(name).unwrap_or_default();
                let agent = agent.name();
                format!("{agent} session{place}: {spent}, past your {limit} a task")
            }
            (What::Task, None) => format!("A session: {spent}, past your {limit} a task"),
            (What::Day(_), _) => format!("Agents today: {spent}, past your {limit} a day"),
        }
    }

    /// What the number is, and what it leaves out.
    pub fn body(&self) -> String {
        self.spent.note()
    }

    /// Whether the agent in `pane` is one of those that spent it. Which session
    /// it is decides that; where nobody knows, its folder does, or one below.
    pub fn is_about(&self, pane: Pane) -> bool {
        self.by.iter().any(|it| {
            it.agent == pane.agent
                && match (pane.session, &it.folder, pane.folder) {
                    (Some(session), ..) => session == it.session,
                    (None, Some(folder), Some(above)) => place::is_in(folder, above),
                    _ => false,
                }
        })
    }
}

/// A limit that is nearly used up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The same for the same window.
    pub id: String,
    pub title: String,
    pub body: String,
}

/// What was said already. It is as old as the app's run: tomorrow, or of another
/// session or window, it is said again.
#[derive(Debug, Default)]
pub struct Notices {
    passed: HashSet<String>,
    windows: Vec<Window>,
}

#[derive(Debug)]
struct Window {
    of: (Agent, Option<String>, String),
    resets: Timestamp,
}

/// An agent is told the same end of a window a little differently each time.
const SAME: SignedDuration = SignedDuration::from_mins(10);

impl Notices {
    /// The budgets that were passed and that nobody was told of. `totals` are of
    /// [`Budget::PERIOD`].
    pub fn of_budget(&mut self, budget: &Budget, totals: &Totals) -> Vec<Passed> {
        let Some((date, today)) = totals.last_day() else { return Vec::new() };
        let today_by: Vec<Session> =
            today.by_session(&[]).into_iter().filter_map(session).collect();
        let mut passed = Vec::new();
        if let Some(limit) = budget.a_day {
            let spent = today.sum().estimate();
            passed.push(Passed { what: What::Day(date), limit, spent, by: today_by.clone() });
        }
        if let Some(limit) = budget.a_task {
            // One that nobody goes on with is no news, however much it was.
            let rows = totals.by_session(&[]).into_iter().filter_map(|row| {
                let spent = row.sum.estimate();
                Some((spent, session(row)?))
            });
            let goes_on = |it: &Session| {
                today_by
                    .iter()
                    .any(|other| (other.agent, &other.session) == (it.agent, &it.session))
            };
            let tasks = rows.filter(|(_, session)| goes_on(session));
            passed.extend(tasks.map(|(spent, session)| Passed {
                what: What::Task,
                limit,
                spent,
                by: vec![session],
            }));
        }
        passed.retain(|it| {
            it.spent.dollars.is_some_and(|spent| spent >= it.limit) && self.passed.insert(it.id())
        });
        passed
    }

    /// The windows of `quotas` that are used to so many percent and that nobody
    /// was told of. Not one that has begun anew since the figures were taken, nor
    /// one that nobody knows the end of: it may have.
    pub fn of_limits(
        &mut self,
        agent: Agent,
        quotas: &[Quota],
        percent: f64,
        now: Timestamp,
    ) -> Vec<Notice> {
        self.windows.retain(|window| window.resets.saturating_add(SAME).is_ok_and(|it| it > now));
        let mut notices = Vec::new();
        for quota in quotas {
            for meter in &quota.meters {
                let State::Used { percent: used, resets: Some(resets), .. } = meter.state(now)
                else {
                    continue;
                };
                let of = (agent, quota.name.clone(), meter.name.clone());
                let is_said = |window: &Window| {
                    window.of == of && resets.duration_since(window.resets).abs() <= SAME
                };
                if used < percent || self.windows.iter().any(is_said) {
                    continue;
                }
                let name = agent.name();
                let whose = quota.name.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
                notices.push(Notice {
                    id: format!("limit|{name}{whose}|{}|{}", meter.name, resets.as_second()),
                    title: format!("{name}{whose}: {} at {}", meter.name, meter.reading(now)),
                    body: format!(
                        "It {} — figures from {}, as {name} wrote them down.",
                        meter.resets(now),
                        quota.taken.words(now)
                    ),
                });
                self.windows.push(Window { of, resets });
            }
        }
        notices
    }
}

fn session(row: Row) -> Option<Session> {
    let Of::Session { agent, session, folder, .. } = row.of else { return None };
    Some(Session { agent, session, folder })
}

#[cfg(test)]
mod tests;
