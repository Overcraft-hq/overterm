//! The Start card's state (Swift's `StartState`): the five steps done and
//! when, whether the card is open, collapsed or put away, whether tips are on,
//! and the four tips' rules — each once, none while tips are off, none for a
//! feature already used, one banner tip a launch but the first two, no timer.
//! Every rule is here; the app keeps the state and says what happened.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use crate::first_run::Launch;

/// The five steps, in the order the card lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Step {
    Repository,
    Agent,
    Task,
    Answered,
    Changes,
}

impl Step {
    pub const ALL: [Step; 5] =
        [Step::Repository, Step::Agent, Step::Task, Step::Answered, Step::Changes];

    /// What `onboarding.steps` keeps.
    pub fn name(self) -> &'static str {
        match self {
            Step::Repository => "repository",
            Step::Agent => "agent",
            Step::Task => "task",
            Step::Answered => "answered",
            Step::Changes => "changes",
        }
    }

    pub fn from_name(name: &str) -> Option<Step> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }
}

/// How the card shows, as `onboarding.card` keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Card {
    Open,
    Collapsed,
    /// × or Done: gone until Help ▸ Getting Started.
    Closed,
}

impl Card {
    pub fn name(self) -> &'static str {
        match self {
            Card::Open => "open",
            Card::Collapsed => "collapsed",
            Card::Closed => "closed",
        }
    }

    pub fn from_name(name: &str) -> Option<Card> {
        [Card::Open, Card::Collapsed, Card::Closed].into_iter().find(|it| it.name() == name)
    }
}

/// The four tips, each there to head off a real surprise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tip {
    /// T1: the first mark a tab raises.
    NeedsYou,
    /// T2: the first pane whose header says production.
    Production,
    /// T3: the palette's first three showings.
    ClearMoved,
    /// T4: the first agent tab Overterm starts.
    AgentTools,
}

impl Tip {
    pub const ALL: [Tip; 4] = [Tip::NeedsYou, Tip::Production, Tip::ClearMoved, Tip::AgentTools];
    /// No more than this, ever.
    pub const CAP: usize = 5;

    /// Its id in `onboarding.tipsSeen`.
    pub fn seen_key(self) -> &'static str {
        match self {
            Tip::NeedsYou => "needsYou",
            Tip::Production => "production",
            Tip::ClearMoved => "clearMoved",
            Tip::AgentTools => "agentTools",
        }
    }

    pub fn from_seen_key(key: &str) -> Option<Tip> {
        Self::ALL.into_iter().find(|it| it.seen_key() == key)
    }

    /// What Reset Tips clears for it beside its seen key: T3's count.
    pub fn resets_count(self) -> bool {
        self == Tip::ClearMoved
    }

    /// In the banner under the title bar; T3 is the palette's own row.
    pub fn in_banner(self) -> bool {
        self != Tip::ClearMoved
    }

    /// Shown whatever the one-a-launch limit says.
    pub fn exempt(self) -> bool {
        matches!(self, Tip::NeedsYou | Tip::Production)
    }
}

/// The mark a tab raised, as T1 words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Waiting,
    Done,
    Failed,
}

/// What a pane's header says is production (T2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Production {
    Kubernetes { context: String },
    Terraform { root: String },
}

/// A banner tip, with what its words name. T1's `id` is its tab's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Banner {
    NeedsYou { tab: String, mark: Mark, id: Option<String> },
    Production(Production),
    AgentTools,
}

impl Banner {
    pub fn tip(&self) -> Tip {
        match self {
            Banner::NeedsYou { .. } => Tip::NeedsYou,
            Banner::Production(_) => Tip::Production,
            Banner::AgentTools => Tip::AgentTools,
        }
    }
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The selected tab is in a checkout.
    InRepository,
    /// New Task's agent picked on the card.
    AgentChosen,
    /// An agent's tab started, anywhere.
    AgentTabStarted,
    /// A task's worktree and tab were made.
    TaskCreated,
    /// The Inbox opened; `waiting`: while a tab needed you.
    InboxOpened { waiting: bool },
    /// A tab that was waiting, or had finished, selected: its id.
    WaitingTabSelected(Option<String>),
    /// The changes pane on screen.
    ChangesShown,
    /// A tab's mark went up (T1).
    MarkRaised { mark: Mark, tab: String, id: Option<String> },
    /// A pane's header said production (T2).
    ProductionPane(Production),
    /// The palette showed (T3).
    PaletteOpened,
}

/// The card and the tips, kept and of this launch.
#[derive(Clone, Debug, PartialEq)]
pub struct StartState {
    /// Each step done, and when.
    pub steps: BTreeMap<Step, SystemTime>,
    /// None: never offered.
    pub card: Option<Card>,
    /// `general.tips`.
    pub tips: bool,
    /// Help ▸ Getting Started asked for the card this run.
    pub asked: bool,
    /// Tips shown, closed or made needless: never again, until Reset Tips.
    pub tips_seen: BTreeSet<Tip>,
    /// The palette's showings while T3 counts, up to three.
    pub palette_opens: i64,
    /// This launch is a fresh install's first.
    pub fresh: bool,
    /// The banner tip placed.
    pub banner: Option<Banner>,
    /// When it was placed, or came back on screen.
    pub banner_placed_at: Option<SystemTime>,
    /// The launch's one tip that isn't exempt, put back by T1 or T2.
    pub displaced: Option<Banner>,
    /// Banner tips raised, waiting for their place.
    pub waiting: Vec<Banner>,
    /// A banner tip has been placed this launch.
    pub banner_this_launch: bool,
    /// The palette's showing just now says T3.
    pub palette_tip: bool,
    /// A sheet, the palette, Tab Peek or the held-settings banner shows.
    pub blocked: bool,
    /// The app is in front.
    pub in_front: bool,
}

/// How long T1 has been on screen before its tab selected takes it.
pub const SEEN_AFTER: Duration = Duration::from_secs(1);

impl Default for StartState {
    fn default() -> Self {
        StartState::new(BTreeMap::new(), None, true, false, BTreeSet::new(), 0)
    }
}

impl StartState {
    pub fn new(
        steps: BTreeMap<Step, SystemTime>,
        card: Option<Card>,
        tips: bool,
        asked: bool,
        tips_seen: BTreeSet<Tip>,
        palette_opens: i64,
    ) -> StartState {
        StartState {
            steps,
            card,
            tips,
            asked,
            tips_seen,
            palette_opens,
            fresh: false,
            banner: None,
            banner_placed_at: None,
            displaced: None,
            waiting: Vec::new(),
            banner_this_launch: false,
            palette_tip: false,
            blocked: false,
            in_front: true,
        }
    }

    /// The state as the defaults keep it: a name this build doesn't know is
    /// passed over.
    pub fn stored(
        card: Option<&str>,
        steps: &[(String, Option<SystemTime>)],
        tips: bool,
        tips_seen: &[String],
        palette_opens: i64,
    ) -> StartState {
        let steps = steps
            .iter()
            .filter_map(|(name, date)| Some((Step::from_name(name)?, (*date)?)))
            .collect();
        StartState::new(
            steps,
            card.and_then(Card::from_name),
            tips,
            false,
            tips_seen.iter().filter_map(|it| Tip::from_seen_key(it)).collect(),
            palette_opens.clamp(0, 3),
        )
    }

    /// The tips seen as `onboarding.tipsSeen` keeps them, in a fixed order.
    pub fn stored_tips(&self) -> Vec<&'static str> {
        Tip::ALL.into_iter().filter(|it| self.tips_seen.contains(it)).map(Tip::seen_key).collect()
    }

    /// The steps as `onboarding.steps` keeps them.
    pub fn stored_steps(&self) -> Vec<(&'static str, SystemTime)> {
        self.steps.iter().map(|(step, date)| (step.name(), *date)).collect()
    }

    pub fn is_done(&self, step: Step) -> bool {
        self.steps.contains_key(&step)
    }

    pub fn done_count(&self) -> usize {
        Step::ALL.iter().filter(|it| self.steps.contains_key(it)).count()
    }

    /// All five: "That's the loop."
    pub fn all_done(&self) -> bool {
        self.done_count() == Step::ALL.len()
    }

    /// The first step not done.
    pub fn current(&self) -> Option<Step> {
        Step::ALL.into_iter().find(|it| !self.steps.contains_key(it))
    }

    /// Whether the card is in the sidebar at all.
    pub fn is_shown(&self) -> bool {
        (self.tips || self.asked) && matches!(self.card, Some(Card::Open | Card::Collapsed))
    }

    /// The step an event does, if any.
    pub fn step_for(event: &Event) -> Option<Step> {
        match event {
            Event::InRepository => Some(Step::Repository),
            Event::AgentChosen | Event::AgentTabStarted => Some(Step::Agent),
            Event::TaskCreated => Some(Step::Task),
            Event::InboxOpened { waiting } => waiting.then_some(Step::Answered),
            Event::WaitingTabSelected(_) => Some(Step::Answered),
            Event::ChangesShown => Some(Step::Changes),
            Event::MarkRaised { .. } | Event::ProductionPane(_) | Event::PaletteOpened => None,
        }
    }

    /// `event` at `now`: its step done, the first time only.
    pub fn applying(&self, event: &Event, now: SystemTime) -> StartState {
        let mut next = self.clone();
        if let Some(step) = Self::step_for(event) {
            next.steps.entry(step).or_insert(now);
        }
        next
    }

    /// At launch: a fresh install opens the card; an update never offers one
    /// and counts every tip seen; after the first launch an open card comes
    /// back collapsed.
    pub fn launched(&self, launch: &Launch) -> StartState {
        let mut next = self.clone();
        next.fresh = false;
        match launch {
            Launch::Fresh => {
                next.card = Some(Card::Open);
                next.fresh = true;
            }
            Launch::Upgraded { .. } => {
                if next.card == Some(Card::Open) {
                    next.card = Some(Card::Collapsed);
                }
                next.tips_seen = Tip::ALL.into_iter().collect();
            }
            Launch::Same => {
                if next.card == Some(Card::Open) {
                    next.card = Some(Card::Collapsed);
                }
            }
        }
        next
    }

    /// The banner tip showing now: placed, and nothing covering its place.
    pub fn shown_banner(&self) -> Option<&Banner> {
        if self.blocked { None } else { self.banner.as_ref() }
    }

    /// Whether the notification ask waits for T1's button.
    pub fn holds_notification_ask(&self) -> bool {
        self.fresh && self.tips && !self.tips_seen.contains(&Tip::NeedsYou)
    }

    /// `event` at `now`, with the tips' rules: its step done, and the banner
    /// tip it places, if one takes its place now.
    pub fn apply(&self, event: &Event, now: SystemTime) -> (StartState, Option<Banner>) {
        let mut next = self.applying(event, now);
        next.palette_tip = false;
        match event {
            Event::MarkRaised { mark, tab, id } => {
                next.raise(Banner::NeedsYou { tab: tab.clone(), mark: *mark, id: id.clone() });
            }
            Event::ProductionPane(production) => next.raise(Banner::Production(production.clone())),
            Event::AgentTabStarted => next.raise(Banner::AgentTools),
            Event::PaletteOpened => next.opened_palette(),
            Event::InboxOpened { .. } => {
                next.tips_seen.insert(Tip::NeedsYou);
                next.drop_tip(Tip::NeedsYou);
            }
            Event::WaitingTabSelected(selected) => {
                if let Some(Banner::NeedsYou { id: named, .. }) = &next.banner
                    && (named.is_none() || named == selected)
                    && let Some(placed) = next.banner_placed_at
                    && now.duration_since(placed).unwrap_or_default() >= SEEN_AFTER
                {
                    next.banner = None;
                    next.banner_placed_at = None;
                }
            }
            Event::InRepository | Event::AgentChosen | Event::TaskCreated | Event::ChangesShown => {
            }
        }
        next.placing(now)
    }

    /// × on the banner: gone for good; the next waiting one may take its place.
    pub fn dismissing_tip(&self, now: SystemTime) -> (StartState, Option<Banner>) {
        let mut next = self.clone();
        if let Some(banner) = &self.banner {
            next.tips_seen.insert(banner.tip());
        }
        next.banner = None;
        next.banner_placed_at = None;
        next.placing(now)
    }

    /// What covers a tip's place, and whether the app is in front.
    pub fn with_room(
        &self,
        blocked: bool,
        in_front: bool,
        now: SystemTime,
    ) -> (StartState, Option<Banner>) {
        let mut next = self.clone();
        let was_shown = !self.blocked && self.in_front;
        next.blocked = blocked;
        next.in_front = in_front;
        if !was_shown && !blocked && in_front && next.banner.is_some() {
            next.banner_placed_at = Some(now);
        }
        next.placing(now)
    }

    /// Help ▸ Reset Tips: every tip shows again at its next moment.
    pub fn resetting_tips(&self) -> StartState {
        let mut next = self.clone();
        next.tips_seen.clear();
        next.palette_opens = 0;
        next.palette_tip = false;
        next
    }

    fn raise(&mut self, banner: Banner) {
        let tip = banner.tip();
        let pending = self.banner.as_ref().is_some_and(|it| it.tip() == tip)
            || self.displaced.as_ref().is_some_and(|it| it.tip() == tip)
            || self.waiting.iter().any(|it| it.tip() == tip);
        if !self.tips || self.tips_seen.contains(&tip) || pending {
            return;
        }
        // Past the limit it isn't kept: it comes again at a later launch.
        if !tip.exempt() && self.banner_this_launch {
            return;
        }
        self.waiting.push(banner);
    }

    fn drop_tip(&mut self, tip: Tip) {
        if self.banner.as_ref().is_some_and(|it| it.tip() == tip) {
            self.banner = None;
            self.banner_placed_at = None;
        }
        if self.displaced.as_ref().is_some_and(|it| it.tip() == tip) {
            self.displaced = None;
        }
        self.waiting.retain(|it| it.tip() != tip);
    }

    fn opened_palette(&mut self) {
        if !self.tips || self.tips_seen.contains(&Tip::ClearMoved) {
            return;
        }
        self.palette_opens = (self.palette_opens + 1).min(3);
        self.palette_tip = true;
        if self.palette_opens >= 3 {
            self.tips_seen.insert(Tip::ClearMoved);
        }
    }

    /// The first waiting tip into the banner's place, when it is uncovered and
    /// the app in front. T1 and T2 go first, displacing a tip that isn't
    /// exempt; one past the limit is dropped unseen.
    fn placing(&self, now: SystemTime) -> (StartState, Option<Banner>) {
        let mut next = self.clone();
        if !next.tips {
            next.banner = None;
            next.banner_placed_at = None;
            next.displaced = None;
            next.waiting.clear();
            return (next, None);
        }
        if next.blocked || !next.in_front {
            return (next, None);
        }
        let exempt: Vec<Banner> =
            next.waiting.iter().filter(|it| it.tip().exempt()).cloned().collect();
        if let Some(shown) = &next.banner
            && !shown.tip().exempt()
            && !exempt.is_empty()
        {
            next.displaced = Some(shown.clone());
            next.banner = None;
            next.banner_placed_at = None;
        }
        if next.banner.is_some() {
            return (next, None);
        }
        if let Some(first) = exempt.first().cloned() {
            next.waiting = exempt[1..].to_vec();
            next.show(first.clone(), now);
            return (next, Some(first));
        }
        if let Some(back) = next.displaced.take() {
            next.waiting.clear();
            next.banner = Some(back.clone());
            next.banner_placed_at = Some(now);
            return (next, Some(back));
        }
        let candidate = if next.banner_this_launch { None } else { next.waiting.first().cloned() };
        next.waiting.clear();
        let Some(candidate) = candidate else { return (next, None) };
        next.show(candidate.clone(), now);
        (next, Some(candidate))
    }

    fn show(&mut self, candidate: Banner, now: SystemTime) {
        self.tips_seen.insert(candidate.tip());
        self.banner = Some(candidate);
        self.banner_placed_at = Some(now);
        self.banner_this_launch = true;
    }

    /// Help ▸ Getting Started: open, whatever the flags say.
    pub fn getting_started(&self) -> StartState {
        let mut next = self.clone();
        next.card = Some(Card::Open);
        next.asked = true;
        next
    }

    /// The chevron, or a click on the collapsed row.
    pub fn toggled(&self) -> StartState {
        let mut next = self.clone();
        next.card = match self.card {
            Some(Card::Open) => Some(Card::Collapsed),
            Some(Card::Collapsed) => Some(Card::Open),
            other => other,
        };
        next
    }

    /// × or Done: gone for good. Tips go on.
    pub fn closed(&self) -> StartState {
        let mut next = self.clone();
        next.card = Some(Card::Closed);
        next.asked = false;
        next
    }

    /// `general.tips` changed: off takes the card and every tip with it.
    pub fn with_tips(&self, on: bool) -> StartState {
        let mut next = self.clone();
        next.tips = on;
        if !on {
            next.asked = false;
            next.banner = None;
            next.banner_placed_at = None;
            next.displaced = None;
            next.waiting.clear();
            next.palette_tip = false;
        }
        next
    }
}
