//! What the agents have used and what is left, one for the app: the gauge in every window's
//! strip, the page and the warnings are of the same figures.
//!
//! They come from the files that the agents write themselves. No server is asked but by
//! Claude Code's own command ([`Source::ask`]), which writes its answer into such a file.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, EntityId, EventEmitter, Task};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use overterm_usage::Agent;
use overterm_usage::claude::Claude;
use overterm_usage::codex::Codex;
use overterm_usage::notices::{Budget, Notice, Notices, Passed};
use overterm_usage::places::Places;
use overterm_usage::quota::{Meter, Quota, State};
use overterm_usage::totals::{Period, Totals};

/// So often it is looked whether something is due, and a window that has ended is said to be.
const TICK: Duration = Duration::from_secs(60);
/// The files move less often than that.
const EVERY: Duration = Duration::from_secs(120);
/// How old Claude's figures may be before it is asked again.
const ASKED: Duration = Duration::from_secs(600);

/// As the person has it in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    pub gauge_in_strip: bool,
    /// Beside the item in the menu bar, whichever app is in front.
    pub gauge_in_menu_bar: bool,
    /// Claude Code may be asked without a press.
    pub asks: bool,
    pub prices: bool,
    /// Percent of a limit.
    pub warns_at: Option<f64>,
    pub budget: Budget,
}

/// The app's part.
pub trait Source: 'static {
    fn options(&self, cx: &App) -> Options;
    /// Runs Claude Code's own command for its limits. `None`: it can't be run here.
    fn ask(&self, cx: &mut App) -> Option<Task<()>>;
    /// The checkouts that are known: a folder in one is counted with it. It is asked while
    /// no window is at work or drawn, so it may read them all.
    fn roots(&self, cx: &App) -> Vec<String>;
}

/// What an agent wrote down of its limits.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub agent: Agent,
    pub quotas: Vec<Quota>,
}

/// The one for a glance: the fullest of the windows that somebody works in, over all agents;
/// where none of them runs, the fullest of the others.
pub fn tightest(all: &[Limits], now: Timestamp) -> Option<(Agent, &Meter)> {
    let used = |it: &Meter| match it.state(now) {
        State::Used { percent, .. } => percent,
        State::RolledOver => 0.0,
    };
    let gauges = || {
        let of = |it: &'_ Limits| it.agent;
        all.iter()
            .flat_map(move |it| it.quotas.iter().filter_map(move |q| Some((of(it), q.gauge(now)?))))
    };
    let fullest =
        |one: (Agent, _), other: (Agent, _)| if used(other.1) > used(one.1) { other } else { one };
    gauges().filter(|it| it.1.is_session).reduce(fullest).or_else(|| gauges().reduce(fullest))
}

/// Something that the person is to be told, once.
#[derive(Clone, Debug)]
pub enum Warning {
    Limit(Notice),
    Budget(Passed),
}

/// What was used in a time, as it was when it was read.
pub struct Spent {
    pub period: Period,
    pub totals: Totals,
    /// The checkouts that were known then.
    pub roots: Vec<String>,
    /// The day that it ends in.
    day: Date,
}

struct Logs {
    find: Option<Box<dyn FnOnce() -> Places + Send>>,
    claude: Claude,
    codex: Codex,
}

impl Logs {
    fn finds(&mut self) {
        if let Some(find) = self.find.take() {
            let places = find();
            (self.claude, self.codex) = (Claude::new(places.claude), Codex::new(places.codex));
        }
    }

    fn limits(&mut self, now: Timestamp) -> Vec<Limits> {
        self.finds();
        let mut all = Vec::new();
        if self.claude.is_present() {
            all.push(Limits { agent: Agent::Claude, quotas: self.claude.quotas(now) });
        }
        if self.codex.is_present() {
            let quotas = self.codex.quotas(now, &AtomicBool::new(false));
            all.push(Limits { agent: Agent::Codex, quotas });
        }
        all
    }
}

fn day(now: Timestamp) -> Date {
    now.to_zoned_datetime(TimeZone::system()).date()
}

/// A reading that ends when nobody waits for it any more.
struct Reading {
    _task: Task<()>,
    stop: Arc<AtomicBool>,
    period: Period,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct Usage {
    source: Rc<dyn Source>,
    logs: Arc<Mutex<Logs>>,
    /// The pages on screen.
    shown: HashSet<EntityId>,
    /// `None`: not read yet.
    pub limits: Option<Vec<Limits>>,
    pub period: Period,
    /// Of the period that it was read for, which may be another than the one chosen.
    pub spent: Option<Rc<Spent>>,
    /// When the files were read last, and when Claude was asked.
    read: Option<Instant>,
    asked: Option<Instant>,
    /// The agent's own command runs.
    asking: Option<Task<()>>,
    limits_task: Option<Task<()>>,
    totals_task: Option<Reading>,
    budget_task: Option<Task<()>>,
    notices: Notices,
    _ticking: Task<()>,
}

impl EventEmitter<Warning> for Usage {}

impl Usage {
    /// Nothing is read before somebody looks or wants to be told. `variable` has the names of
    /// other folders than those in `home`.
    pub fn new(
        source: impl Source,
        home: PathBuf,
        variable: impl Fn(&str) -> Option<OsString> + Send + 'static,
        cx: &mut App,
    ) -> Entity<Self> {
        let find = Box::new(move || Places::find(&home, variable));
        let (claude, codex) = (Claude::new(Vec::new()), Codex::new(Vec::new()));
        let logs = Arc::new(Mutex::new(Logs { find: Some(find), claude, codex }));
        cx.new(|cx| Self {
            source: Rc::new(source),
            logs,
            shown: HashSet::new(),
            limits: None,
            period: Period::Today,
            spent: None,
            read: None,
            asked: None,
            asking: None,
            limits_task: None,
            totals_task: None,
            budget_task: None,
            notices: Notices::default(),
            _ticking: cx.spawn(async move |this, cx| {
                loop {
                    if this.update(cx, Self::tick).is_err() {
                        return;
                    }
                    cx.background_executor().timer(TICK).await;
                }
            }),
        })
    }

    pub fn options(&self, cx: &App) -> Options {
        self.source.options(cx)
    }

    /// Of the period that is chosen, and of today: yesterday's isn't shown for it.
    pub fn spent(&self, now: Timestamp) -> Option<&Rc<Spent>> {
        self.spent.as_ref().filter(|it| it.period == self.period && it.day == day(now))
    }

    pub fn is_reading(&self) -> bool {
        self.asking.is_some() || self.limits_task.is_some() || self.totals_task.is_some()
    }

    /// The gauge's figure.
    pub fn tightest(&self, now: Timestamp) -> Option<(Agent, &Meter)> {
        tightest(self.limits.as_deref()?, now)
    }

    /// The settings are others.
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        self.read = None;
        if !self.options(cx).prices {
            (self.spent, self.totals_task) = (None, None);
        }
        self.tick(cx);
    }

    pub(crate) fn set_shown(&mut self, page: EntityId, shown: bool, cx: &mut Context<Self>) {
        let is_new = if shown { self.shown.insert(page) } else { self.shown.remove(&page) };
        if !is_new {
            return;
        }
        if shown {
            self.read = None;
            self.tick(cx);
        } else if self.shown.is_empty() {
            // A month of logs takes its time, and nobody waits for it now.
            self.totals_task = None;
        }
    }

    pub(crate) fn set_period(&mut self, period: Period, cx: &mut Context<Self>) {
        if self.period != period {
            self.period = period;
            self.reads_totals(cx);
            cx.notify();
        }
    }

    /// The person asks: at once, whatever the settings say of asking without him.
    pub(crate) fn asks_again(&mut self, cx: &mut Context<Self>) {
        self.asks(cx);
        self.reads_limits(cx);
        self.reads_totals(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn is_seen(&self) -> bool {
        !self.shown.is_empty()
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let options = self.options(cx);
        // Nobody sees a gauge behind another app's window. A budget is said there too.
        let is_front = cx.active_window().is_some();
        // The first of the app's own, whose window comes to the front a moment later.
        let is_first = self.limits.is_none();
        let is_seen =
            options.gauge_in_strip || !self.shown.is_empty() || options.warns_at.is_some();
        let wants_limits = options.gauge_in_menu_bar || (is_front || is_first) && is_seen;
        // A page that is seen beside another app doesn't go on without its day.
        let is_old = self.spent.is_some() && self.spent(Timestamp::now()).is_none();
        let wants_totals = !self.shown.is_empty() && (is_front || is_old);
        // What was true a minute ago may have ended since.
        cx.notify();
        let now = cx.background_executor().now();
        if self.read.is_some_and(|it| now.saturating_duration_since(it) < EVERY) {
            return;
        }
        if !wants_limits && !wants_totals && !options.budget.is_set() {
            return;
        }
        self.read = Some(now);
        if wants_limits {
            self.reads_limits(cx);
        }
        if wants_totals {
            self.reads_totals(cx);
        }
        self.reads_budget(options.budget, cx);
    }

    fn with_logs<R: Send + 'static>(
        &self,
        cx: &App,
        read: impl FnOnce(&mut Logs) -> R + Send + 'static,
    ) -> Task<R> {
        let logs = self.logs.clone();
        cx.background_executor().spawn(async move {
            let mut logs = logs.lock().unwrap_or_else(PoisonError::into_inner);
            logs.finds();
            read(&mut logs)
        })
    }

    fn reads_limits(&mut self, cx: &mut Context<Self>) {
        if self.limits_task.is_some() {
            return;
        }
        let read = self.with_logs(cx, |logs| logs.limits(Timestamp::now()));
        self.limits_task = Some(cx.spawn(async move |this, cx| {
            let limits = read.await;
            let _ = this.update(cx, |this, cx| {
                this.limits_task = None;
                this.takes(limits, cx);
            });
        }));
    }

    fn takes(&mut self, limits: Vec<Limits>, cx: &mut Context<Self>) {
        let (options, now) = (self.options(cx), Timestamp::now());
        if let Some(percent) = options.warns_at {
            for it in &limits {
                for notice in self.notices.of_limits(it.agent, &it.quotas, percent, now) {
                    cx.emit(Warning::Limit(notice));
                }
            }
        }
        let claude = limits.iter().find(|it| it.agent == Agent::Claude);
        let is_old = claude.is_some_and(|it| {
            let youngest = it.quotas.iter().map(|it| it.taken.age(now)).min();
            youngest.is_none_or(|it| it.unsigned_abs() > ASKED)
        });
        self.limits = Some(limits);
        let at = cx.background_executor().now();
        let may_ask = self.asked.is_none_or(|it| at.saturating_duration_since(it) >= ASKED);
        if options.asks && is_old && may_ask && cx.active_window().is_some() {
            self.asks(cx);
        }
        cx.notify();
    }

    /// Claude Code writes down what it says, and that is read then.
    fn asks(&mut self, cx: &mut Context<Self>) {
        if self.asking.is_some() {
            return;
        }
        let source = self.source.clone();
        let Some(asked) = source.ask(cx) else { return };
        self.asked = Some(cx.background_executor().now());
        self.asking = Some(cx.spawn(async move |this, cx| {
            asked.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                // One that began before it answered has the old figures.
                this.limits_task = None;
                this.reads_limits(cx);
                cx.notify();
            });
        }));
    }

    /// Only for a page: they are a walk through all logs of the time.
    fn reads_totals(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_empty() || !self.options(cx).prices {
            return;
        }
        // One of a month may take longer than until the next.
        if self.totals_task.as_ref().is_some_and(|it| it.period == self.period) {
            return;
        }
        let (period, stop) = (self.period, Arc::new(AtomicBool::new(false)));
        let cancel = stop.clone();
        let read = self.with_logs(cx, move |logs| {
            let of = (&mut logs.claude, &mut logs.codex);
            let now = Timestamp::now();
            (Totals::read(of, period, now, &TimeZone::system(), &cancel), day(now))
        });
        let task = cx.spawn(async move |this, cx| {
            let (totals, day) = read.await;
            let _ = this.update(cx, |this, cx| {
                this.totals_task = None;
                // Here and not where it is drawn: a window that is being drawn can't be read.
                let roots = this.source.roots(cx);
                this.spent = Some(Rc::new(Spent { period, totals, roots, day }));
                cx.notify();
            });
        });
        self.totals_task = Some(Reading { _task: task, stop, period });
    }

    fn reads_budget(&mut self, budget: Budget, cx: &mut Context<Self>) {
        if !budget.is_set() || self.budget_task.is_some() {
            return;
        }
        let read = self.with_logs(cx, |logs| {
            let (of, never) = ((&mut logs.claude, &mut logs.codex), AtomicBool::new(false));
            Totals::read(of, Budget::PERIOD, Timestamp::now(), &TimeZone::system(), &never)
        });
        self.budget_task = Some(cx.spawn(async move |this, cx| {
            let totals = read.await;
            let _ = this.update(cx, |this, cx| {
                this.budget_task = None;
                // As it is set by now.
                let budget = this.options(cx).budget;
                for passed in this.notices.of_budget(&budget, &totals) {
                    cx.emit(Warning::Budget(passed));
                }
            });
        }));
    }
}
