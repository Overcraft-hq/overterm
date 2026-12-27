//! What can be done to a process: one list, which its menu, its detail and the
//! keys have in common. What can't be done now is there all the same, and says
//! why.

use overterm_activity::list::LeftIn;
use overterm_activity::page::Census;
use overterm_activity::policy::{Policy, Route, Rule, Verb};
use overterm_activity::process::Os;
use overterm_activity::row::Row;
use overterm_activity::signal::Signal;
use overterm_activity::subject::Subject;

/// What the person wants of a process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    /// Its end with the least harm, whatever that is for one of its kind.
    End,
    Verb(Verb),
    /// A lower priority, by a step.
    Lower(Step),
    /// It isn't left behind: the person wants it.
    Keep,
    /// The end of all that was certainly left behind where it is listed.
    StopCertain,
}

/// How much lower. The system lets nobody go back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Five,
    Ten,
    Lowest,
}

impl Step {
    pub const ALL: [Self; 3] = [Self::Five, Self::Ten, Self::Lowest];
    const LOWEST: i8 = 20;

    pub fn from(self, nice: i8) -> i8 {
        let more = match self {
            Self::Five => nice.saturating_add(5),
            Self::Ten => nice.saturating_add(10),
            Self::Lowest => Self::LOWEST,
        };
        more.min(Self::LOWEST)
    }

    fn title(self, nice: i8) -> String {
        let to = self.from(nice);
        match self {
            Self::Five => format!("+5 — nice {to}…"),
            Self::Ten => format!("+10 — nice {to}…"),
            Self::Lowest => format!("{to} — the lowest…"),
        }
    }
}

/// Why a step gives it nothing.
pub(crate) fn is_there_already(step: Step, nice: i8) -> Option<String> {
    (step.from(nice) <= nice)
        .then(|| format!("Its nice is already {nice}: nice can only be raised."))
}

pub(crate) const KEPT: &str = "Kept: it is yours to keep running";
pub(crate) const NONE_CERTAIN: &str = "None here is certain: a probably row, a nohup’d, detached or \
                                       kept one is picked by hand";

pub(crate) const ELSEWHERE: &str = "Its owner’s own verb: on its own page.";

/// Why the page doesn't do what `rule` says: it is refused, or somebody else's
/// to do.
pub(crate) fn refusal(rule: &Rule) -> Option<String> {
    const HERE: [Route; 4] =
        [Route::ClosePane, Route::SuspendTab, Route::ResumeTab, Route::SuspendPane];
    match rule {
        Rule::Refused(why) => Some(why.to_string()),
        Rule::Route { route, .. } if !HERE.contains(route) => Some(ELSEWHERE.to_owned()),
        Rule::Route { .. } | Rule::Allowed { .. } => None,
    }
}

pub(crate) struct Offer {
    pub title: String,
    /// The key that does the same.
    pub key: Option<&'static str>,
    /// Why it can't be done now.
    pub why: Option<String>,
    /// It is on a button beside the process, not in the menu alone.
    pub is_button: bool,
    pub does: Does,
}

pub(crate) enum Does {
    Wish(Wish),
    /// Which of them is asked first.
    More(Vec<Offer>),
}

struct Offers<'a> {
    subject: &'a Subject,
    policy: Policy,
    all: Vec<Offer>,
}

impl Offers<'_> {
    fn rule(&self, verb: Verb) -> Rule {
        self.policy.rule(verb, &self.subject.target, self.subject.parent_target.as_ref())
    }

    fn of(&self, verb: Verb, title: impl Into<String>) -> Offer {
        let why = refusal(&self.rule(verb));
        let does = Does::Wish(Wish::Verb(verb));
        Offer { title: title.into(), key: None, why, is_button: false, does }
    }

    fn add(&mut self, verb: Verb, title: &str, key: Option<&'static str>) -> &mut Offer {
        let offer = Offer { key, ..self.of(verb, title) };
        self.all.push(offer);
        self.all.last_mut().expect("it was just put there")
    }
}

/// Everything that a menu of one process offers, in its order.
pub(crate) fn offers(subject: &Subject, policy: Policy) -> Vec<Offer> {
    let target = &subject.target;
    let ends = Verb::to_stop(target);
    let mut offers = Offers { subject, policy, all: Vec::new() };
    let end = Some("k");
    let closes = matches!(offers.rule(Verb::Stop), Rule::Route { route: Route::ClosePane, .. });
    if closes {
        offers.add(Verb::Stop, "Close Its Pane…", end).is_button = true;
    } else if ends == Verb::StopAgent {
        offers.add(Verb::InterruptTurn, "Interrupt Turn…", None).is_button = true;
        offers.add(Verb::StopAgent, "Stop Agent…", end).is_button = true;
    } else {
        let is_interrupt = ends == Verb::Interrupt;
        let interrupt = offers.add(Verb::Interrupt, "Interrupt…", end.filter(|_| is_interrupt));
        interrupt.is_button = is_interrupt;
        let title = if target.is_app { "Quit…" } else { "Stop…" };
        offers.add(Verb::Stop, title, end.filter(|_| !is_interrupt)).is_button = !is_interrupt;
    }
    offers.add(Verb::ForceQuit, "Force Quit…", Some("K"));
    let more = |title: &str, key, all| Offer {
        title: title.to_owned(),
        key: Some(key),
        why: None,
        is_button: false,
        does: Does::More(all),
    };
    offers.all.push(more("Send a Signal", "x", signals(&offers)));
    offers.add(Verb::StopTree, "Stop Its Tree…", None);
    offers.add(Verb::StopGroup, "Stop Its Group…", None);
    offers.add(Verb::StopParent, "Stop Its Parent…", None);
    let (verb, title) = rests(subject);
    offers.add(verb, title, Some("p")).is_button = verb == Verb::Resume;
    let (verb, title) = runs_behind(subject);
    offers.add(verb, title, Some("b"));
    let lower = steps(&offers);
    offers.all.push(more("Lower Priority", "n", lower));
    offers.all
}

/// What there is besides for one that was left behind, or was until the person
/// kept it.
pub(crate) fn offers_left(row: &Row, census: &Census) -> Vec<Offer> {
    let is_kept = row.owner.as_ref().is_some_and(|it| it.is_kept);
    let offer = |title: &str, why: Option<&str>, is_button, wish| Offer {
        title: title.to_owned(),
        key: None,
        why: why.map(str::to_owned),
        is_button,
        does: Does::Wish(wish),
    };
    if is_kept {
        return vec![offer("Kept", Some(KEPT), false, Wish::Keep)];
    }
    if !row.is_left_behind() {
        return Vec::new();
    }
    let all = match census.left_in(row) {
        LeftIn::Checkout(_) => "Stop All Certain in This Checkout…",
        _ => "Stop All Certain Here…",
    };
    let why = census.certain_beside(row).is_empty().then_some(NONE_CERTAIN);
    vec![offer("Keep", None, true, Wish::Keep), offer(all, why, false, Wish::StopCertain)]
}

/// What `p` does to it.
pub(crate) fn rests(subject: &Subject) -> (Verb, &'static str) {
    match subject.target.stopped {
        Some(_) => (Verb::Resume, "Resume"),
        None => (Verb::Suspend, "Suspend"),
    }
}

/// What `b` does to it.
pub(crate) fn runs_behind(subject: &Subject) -> (Verb, &'static str) {
    match subject.target.is_backgrounded {
        true => (Verb::RunNormally, "Run Normally"),
        false => (Verb::Background, "Run in Background"),
    }
}

fn signals(offers: &Offers<'_>) -> Vec<Offer> {
    let of = |signal: Signal| offers.of(Verb::Send(signal), format!("SIG{}…", signal.name()));
    Signal::ALL.into_iter().map(of).collect()
}

fn steps(offers: &Offers<'_>) -> Vec<Offer> {
    let nice = offers.subject.nice;
    let of = |step: Step| {
        let offer = offers.of(Verb::LowerPriority, step.title(nice));
        let why = offer.why.or_else(|| is_there_already(step, nice));
        Offer { why, does: Does::Wish(Wish::Lower(step)), ..offer }
    };
    // Windows has one class below the normal one, whatever the number.
    if offers.policy.os == Os::Windows {
        vec![Offer { title: "Below Normal…".into(), ..of(Step::Ten) }]
    } else {
        Step::ALL.map(of).into()
    }
}
