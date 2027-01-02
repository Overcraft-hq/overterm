//! The logs of a workload as one: every container of every pod that it has now, merged by
//! time, so many of them at once.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::wire::{Heard, Now};

use super::container::Role;
use super::{Feed, Filter, Job, Key, Reader, Reading, Since, Wants, answered, containers};
use crate::JSON;
use crate::object::{Object, Place, plural};

/// The first lines of each.
const FIRST: usize = 200;
/// As many pods are read at once for their containers.
const AT_ONCE: usize = 4;

/// One that is followed, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub key: Key,
    pub reading: Reading,
}

/// Which streams a merged log follows: of the pods there are (and the filter takes), each
/// of their containers, so many at once. Those followed now keep their places — a pod that
/// comes never takes one from a stream that is open —, then the rest by the pods' names
/// and their containers' order. A pod whose containers aren't known yet is read while
/// there is room.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Those followed, in the pods' order.
    pub streams: Vec<Key>,
    /// The pods to read for their containers.
    pub fetch: Vec<String>,
    /// How many the pods and the filter would have followed; a pod not read yet counts as
    /// one.
    pub total: usize,
}

impl Plan {
    /// `pods`: each with its containers once read, `None` until then. `following`: the
    /// streams open now.
    pub fn of<'a>(
        pods: impl IntoIterator<Item = (&'a str, Option<&'a [String]>)>,
        following: &BTreeSet<Key>,
        most: usize,
        filter: &Filter,
    ) -> Self {
        let most = most.max(1);
        let mut picked: Vec<_> = pods.into_iter().filter(|it| filter.takes_pod(it.0)).collect();
        picked.sort_by_key(|it| it.0);
        let (mut known, mut unknown) = (Vec::new(), Vec::new());
        for (name, containers) in picked {
            let Some(containers) = containers else {
                unknown.push(name.to_owned());
                continue;
            };
            let taken = containers.iter().filter(|it| filter.takes_container(it));
            known.extend(taken.map(|it| Key { pod: name.to_owned(), container: it.clone() }));
        }
        let mut chosen: BTreeSet<&Key> =
            known.iter().filter(|it| following.contains(*it)).take(most).collect();
        for key in &known {
            if chosen.len() >= most {
                break;
            }
            chosen.insert(key);
        }
        let streams: Vec<Key> = known.iter().filter(|it| chosen.contains(it)).cloned().collect();
        let total = known.len() + unknown.len();
        unknown.truncate(most.saturating_sub(streams.len()));
        Self { streams, fetch: unknown, total }
    }

    /// How many of them are left out for the most there may be.
    pub fn capped(&self) -> usize {
        self.total.saturating_sub(self.streams.len() + self.fetch.len())
    }
}

#[derive(Debug, Default)]
struct Pod {
    /// `None` until it is read.
    containers: Option<Vec<String>>,
    is_asked: bool,
    problem: Option<String>,
}

#[derive(Debug)]
pub struct Merged {
    namespace: String,
    most: usize,
    pub since: Since,
    filter: Filter,
    pub feed: Feed,
    pods: BTreeMap<String, Pod>,
    readers: BTreeMap<Key, Reader>,
    /// Over for good while their pods stay: their places are others'.
    ended: BTreeSet<Key>,
    is_shown: bool,
    is_over: bool,
}

impl Merged {
    pub(crate) fn new(namespace: &str, most: usize) -> Self {
        Self {
            namespace: namespace.into(),
            most: most.max(1),
            since: Since::All,
            filter: Filter::default(),
            feed: Feed::default(),
            pods: BTreeMap::new(),
            readers: BTreeMap::new(),
            ended: BTreeSet::new(),
            is_shown: false,
            is_over: false,
        }
    }

    pub(crate) fn show(&mut self, is_shown: bool) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        if is_shown {
            self.readers.values_mut().for_each(Reader::resume);
        } else {
            self.is_over = true;
            self.readers.values_mut().for_each(Reader::pause);
        }
        for pod in self.pods.values_mut() {
            (pod.is_asked, pod.problem) = (false, None);
        }
    }

    /// As many are followed at once.
    pub fn most(&self) -> usize {
        self.most
    }

    /// Whether these are the pods it was told of last.
    pub fn is_of(&self, names: &[String]) -> bool {
        names.len() == self.pods.len() && names.iter().all(|it| self.pods.contains_key(it))
    }

    /// The pods there are now.
    pub fn pods(&mut self, names: impl IntoIterator<Item = String>) {
        let names: BTreeSet<_> = names.into_iter().collect();
        self.pods.retain(|name, _| names.contains(name));
        for name in names {
            self.pods.entry(name).or_default();
        }
        // One that is gone may have last words: its stream ends by itself.
        self.ended.retain(|key| self.pods.contains_key(&key.pod));
    }

    /// Those whose logs are wanted: what is left out isn't asked for elsewhere either.
    pub fn names(&self) -> Vec<String> {
        self.pods.keys().filter(|it| self.filter.takes_pod(it)).cloned().collect()
    }

    /// Everything from the start.
    pub fn since(&mut self, since: Since) {
        if self.since != since {
            self.since = since;
            self.restart();
        }
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    /// Everything from the start, but what `filter` leaves out.
    pub fn pick(&mut self, filter: Filter) {
        if self.filter.words() != filter.words() {
            self.filter = filter;
            self.restart();
        }
    }

    fn restart(&mut self) {
        self.is_over = true;
        self.readers.clear();
        self.ended.clear();
        self.feed.clear();
        self.pods.values_mut().for_each(|pod| pod.is_asked = false);
    }

    pub(crate) fn next(&mut self, now: Now) -> Option<Wants> {
        self.feed.turn(now);
        if std::mem::take(&mut self.is_over) {
            return Some(Wants::CloseAll);
        }
        if !self.is_shown {
            return None;
        }
        self.settle();
        if self.readers.len() < self.most
            && self.pods.values().filter(|it| it.is_asked).count() < AT_ONCE
        {
            let fetch = self.plan().fetch;
            let new = fetch.into_iter().find(|it| self.pods.get(it).is_some_and(|it| !it.is_asked));
            if let Some((name, pod)) =
                new.and_then(|name| self.pods.get_mut(&name).map(|it| (name, it)))
            {
                pod.is_asked = true;
                let place = Place::new(Kind::pods(), "Pod", Some(&self.namespace), &name);
                let ask = Ask { path: place.path(), accept: JSON };
                return Some(Wants::Ask(Job::Read(name), ask, false));
            }
        }
        self.readers.values_mut().find_map(|it| it.next(now))
    }

    /// Gives the places of those that are over to others.
    fn settle(&mut self) {
        let is_over = |_: &Key, it: &mut Reader| matches!(it.reading, Reading::Ended(_));
        let over: Vec<_> = self.readers.extract_if(.., is_over).map(|it| it.0).collect();
        self.ended.extend(over.into_iter().filter(|it| self.pods.contains_key(&it.pod)));
        for key in self.plan().streams {
            if self.readers.len() >= self.most {
                break;
            }
            if !self.readers.contains_key(&key) {
                let mut reader =
                    Reader::new(&self.namespace, key.clone(), false, self.since, FIRST);
                reader.is_named = true;
                reader.resume();
                self.readers.insert(key, reader);
            }
        }
    }

    /// What is to be followed now: those followed keep their places. A container that is
    /// over is none, and a pod that couldn't be read has none.
    fn plan(&self) -> Plan {
        let pods: Vec<_> = self
            .pods
            .iter()
            .map(|(name, pod)| {
                let key = |it: &String| Key { pod: name.clone(), container: it.clone() };
                let containers = match (&pod.containers, &pod.problem) {
                    (Some(all), _) => Some(
                        all.iter().filter(|it| !self.ended.contains(&key(it))).cloned().collect(),
                    ),
                    (None, Some(_)) => Some(Vec::new()),
                    (None, None) => None,
                };
                (name.as_str(), containers)
            })
            .collect();
        let following = self.readers.keys().cloned().collect();
        let pods =
            pods.iter().map(|(name, it): &(&str, Option<Vec<String>>)| (*name, it.as_deref()));
        Plan::of(pods, &following, self.most, &self.filter)
    }

    /// Each container that isn't over, by pod.
    fn wanted(&self) -> Vec<Key> {
        let of = |(name, pod): (&String, &Pod)| {
            let key = |it: &String| Key { pod: name.clone(), container: it.clone() };
            pod.containers.iter().flatten().map(key).collect::<Vec<_>>()
        };
        self.pods
            .iter()
            .flat_map(of)
            .filter(|it| !self.ended.contains(it) && self.filter.takes(it))
            .collect()
    }

    pub(crate) fn wakes(&self) -> Option<Duration> {
        self.readers.values().filter_map(Reader::wakes).chain(self.feed.due).min()
    }

    pub(crate) fn heard(&mut self, job: &Job, heard: Heard, now: Now) {
        match job {
            Job::Read(name) => {
                let Some(pod) = self.pods.get_mut(name) else { return };
                pod.is_asked = false;
                let read = answered(heard).map_err(|it| (it.code, it.message));
                match read.map(Object::read) {
                    Ok(Ok(object)) => {
                        let all = containers(object.json()).into_iter();
                        let own = all.filter(|it| it.role == Role::Container);
                        pod.containers = Some(own.map(|it| it.name).collect());
                    }
                    Err((404, _)) => {
                        self.pods.remove(name);
                    }
                    Ok(Err(why)) => pod.problem = Some(format!("{name}: {why}")),
                    Err((_, why)) => pod.problem = Some(format!("{name}: {why}")),
                }
            }
            Job::Follow(key) | Job::Pod(key) | Job::Older(key, _) => {
                let Some(reader) = self.readers.get_mut(key) else { return };
                let mut news = reader.heard(job, heard, now);
                news.lines.retain(|it| self.filter.takes_line(it));
                self.feed.take(news.lines, true, now);
            }
        }
    }

    pub fn streams(&self) -> Vec<Stream> {
        let stream =
            |(key, it): (&Key, &Reader)| Stream { key: key.clone(), reading: it.reading.clone() };
        self.readers.iter().map(stream).collect()
    }

    /// What couldn't be read, by pod.
    pub fn problems(&self) -> Vec<&str> {
        self.pods.values().filter_map(|it| it.problem.as_deref()).collect()
    }

    /// `4 containers of 2 pods followed · at most 20 at once (kubernetes.logStreams)`.
    pub fn summary(&self) -> String {
        let (all, pods) =
            (self.readers.len(), self.pods.keys().filter(|it| self.filter.takes_pod(it)).count());
        let mut said = format!("{} of {} followed", plural(all, "container"), plural(pods, "pod"));
        let left = self.wanted().iter().filter(|it| !self.readers.contains_key(it)).count();
        if left > 0 && all >= self.most {
            said = format!("{said} · {left} more left out");
        }
        let unread = self.pods.iter().filter(|it| self.filter.takes_pod(it.0));
        let is_unread = |it: &(&String, &Pod)| it.1.containers.is_none() && it.1.problem.is_none();
        let unread = unread.filter(is_unread).count();
        if unread > 0 && all >= self.most {
            said = format!("{said} · {} not looked at", plural(unread, "pod"));
        }
        if !self.ended.is_empty() {
            said = format!("{said} · {} ended", self.ended.len());
        }
        format!("{said} · at most {} at once (kubernetes.logStreams)", self.most)
    }
}
