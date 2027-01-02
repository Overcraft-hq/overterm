//! What was used in a time, added up the ways that it is shown: by day, by
//! project, by session and by model, in tokens and in money.
//!
//! What couldn't be read goes along with every sum that it may belong to, so
//! none of them says more than is known ([`Sum::is_at_least`]).

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use crate::claude::Claude;
use crate::codex::Codex;
use crate::plain::plain;
use crate::prices::{self, Dollars, Estimate, Price};
use crate::spending::{Agent, Log, Missing, Spending, Unread, Why};
use crate::tokens::{self, Tokens};
use crate::{moment, place};

/// The time that is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    #[default]
    Today,
    Week,
    Month,
}

impl Period {
    pub const ALL: [Self; 3] = [Self::Today, Self::Week, Self::Month];

    pub fn title(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "7 days",
            Self::Month => "30 days",
        }
    }

    /// The person's midnight, or so many times 24 hours ago.
    pub fn start(self, now: Timestamp, zone: &TimeZone) -> Timestamp {
        let days_ago = |days: i64| now.checked_sub((days * 24).hours());
        let start = match self {
            Self::Today => {
                let now = now.to_zoned_datetime(zone.clone());
                now.start_of_day().map(|start| start.timestamp())
            }
            Self::Week => days_ago(7),
            Self::Month => days_ago(30),
        };
        start.unwrap_or(Timestamp::UNIX_EPOCH)
    }

    /// One day has no days to compare.
    pub fn cuts(self) -> &'static [Cut] {
        match self {
            Self::Today => &[Cut::Project, Cut::Session, Cut::Model],
            Self::Week | Self::Month => &[Cut::Day, Cut::Project, Cut::Session, Cut::Model],
        }
    }
}

/// How it is added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    Day,
    Project,
    Session,
    Model,
}

impl Cut {
    pub fn title(self) -> &'static str {
        match self {
            Self::Day => "By day",
            Self::Project => "Project",
            Self::Session => "Session",
            Self::Model => "Model",
        }
    }
}

/// What one model took.
#[derive(Debug, Clone, PartialEq)]
pub struct Used {
    /// `None`: the log doesn't say which.
    pub model: Option<Arc<str>>,
    pub tokens: Tokens,
    /// An estimate at list prices. `None`: the model has no price here.
    pub dollars: Option<Dollars>,
}

/// Some tokens, by the models that took them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sum {
    pub models: Vec<Used>,
    /// The last reply in it.
    pub last: Option<Timestamp>,
    /// Something couldn't be read that may belong to it.
    pub is_at_least: bool,
}

impl Sum {
    pub fn tokens(&self) -> Tokens {
        self.models.iter().map(|used| used.tokens).sum()
    }

    /// What it would cost at list prices.
    pub fn estimate(&self) -> Estimate {
        // Nothing costs nothing.
        let nothing = self.models.is_empty().then(Dollars::default);
        let none = Estimate { dollars: nothing, unpriced: 0, is_at_least: self.is_at_least };
        self.models.iter().fold(none, |sum, used| match used.dollars {
            None => Estimate { unpriced: sum.unpriced + used.tokens.total(), ..sum },
            Some(dollars) => {
                Estimate { dollars: Some(sum.dollars.unwrap_or_default() + dollars), ..sum }
            }
        })
    }

    /// "1.2M", or "≥ 1.2M".
    pub fn words(&self) -> String {
        let count = tokens::words(self.tokens().total());
        if self.is_at_least { format!("≥ {count}") } else { count }
    }

    fn add(&mut self, cell: &Cell) {
        let Used { model, tokens, dollars } = &cell.used;
        match self.models.iter_mut().find(|used| used.model == *model) {
            None => self.models.push(cell.used.clone()),
            Some(used) => {
                used.tokens += *tokens;
                // A model has a price or it has none.
                used.dollars = used.dollars.zip(*dollars).map(|(one, other)| one + other);
            }
        }
        self.last = self.last.max(Some(moment::at(cell.last)));
    }
}

/// A day of the person's, from its midnight to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: Date,
    pub sum: Sum,
}

/// Whether the days are compared in money. In tokens when some of them have no
/// price: a bar would be too short, and nobody would see that it is.
pub fn is_in_dollars(days: &[Day]) -> bool {
    let is_priced = |day: &Day| day.sum.estimate().unpriced == 0;
    days.iter().all(is_priced) && days.iter().any(|day| !day.sum.models.is_empty())
}

/// One project, session or model.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub of: Of,
    pub sum: Sum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Of {
    /// The checkout that the agents ran in, or their folder. `None`: their logs
    /// name none.
    Project(Option<String>),
    Session {
        agent: Agent,
        /// All of its name.
        session: String,
        /// The checkout that it runs in.
        project: Option<String>,
        folder: Option<String>,
    },
    /// `None`: the logs name none.
    Model(Option<String>),
}

impl Row {
    /// "api", "api · 4f1c2a90".
    pub fn title(&self) -> String {
        let of_project = |project: &Option<String>, none: &str| {
            project.as_deref().map_or_else(|| none.to_owned(), |it| plain(place::name(it)).into())
        };
        match &self.of {
            Of::Project(project) => of_project(project, "No folder in its log"),
            Of::Session { session, project, .. } => {
                let start: String = plain(session).chars().take(8).collect();
                format!("{} · {start}", of_project(project, "No folder"))
            }
            Of::Model(model) => {
                let short = |model: &str| prices::short_name(&plain(model));
                model.as_deref().map_or_else(|| "No model named".to_owned(), short)
            }
        }
    }

    /// The whole folder, with the home folder as `~`; a model's whole name.
    pub fn detail(&self, home: &str) -> Option<String> {
        match &self.of {
            Of::Project(folder) | Of::Session { folder, .. } => {
                Some(plain(&place::short(folder.as_deref()?, home)).into_owned())
            }
            Of::Model(model) => Some(plain(model.as_deref()?).into_owned()),
        }
    }
}

/// What a model took of a day in a log.
#[derive(Debug, Clone, PartialEq)]
struct Cell {
    log: u32,
    day: u32,
    used: Used,
    last: u32,
}

/// All that was used from one time to another. The replies are added up in it by
/// log, day and model, so it is small and any cut of it is made at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    /// Each with its first second, the oldest first.
    days: Vec<(Date, u32)>,
    logs: Vec<(Agent, Log)>,
    cells: Vec<Cell>,
    missing: Vec<(Agent, Missing)>,
}

impl Totals {
    /// Reads both agents' logs. Not for a thread that draws.
    pub fn read(
        (claude, codex): (&mut Claude, &mut Codex),
        period: Period,
        now: Timestamp,
        zone: &TimeZone,
        cancel: &AtomicBool,
    ) -> Self {
        let since = period.start(now, zone);
        let spendings = [claude.spending(since, now, cancel), codex.spending(since, now, cancel)];
        Self::of(&spendings, since, now, zone)
    }

    /// `spendings` were read for the time from `since` to `now`.
    pub fn of(spendings: &[Spending], since: Timestamp, now: Timestamp, zone: &TimeZone) -> Self {
        let days = days(since, now, zone);
        let (mut logs, mut cells) = (Vec::new(), Vec::<(Option<&Price>, Cell)>::new());
        // The models by their names, each with its price if it has one.
        let mut models = HashMap::new();
        let mut places: HashMap<(u32, u32, Option<&str>), usize> = HashMap::new();
        for spending in spendings {
            let first = logs.len() as u32;
            logs.extend(spending.logs().iter().map(|log| (spending.agent, log.clone())));
            // Most replies are like the one before them.
            let mut before = None;
            for (log, reply) in spending.numbered() {
                let at = moment::seconds(reply.at);
                let day = days.partition_point(|(_, start)| *start <= at).saturating_sub(1) as u32;
                let key = (first + log, day, reply.model);
                let place = match before {
                    Some((other, place)) if other == key => place,
                    _ => *places.entry(key).or_insert_with(|| {
                        let known = |name| {
                            let new = || (Arc::<str>::from(name), prices::of(name));
                            models.entry(name).or_insert_with(new).clone()
                        };
                        let (model, price) = reply.model.map(known).unzip();
                        let used = Used { model, tokens: Tokens::default(), dollars: None };
                        let cell = Cell { log: first + log, day, used, last: 0 };
                        cells.push((price.flatten(), cell));
                        cells.len() - 1
                    }),
                };
                before = Some((key, place));
                let (price, cell) = &mut cells[place];
                cell.last = at.max(cell.last);
                cell.used.tokens += reply.tokens;
                // Each for itself: a long request costs more, many short ones don't.
                if let Some(price) = price {
                    *cell.used.dollars.get_or_insert_default() += price.of_request(reply.tokens);
                }
            }
        }
        let missing = spendings.iter().map(|it| (it.agent, it.missing.clone())).collect();
        Self { days, logs, cells: cells.into_iter().map(|(_, cell)| cell).collect(), missing }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// All of it.
    pub fn sum(&self) -> Sum {
        self.sum_of(|_| true, self.is_missing(None, |_| true))
    }

    pub fn of_agent(&self, agent: Agent) -> Sum {
        let is_agents = |cell: &Cell| self.logs[cell.log as usize].0 == agent;
        self.sum_of(is_agents, self.is_missing(Some(agent), |_| true))
    }

    /// Every day, the oldest first; one on which nothing was used has an empty
    /// sum. The first of a week or a month begins where the time does.
    pub fn by_day(&self) -> Vec<Day> {
        let day = |(number, (date, start)): (usize, &(Date, u32))| {
            // What was written to a log can't be younger than its last writing.
            let is_at_least = self.is_missing(None, |log| log.file.may_reach(*start));
            let sum = self.sum_of(|cell| cell.day == number as u32, is_at_least);
            Day { date: *date, sum }
        };
        self.days.iter().enumerate().map(day).collect()
    }

    /// The day that it ends in, alone.
    pub(crate) fn last_day(&self) -> Option<(Date, Self)> {
        let (date, start) = *self.days.last()?;
        let last = self.days.len() as u32 - 1;
        let cells = self.cells.iter().filter(|cell| cell.day == last);
        let missing = self.missing.iter().map(|(agent, missing)| {
            let mut missing = missing.clone();
            missing.logs.retain(|log| log.file.may_reach(start));
            (*agent, missing)
        });
        let day = Self {
            days: vec![(date, start)],
            logs: self.logs.clone(),
            cells: cells.map(|cell| Cell { day: 0, ..cell.clone() }).collect(),
            missing: missing.collect(),
        };
        Some((date, day))
    }

    /// What cost the most first. A folder belongs to the deepest of `roots` that
    /// it is in, the checkouts that are known.
    pub fn by_project(&self, roots: &[String]) -> Vec<Row> {
        // A log that can't be read may be of any of them.
        let is_at_least = self.is_missing(None, |_| true);
        self.rows(
            |(_, log), _| log.folder.as_deref().map(|it| place::key(place::root(it, roots))),
            |(_, log), _| {
                let project =
                    log.folder.as_deref().map(|folder| place::root(folder, roots).to_owned());
                (Of::Project(project), is_at_least)
            },
        )
    }

    /// What cost the most first, each with the agents that it started.
    pub fn by_session(&self, roots: &[String]) -> Vec<Row> {
        let mut folders: HashMap<(Agent, &str), &str> = HashMap::new();
        for (agent, log) in &self.logs {
            if let Some(folder) = &log.folder {
                folders.entry((*agent, &log.session)).or_insert(folder);
            }
        }
        self.rows(
            |(agent, log), _| (*agent, log.session.clone()),
            |(agent, log), _| {
                let folder = folders.get(&(*agent, log.session.as_str())).copied();
                let of = Of::Session {
                    agent: *agent,
                    session: log.session.clone(),
                    project: folder.map(|folder| place::root(folder, roots).to_owned()),
                    folder: folder.map(str::to_owned),
                };
                let is_its = |unread: &Unread| {
                    unread.session.as_ref().is_none_or(|session| *session == log.session)
                };
                (of, self.is_missing(Some(*agent), is_its))
            },
        )
    }

    /// What cost the most first.
    pub fn by_model(&self) -> Vec<Row> {
        self.rows(
            |_, cell| cell.used.model.clone(),
            |_, sum| {
                let model = &sum.models[0].model;
                let is_missing =
                    |cell: &Cell| self.is_missing(Some(self.logs[cell.log as usize].0), |_| true);
                let mut of_it = self.cells.iter().filter(|cell| cell.used.model == *model);
                (Of::Model(model.as_deref().map(str::to_owned)), of_it.any(is_missing))
            },
        )
    }

    /// What wasn't read, in sentences.
    pub fn missing(&self) -> Vec<String> {
        let mut said = Vec::new();
        if self.missing.iter().any(|(_, missing)| missing.is_cancelled) {
            said.push("Not all logs are read yet.".to_owned());
        }
        for (agent, missing) in &self.missing {
            let name = agent.name();
            match missing.count(Why::Unreadable) {
                0 => {}
                1 => said.push(format!("One of {name}’s logs can’t be read.")),
                count => said.push(format!("{count} of {name}’s logs can’t be read.")),
            }
            match missing.count(Why::Compressed) {
                0 => {}
                1 => said.push(format!("One of {name}’s logs is compressed and isn’t read.")),
                count => {
                    said.push(format!("{count} of {name}’s logs are compressed and aren’t read."));
                }
            }
        }
        said
    }

    /// Whether something wasn't read that may be of `agent`, or of any, and that
    /// `may_be` it.
    fn is_missing(&self, agent: Option<Agent>, may_be: impl Fn(&Unread) -> bool) -> bool {
        let mut missing = self.missing.iter().filter(|(of, _)| agent.is_none_or(|it| it == *of));
        missing.any(|(_, missing)| missing.is_cancelled || missing.logs.iter().any(&may_be))
    }

    fn sum_of(&self, is_in: impl Fn(&Cell) -> bool, is_at_least: bool) -> Sum {
        let mut sum = Sum { is_at_least, ..Sum::default() };
        self.cells.iter().filter(|cell| is_in(cell)).for_each(|cell| sum.add(cell));
        sum
    }

    /// A row for each `key`, named by the first of its logs.
    fn rows<K: Ord>(
        &self,
        key: impl Fn(&(Agent, Log), &Cell) -> K,
        of: impl Fn(&(Agent, Log), &Sum) -> (Of, bool),
    ) -> Vec<Row> {
        let mut sums: BTreeMap<K, (u32, Sum)> = BTreeMap::new();
        for cell in &self.cells {
            let key = key(&self.logs[cell.log as usize], cell);
            let (first, sum) = sums.entry(key).or_insert_with(|| (cell.log, Sum::default()));
            *first = cell.log.min(*first);
            sum.add(cell);
        }
        let mut rows: Vec<Row> = sums
            .into_values()
            .map(|(log, sum)| {
                let (of, is_at_least) = of(&self.logs[log as usize], &sum);
                Row { of, sum: Sum { is_at_least, ..sum } }
            })
            .collect();
        // Those that are equal stay in the order of their names.
        rows.sort_by_cached_key(|row| {
            Reverse((row.sum.estimate().dollars, row.sum.tokens().total()))
        });
        rows
    }
}

/// The person's days from one time to another. A day has 23 hours or 25 when the
/// clocks change, and in some places it then begins at one o'clock.
fn days(since: Timestamp, now: Timestamp, zone: &TimeZone) -> Vec<(Date, u32)> {
    let last = zone.to_datetime(now).date();
    let mut date = zone.to_datetime(since).date();
    let mut days = Vec::new();
    while date <= last {
        // One that a country left out, to be on the other side of the date line,
        // begins on the next.
        if let Ok(start) = date.to_zoned_datetime(zone.clone())
            && start.date() == date
        {
            days.push((date, moment::seconds(start.timestamp())));
        }
        let Ok(next) = date.tomorrow() else { break };
        date = next;
    }
    days
}

#[cfg(test)]
pub(crate) mod tests;
