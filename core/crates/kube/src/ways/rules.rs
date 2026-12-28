//! Who may ask which cluster, and when. Rules only: the time is handed in, and
//! what is to be closed is handed out.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::problem::{Problem, SignIn};
use overterm_kube_rows::slots::{For, Full, Hold, SignIns, Slots, Turn};
use overterm_kube_rows::wire::Occasion;

use super::{Limits, Stand};
use crate::{Context, Contexts};

/// For how long a cluster that wasn't reached is left alone. Each request to one
/// is a connection that takes half a minute to fail, and a page follows many
/// lists.
const PAUSE: Duration = Duration::from_secs(30);

/// How long a program that signs in may take before it is said that a sign-in is
/// needed. It may wait for a browser that nobody saw, and it waits for minutes.
pub(super) const PATIENCE: Duration = Duration::from_secs(8);

/// What a way leads to: a cluster, or its Prometheus and nothing else of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct To {
    /// The context's name.
    pub context: String,
    pub prometheus: Option<Service>,
}

impl To {
    pub fn cluster(context: &str) -> Self {
        Self { context: context.to_owned(), prometheus: None }
    }
}

#[derive(Debug)]
pub(super) struct Rules {
    /// As the kubeconfigs and the settings are now, whatever copy somebody has.
    contexts: Contexts,
    since: HashMap<String, u64>,
    slots: Slots<To>,
    /// Each way's, for each has a `kubectl` that signs in.
    sign_ins: SignIns<To>,
    known: HashMap<To, Known>,
    last: u64,
}

/// What came of asking by one way.
#[derive(Debug, Default)]
struct Known {
    problem: Option<(Problem, Duration)>,
    /// The requests a program is to sign in for and that nothing answered yet,
    /// since when.
    unanswered: Vec<(u64, Duration)>,
    /// When anything was answered last.
    answered: Option<Duration>,
}

/// Leave to ask one cluster, handed back when the asking is over.
#[derive(Debug)]
#[must_use = "a way somebody holds is never idle"]
pub(super) struct Leave {
    pub to: To,
    hold: Hold,
    /// Its answer says whether the person is signed in.
    signs_in: bool,
    number: u64,
}

/// What somebody who wants to ask is told.
#[derive(Debug)]
pub(super) enum Told {
    /// The ways to `closes` are to be closed for it.
    Goes {
        leave: Leave,
        closes: Vec<To>,
    },
    /// Something has to come to its end first: to be asked again when anything is
    /// new.
    Waits,
    Not(Problem),
}

impl Rules {
    pub fn new(limits: Limits) -> Self {
        Self {
            contexts: Contexts::default(),
            since: HashMap::new(),
            slots: Slots::new(limits.most, limits.idle),
            sign_ins: SignIns::default(),
            known: HashMap::new(),
            last: 0,
        }
    }

    /// The contexts are these now. Hands out those whose way leads to a cluster
    /// they no longer mean, or signs in as somebody they no longer are: `kubectl`
    /// read the kubeconfig when it began.
    pub fn tell(&mut self, contexts: &Contexts) -> Vec<String> {
        let before = std::mem::replace(&mut self.contexts, contexts.clone());
        let is_other = |context: &&Context| {
            contexts.get(&context.name).is_none_or(|now| !now.is_same_way(context))
        };
        let others: Vec<_> = before.iter().filter(is_other).map(|it| it.name.clone()).collect();
        self.since.retain(|name, _| contexts.get(name).is_some());
        for context in contexts.iter().filter(|it| before.as_asked(it).is_none()) {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            self.since.insert(context.name.clone(), NEXT.fetch_add(1, Ordering::Relaxed));
        }
        self.close(&others);
        self.known.retain(|to, _| !others.contains(&to.context));
        others
    }

    pub fn contexts(&self) -> &Contexts {
        &self.contexts
    }

    /// Another number for each time that a context of this name came, or came to be another:
    /// one that was away for a moment has a new one, though it is as it was.
    pub fn since(&self, name: &str) -> Option<u64> {
        self.since.get(name).copied()
    }

    pub fn may(&mut self, context: &Context, to: To, whose: For, now: Duration) -> Told {
        // Who has an old copy has rows of another cluster.
        if !self.contexts.get(&to.context).is_some_and(|known| known.is_same_way(context)) {
            return Told::Not(Problem::Closed);
        }
        // Where no way leads to the cluster, none leads to what is in it.
        let cluster = To::cluster(&to.context);
        let forbids = |to: &To| self.known.get(to).and_then(|known| known.forbids(now));
        if let Some(problem) = forbids(&cluster).or_else(|| forbids(&to)) {
            return Told::Not(problem);
        }
        let is_browser = self.sign_in(&to) == SignIn::Browser;
        let turn = is_browser.then(|| self.sign_ins.turn(&to, whose));
        match turn {
            Some(Turn::Waits) => return Told::Waits,
            Some(Turn::IsntAsked) => return Told::Not(Problem::NobodySignedIn),
            Some(Turn::SignsIn | Turn::SignedIn) | None => {}
        }
        let signs_in = turn == Some(Turn::SignsIn);
        if whose == For::Page {
            // The charts belong to the page: those of another cluster give way.
            let is_its = self.slots.charts().is_some_and(|charts| charts.context == to.context);
            if to.prometheus.is_some() || !is_its {
                self.slots.set_charts(to.prometheus.is_some().then(|| to.clone()));
            }
        }
        let (hold, closes) = match self.slots.hold(&to, whose, now) {
            Ok(held) => held,
            Err(Full { most }) => {
                if signs_in {
                    self.sign_ins.over(&to, false);
                }
                return Told::Not(Problem::AllInUse { most });
            }
        };
        self.closed(|to| closes.contains(to));
        // One tries, and the others hear what became of it.
        let known = self.known.entry(to.clone()).or_default();
        if let Some((_, since)) = &mut known.problem {
            *since = now;
        }
        self.last += 1;
        Told::Goes { leave: Leave { to, hold, signs_in, number: self.last }, closes }
    }

    fn sign_in(&self, to: &To) -> SignIn {
        let auth = self.contexts.get(&to.context).and_then(|context| context.auth.as_ref());
        auth.map_or(SignIn::Itself, |auth| auth.sign_in())
    }

    /// Whether the way is still for who has this leave: it may be closed for
    /// another meanwhile.
    pub fn is_held(&self, leave: &Leave) -> bool {
        self.slots.is_held(&leave.hold)
    }

    pub fn is_wanted(&self, to: &To) -> bool {
        self.slots.is_wanted(to)
    }

    pub fn opened(&mut self, leave: &Leave) {
        self.slots.opened(&leave.hold);
    }

    /// A request goes out that is answered as a whole. One that streams may be
    /// quiet for as long as nothing changes, and says nothing by that. Whether
    /// [`wakes`](Self::wakes) may be another for it.
    pub fn asks(&mut self, leave: &Leave, now: Duration) -> bool {
        let signs_in = self.sign_in(&leave.to) != SignIn::Itself;
        let known = self.known.entry(leave.to.clone()).or_default();
        // A query takes its time. That a Prometheus is slow says nothing of a sign-in,
        // once there was one.
        let is_waited_for = signs_in && (leave.to.prometheus.is_none() || known.answered.is_none());
        if is_waited_for {
            known.unanswered.push((leave.number, now));
        }
        is_waited_for
    }

    /// The server answered, whatever it said.
    pub fn answered(&mut self, leave: &mut Leave, now: Duration) {
        // By a way that is another's or nobody's now: no news of this cluster.
        if !self.is_held(leave) {
            return;
        }
        let known = self.known.entry(leave.to.clone()).or_default();
        known.problem = None;
        known.answered = Some(now);
        self.signed_in(leave, true);
    }

    /// There was no way, or none that led anywhere. What only a person can put right
    /// holds for the whole cluster. What else goes wrong on the way to its Prometheus
    /// doesn't: its page goes on.
    pub fn fails(&mut self, to: &To, problem: &Problem, now: Duration) {
        let cluster =
            (to.prometheus.is_some() && problem.stops()).then(|| To::cluster(&to.context));
        for to in std::iter::once(to).chain(&cluster) {
            let known = self.known.entry(to.clone()).or_default();
            known.problem = Some((problem.clone(), now));
        }
    }

    /// One request heard so.
    pub fn failed(&mut self, leave: &mut Leave, problem: &Problem, now: Duration) {
        if self.is_held(leave) {
            self.fails(&leave.to, problem, now);
        }
        self.signed_in(leave, false);
    }

    fn signed_in(&mut self, leave: &mut Leave, is_signed_in: bool) {
        if std::mem::take(&mut leave.signs_in) {
            self.sign_ins.over(&leave.to, is_signed_in);
        }
    }

    /// The asking is over, answered or given up.
    pub fn done(&mut self, mut leave: Leave, now: Duration) {
        self.signed_in(&mut leave, false);
        if let Some(known) = self.known.get_mut(&leave.to) {
            known.unanswered.retain(|(number, _)| *number != leave.number);
        }
        self.slots.done(leave.hold, now);
    }

    /// Closes all ways of these contexts.
    fn close(&mut self, contexts: &[String]) {
        let are_gone = |to: &To| contexts.contains(&to.context);
        self.slots.close(are_gone);
        self.closed(are_gone);
    }

    /// Who signed in with these signs in again, by the next.
    fn closed(&mut self, are_gone: impl Fn(&To) -> bool) {
        self.sign_ins.forget(&are_gone);
        let gone = self.known.iter_mut().filter(|(to, _)| to.prometheus.is_some() && are_gone(to));
        gone.for_each(|(_, known)| known.answered = None);
    }

    /// The ways nobody used for too long, to be closed.
    pub fn idle(&mut self, now: Duration) -> Vec<To> {
        let idle = self.slots.idle(now);
        self.closed(|to| idle.contains(to));
        idle
    }

    /// Lets what failed be tried again, of `name` or of all. Whether that is worth
    /// it on this occasion the problem says: after a sign-in that failed only a
    /// person's own wish is. Hands out what is to be closed: a program that waits
    /// for a browser goes on waiting for it, and a new one finds the sign-in.
    pub fn retry(&mut self, name: Option<&str>, on: Occasion) -> Vec<String> {
        let mut closes = Vec::new();
        for (to, known) in &mut self.known {
            if name.is_some_and(|name| name != to.context) {
                continue;
            }
            let retried = known.problem.take_if(|(problem, _)| problem.retries_on(on));
            if retried.is_some_and(|(problem, _)| problem.stops()) && !closes.contains(&to.context)
            {
                closes.push(to.context.clone());
            }
        }
        self.close(&closes);
        closes
    }

    /// A person signs in to `name` at a terminal: until they say that they did,
    /// nobody asks, and the program that waits for a browser is to be closed.
    pub fn signs_in_elsewhere(&mut self, name: &str, now: Duration) {
        self.close(&[name.to_owned()]);
        self.known.entry(To::cluster(name)).or_default().problem = Some((Problem::SigningIn, now));
    }

    /// How it stands with the way to the cluster. Of its Prometheus' own only a sign-in
    /// that is waited for is said here; the rest whoever asks it is told.
    pub fn stand(&self, name: &str, now: Duration) -> Stand {
        let to = To::cluster(name);
        let known = self.known.get(&to);
        if let Some((problem, _)) = known.and_then(|known| known.problem.as_ref()) {
            return Stand::Failed(problem.clone());
        }
        let mut its = self.known.iter().filter(|(to, _)| to.context == name);
        if its.any(|(_, known)| known.late().is_some_and(|late| late <= now)) {
            return Stand::NeedsSignIn;
        }
        let is_wanted = self.is_wanted(&to);
        match self.sign_ins.running().filter(|running| running.context != name) {
            Some(running) if self.sign_in(&to) == SignIn::Browser && !is_wanted => {
                Stand::Behind(running.context.clone())
            }
            _ if self.slots.is_open(&to) => Stand::Open,
            _ if is_wanted => Stand::Opens,
            _ => Stand::Closed,
        }
    }

    /// Each of those that anybody asked, or asks.
    pub fn stands(&self, now: Duration) -> HashMap<String, Stand> {
        let names = self.known.keys().map(|to| &to.context);
        names.map(|name| (name.clone(), self.stand(name, now))).collect()
    }

    /// When something here is another without anybody's doing.
    pub fn wakes(&self, now: Duration) -> Option<Duration> {
        let late = self.known.values().filter_map(Known::late).filter(|late| *late > now);
        late.chain(self.slots.wakes()).min()
    }
}

impl Known {
    /// Why nobody may ask now.
    fn forbids(&self, now: Duration) -> Option<Problem> {
        let (problem, since) = self.problem.as_ref()?;
        let pauses = match problem {
            Problem::Unreachable
            | Problem::NotStarted(_)
            | Problem::NoKubectl
            | Problem::NoKubeconfig => true,
            // Of one connection that broke another may know nothing.
            _ => problem.stops(),
        };
        let is_over = !problem.stops() && now.saturating_sub(*since) >= PAUSE;
        (pauses && !is_over).then(|| problem.clone())
    }

    /// When the first request that nothing answered since has waited for too long.
    fn late(&self) -> Option<Duration> {
        let since = self.unanswered.iter().map(|(_, since)| *since);
        let is_alone = |since: &Duration| self.answered.is_none_or(|answered| answered < *since);
        since.filter(is_alone).min().map(|since| since + PATIENCE)
    }
}

#[cfg(test)]
mod tests;
