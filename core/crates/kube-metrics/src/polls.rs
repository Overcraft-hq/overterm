//! When a cluster is asked for numbers, and what became of the answers.
//!
//! Only for what somebody looks at: each window says what it shows ([`Polls::show`]), and
//! where nobody shows anything nothing is asked. What two windows need is asked for once.
//!
//! metrics-server looks at each pod every fifteen seconds, or as often as it was told to,
//! and says with each sample over how long it is. It is asked twice in that time and no
//! more seldom than every thirty seconds, so a sample isn't much older here than there.
//!
//! What may not be read is asked for once and said. Several namespaces are asked for each by
//! itself, so one that refuses is left out of the list and the others stand. What fails for now keeps the last answer, which gets old and
//! is said to be ([`cell`](crate::cell)).
//!
//! How this is driven: [`wire`](overterm_kube_rows::wire). There is one for each cluster, and
//! its samples go when somebody has to sign in: they were read for somebody.

mod keep;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::time::Duration;

use overterm_kube_rows::row::RowId;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::Malformed;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};

use crate::asked::{Measured, Shown, Target, USUAL};
use crate::history::History;
use crate::objects::{self, Numbers, Owned, Placed, Room, Scaler};
use crate::ring::{PodKey, Ring};
use crate::samples::{self, Node, Pod, Taken};

/// How many things are asked for that aren't a list's: those that were shown last.
const PAGES: usize = 8;
/// How many pages of a list are read.
const MOST_PAGES: usize = 20;
/// An answer that nothing is heard of is given up.
const OVERDUE: Duration = Duration::from_secs(30);
/// The longest pause that a server is given which asks for one.
const PAUSE: Duration = Duration::from_secs(300);
/// How many of a node's pods are shown each by itself.
const LARGEST: usize = 5;

/// Who shows something: a window, by whatever number it has.
pub type Who = u64;

/// All that is asked of one cluster.
#[derive(Debug, Default)]
pub struct Polls {
    measured: Measured,
    shown: BTreeMap<Who, Vec<Shown>>,
    /// Everything that is shown and is no list, in the order in which it came.
    pages: Vec<Shown>,
    polls: HashMap<Target, Poll>,
    ring: Ring,
    history: History,
    closing: VecDeque<Request>,
    last: Request,
    stopped: Option<String>,
    is_cut_off: bool,
}

#[derive(Debug, Default)]
struct Poll {
    due: Duration,
    open: Option<(Request, Duration)>,
    /// Where the next page begins, of a list that has several.
    next: Option<String>,
    pages: usize,
    so_far: Option<Sample>,
    reading: Reading,
}

/// What was read of something, and how it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub sample: Option<Sample>,
    /// When it was read.
    pub at: Option<Duration>,
    /// Why there is nothing newer.
    pub problem: Option<String>,
    /// That it may not be read, in a sentence.
    pub refusal: Option<String>,
}

/// What an answer says.
#[derive(Clone, Debug, PartialEq)]
pub enum Sample {
    Pods(HashMap<RowId, Pod>),
    Nodes(HashMap<String, Node>),
    Rooms(HashMap<String, Room>),
    Scaler(Scaler),
    Replicas(Numbers),
    Placed {
        pods: Vec<Placed>,
        /// There are more.
        is_cut: bool,
    },
    Owned {
        pods: Vec<Owned>,
        is_cut: bool,
    },
}

impl Polls {
    /// Whether there is a metrics-server. What the API server itself says is asked for
    /// without one.
    pub fn measure(&mut self, measured: Measured, now: Now) {
        self.measured = measured;
        self.settle(now);
    }

    pub(crate) fn is_measured(&self) -> Measured {
        self.measured
    }

    /// What `who` shows from now on; nothing, once its window is closed or hidden.
    pub fn show(&mut self, who: Who, shown: Vec<Shown>, now: Now) {
        for of in shown.iter().filter(|of| !of.is_list()) {
            // Shown anew, it is the last again.
            let is_new = !self.shown.get(&who).is_some_and(|before| before.contains(of));
            if is_new {
                self.pages.retain(|page| page != of);
                self.pages.push(of.clone());
            }
        }
        if shown.is_empty() {
            self.shown.remove(&who);
        } else {
            self.shown.insert(who, shown);
        }
        let is_shown = |of: &Shown| self.shown.values().any(|shown| shown.contains(of));
        self.pages.retain(is_shown);
        self.settle(now);
    }

    /// What anybody shows, of the pages only the last few.
    fn looked_at(&self) -> impl Iterator<Item = &Shown> {
        let lists = self.shown.values().flatten().filter(|shown| shown.is_list());
        lists.chain(self.pages.iter().rev().take(PAGES))
    }

    /// Asks for what is shown now, and for nothing else.
    fn settle(&mut self, now: Now) {
        let mut wanted: HashSet<Target> = self.looked_at().flat_map(Shown::targets).collect();
        wanted.extend(self.places_of_largest());
        wanted.retain(|target| self.measured == Measured::Yes || !target.is_measured());
        self.polls.retain(|target, poll| {
            let is_wanted = wanted.contains(target);
            if !is_wanted {
                self.closing.extend(poll.open.take().map(|(request, _)| request));
            }
            is_wanted
        });
        for target in wanted {
            self.polls.entry(target).or_insert_with(|| Poll { due: now.since, ..Poll::default() });
        }
        self.ring.tidy(now);
        self.history.tidy(now);
    }

    /// The namespaces that the largest pods of the nodes are in which are looked at so.
    fn places_of_largest(&self) -> Vec<Target> {
        let pods = self.looked_at().filter_map(|shown| match shown {
            Shown::Largest(node) => Some(self.largest(node)),
            _ => None,
        });
        let namespaces: BTreeSet<_> = pods.flatten().map(|pod| pod.namespace).collect();
        let target = |name| Target::Pods { namespace: Some(name), labels: None };
        namespaces.into_iter().map(target).collect()
    }

    /// The pods of `node` that ask for the most, once its pods were read.
    pub fn largest(&self, node: &str) -> Vec<PodKey> {
        largest_of(self.polls.get(&Target::Placed(node.into())))
    }

    /// The samples of what is or was looked at.
    pub fn ring(&self) -> &Ring {
        &self.ring
    }

    /// The numbers that objects say of themselves.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// What was read for something that is shown, in this order: of the pods those of each
    /// namespace, or all at once; of the nodes what they use and what they have, of one node its
    /// pods besides; of a workload its pods and its replicas; of a namespace its pods and whose
    /// they are.
    pub fn readings(&self, shown: &Shown) -> Vec<&Reading> {
        let poll = |target: &Target| self.polls.get(target).map(|poll| &poll.reading);
        shown.targets().iter().filter_map(poll).collect()
    }

    /// Why nothing can be asked before a person has done something, signed in say.
    pub fn stopped(&self) -> Option<&str> {
        self.stopped.as_deref()
    }

    /// Asks again for what would wait. Only a press asks for what was refused, or stopped.
    pub fn retry(&mut self, on: Occasion, now: Now) {
        let is_press = on == Occasion::Press;
        if !is_press && !self.is_cut_off {
            return;
        }
        if is_press {
            self.stopped = None;
        }
        for poll in self.polls.values_mut().filter(|poll| poll.open.is_none()) {
            if is_press {
                poll.reading.refusal = None;
            }
            poll.due = now.since;
        }
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let wakes = |poll: &Poll| match poll.open {
            Some((_, asked)) => Some(asked + OVERDUE),
            None => (self.stopped.is_none() && poll.reading.refusal.is_none()).then_some(poll.due),
        };
        self.polls.values().filter_map(wakes).min()
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        for poll in self.polls.values_mut() {
            if poll.open.is_some_and(|(_, asked)| asked + OVERDUE <= now.since) {
                self.closing.extend(poll.open.take().map(|(request, _)| request));
                poll.failed("The server didn't answer in time.", now);
                self.is_cut_off = true;
            }
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if self.stopped.is_some() {
            return None;
        }
        let is_due = |poll: &Poll| {
            poll.open.is_none() && poll.reading.refusal.is_none() && poll.due <= now.since
        };
        let due = self.polls.iter_mut().filter(|(_, poll)| is_due(poll));
        let (target, poll) = due.min_by_key(|(_, poll)| poll.due)?;
        if poll.next.is_none() {
            (poll.so_far, poll.pages) = (None, 0);
        }
        let ask = target.ask(poll.next.as_deref());
        self.last = self.last.after();
        poll.open = Some((self.last, now.since));
        poll.pages += 1;
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        if matches!(heard, Heard::Began | Heard::Bytes(_)) {
            // No stream was asked for: its end says that it failed.
            return;
        }
        let is_its = |poll: &Poll| poll.open.is_some_and(|(open, _)| open == request);
        let Some((target, poll)) = self.polls.iter_mut().find(|(_, poll)| is_its(poll)) else {
            return;
        };
        poll.open = None;
        let is_answer = matches!(heard, Heard::Answer { .. } | Heard::TooLong(_));
        self.is_cut_off = !is_answer;
        match heard {
            Heard::Stopped(why) => return self.stop(why),
            Heard::Answer { code: 401, .. } => return self.stop("Not signed in."),
            Heard::Answer { code: 200..300, body, .. } => match poll.took(target, body) {
                Ok(()) => {}
                Err(malformed) => return poll.failed(&malformed.to_string(), now),
            },
            Heard::Answer { code: 403, .. } => {
                let refusal = Some(target.refusal());
                poll.reading = Reading { refusal, ..Reading::default() };
                return;
            }
            Heard::Answer { code, retry_after, body } => {
                let status = Status::of_answer(code, retry_after, body);
                poll.failed(&status.message, now);
                let asked = Duration::from_secs(status.retry_after.unwrap_or(0).into());
                poll.due = poll.due.max(now.since + asked.min(PAUSE));
                return;
            }
            Heard::Broke(why) => return poll.failed(why, now),
            Heard::TooLong(why) => {
                poll.failed(why, now);
                // It will be again.
                poll.due = now.since + PAUSE;
                return;
            }
            _ => return poll.failed("The answer never came.", now),
        }
        if poll.next.is_none() {
            let target = target.clone();
            self.over(&target, now);
        }
    }

    /// Nobody is signed in any more.
    fn stop(&mut self, why: &str) {
        self.stopped = Some(why.into());
        self.ring.clear();
        self.history.clear();
        for poll in self.polls.values_mut() {
            self.closing.extend(poll.open.take().map(|(request, _)| request));
            *poll = Poll { due: poll.due, ..Poll::default() };
        }
    }

    /// All of `target` was read that may be.
    fn over(&mut self, target: &Target, now: Now) {
        let Some(poll) = self.polls.get_mut(target) else { return };
        let Some(sample) = poll.so_far.take() else { return };
        let over = sample.taken().over.unwrap_or(USUAL);
        let every = match target.is_measured() {
            true => (over / 2).clamp(USUAL, USUAL * 2),
            false => target.every(),
        };
        poll.due = now.since + every;
        poll.reading.problem = None;
        poll.reading.at = Some(now.since);
        self.keep(target, &sample, over.max(every), now);
        if let Some(poll) = self.polls.get_mut(target) {
            poll.reading.sample = Some(sample);
        }
        if matches!(target, Target::Placed(_)) {
            // Now it is known where the largest are.
            self.settle(now);
        }
    }
}

fn largest_of(placed: Option<&Poll>) -> Vec<PodKey> {
    let sample = placed.and_then(|poll| poll.reading.sample.as_ref());
    let Some(Sample::Placed { pods, .. }) = sample else { return Vec::new() };
    objects::largest(pods, LARGEST).into_iter().map(|pod| keep::key_of(&pod.id)).collect()
}

impl Poll {
    /// It couldn't be read, for now. What was read before stands.
    fn failed(&mut self, why: &str, now: Now) {
        self.next = None;
        self.reading.problem = Some(why.into());
        self.due = now.since + USUAL;
    }

    /// Reads an answer: all of it, or a page.
    fn took(&mut self, target: &Target, body: &[u8]) -> Result<(), Malformed> {
        let (read, next) = Sample::read(target, body)?;
        match &mut self.so_far {
            Some(so_far) => so_far.add(read),
            None => self.so_far = Some(read),
        }
        if let Some(Sample::Owned { is_cut, .. }) = &mut self.so_far {
            *is_cut = next.is_some();
        }
        self.next = next.filter(|_| self.pages < MOST_PAGES);
        Ok(())
    }
}

impl Sample {
    /// What `answer` says, and where the next page of it begins.
    fn read(target: &Target, answer: &[u8]) -> Result<(Self, Option<String>), Malformed> {
        let nodes = |nodes: Vec<Node>| {
            Self::Nodes(nodes.into_iter().map(|node| (node.name.clone(), node)).collect())
        };
        let mut next = None;
        let sample = match target {
            Target::Pods { .. } => {
                let pods = samples::pods(answer)?.into_iter();
                Self::Pods(pods.map(|pod| (pod.id.clone(), pod)).collect())
            }
            Target::Pod(_) => {
                let pod = samples::pod(answer)?;
                Self::Pods([(pod.id.clone(), pod)].into())
            }
            Target::Nodes => nodes(samples::nodes(answer)?),
            Target::Node(_) => nodes(samples::node(answer)?.into_iter().collect()),
            Target::Rooms => {
                let page = objects::rooms(answer)?;
                next = page.next;
                Self::Rooms(page.items.into_iter().collect())
            }
            Target::Scaler(_) => Self::Scaler(objects::scaler(answer)?),
            Target::Replicas { of, .. } => Self::Replicas(objects::replicas(answer, &of.kind)?),
            Target::Placed(_) => {
                let (pods, is_cut) = objects::placed(answer)?;
                Self::Placed { pods, is_cut }
            }
            Target::Owned(namespace) => {
                let page = objects::owned(answer, namespace)?;
                next = page.next;
                Self::Owned { pods: page.items, is_cut: false }
            }
        };
        Ok((sample, next))
    }

    /// The next page.
    fn add(&mut self, more: Self) {
        match (self, more) {
            (Self::Rooms(all), Self::Rooms(more)) => all.extend(more),
            (Self::Owned { pods, .. }, Self::Owned { pods: more, .. }) => pods.extend(more),
            (so_far, more) => *so_far = more,
        }
    }

    /// When the newest of its samples was taken, and over how long the longest.
    fn taken(&self) -> Taken {
        let all: Vec<Taken> = match self {
            Self::Pods(pods) => pods.values().map(|pod| pod.taken).collect(),
            Self::Nodes(nodes) => nodes.values().map(|node| node.taken).collect(),
            _ => Vec::new(),
        };
        let at = all.iter().filter_map(|taken| taken.at).max();
        Taken { at, over: all.iter().filter_map(|taken| taken.over).max() }
    }
}
