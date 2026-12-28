//! What Argo CD's and Flux's objects say of themselves above everything else: how they
//! stand and why, where from and where to, what they wait for, what went wrong last.
//!
//! It is read off the object that is there already. Of the others that it names each is
//! asked for by its name, once and no more than [`MOST`] of them: how its source stands is
//! often why it doesn't stand well itself.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::Duration;

use overterm_kube_gitops::brief::Brief;
use overterm_kube_gitops::detail::Detail;
use overterm_kube_gitops::facts::{Fact, Facts, Link as Chained};
use overterm_kube_gitops::ladder::{Peers, State};
use overterm_kube_gitops::object::{Key, Object as Deployed};
use overterm_kube_gitops::revision::shown;
use overterm_kube_rows::discovery::Discovery;
use serde_json::Value;

use crate::object::{Link, Place, ago};
use crate::overview::{Item, Section, Tone};

/// So many others are asked for.
pub const MOST: usize = 8;
/// What the others say is read again, once this one has changed, no sooner than after this.
const AGAIN: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct Peer {
    /// `None` where it couldn't be read.
    object: Option<Deployed>,
    read: Duration,
    is_old: bool,
}

#[derive(Debug)]
pub(crate) struct Deploys {
    object: Deployed,
    detail: Detail,
    peers: BTreeMap<Key, Peer>,
}

/// What is said, for a view to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub tone: Tone,
    /// `Failed: upgrade to 1.5.0 failed; rolled back to 1.4.2 (4m)`.
    pub sentence: String,
    /// `manual · several sources`; empty where there is none.
    pub tags: String,
    /// What it waits for that isn't well, along its chain.
    pub cause: Option<Item>,
    pub facts: Vec<Item>,
    pub sections: Vec<Section>,
}

impl Deploys {
    /// `None` for an object of any other kind. What `last` knows of others stays, to be read
    /// again.
    pub fn of(json: &Value, last: Option<Self>, clock: i64, since: Duration) -> Option<Self> {
        let version = json["apiVersion"].as_str()?;
        if !version.starts_with("argoproj.io/") && !version.contains(".toolkit.fluxcd.io/") {
            return None;
        }
        let bytes = serde_json::to_vec(json).ok()?;
        let object = Deployed::read(&bytes, clock).ok()??;
        let detail = Detail::read(&bytes).unwrap_or_default();
        let mut peers = last.map(|it| it.peers).unwrap_or_default();
        for peer in peers.values_mut() {
            peer.is_old |= since.saturating_sub(peer.read) >= AGAIN;
        }
        Some(Self { object, detail, peers })
    }

    /// All of the others are to be read again.
    pub fn refresh(&mut self) {
        self.peers.values_mut().for_each(|it| it.is_old = true);
    }

    fn with<T>(&self, now: i64, of: impl FnOnce(&Facts) -> T) -> T {
        let peers = Peers::of(self.peers.values().filter_map(|it| it.object.as_ref()));
        of(&Facts { object: &self.object, detail: &self.detail, peers: &peers, now })
    }

    /// Who is to be asked for next: those it names itself, then whom those wait for that
    /// don't stand well.
    pub fn wants(&self, now: i64) -> Option<Key> {
        let old = || self.peers.iter().find(|it| it.1.is_old).map(|it| it.0.clone());
        let new = || {
            let is_known = |key: &Key| key.namespace.is_none() || self.peers.contains_key(key);
            self.with(now, |facts| {
                let mut named = facts.chain().into_iter().map(|it| it.key);
                named.find(|it| !is_known(it)).or_else(|| facts.missing(is_known))
            })
        };
        old().or_else(|| if self.peers.len() < MOST { new() } else { None })
    }

    pub fn came(&mut self, key: Key, answer: Option<&[u8]>, clock: i64, since: Duration) {
        let object = answer.and_then(|it| Deployed::read(it, clock).ok()?);
        // Whoever answers with another one isn't believed.
        let object = object.filter(|it| it.key == key);
        self.peers.insert(key, Peer { object, read: since, is_old: false });
    }

    /// What an agent is told of it; the error says that it is well.
    pub fn brief(&self, place: &str, now: i64) -> Result<Brief, String> {
        self.with(now, |facts| Brief::of_object(facts, place, &[]))
    }

    pub fn header(&self, now: i64) -> Header {
        self.with(now, |facts| {
            let verdict = facts.verdict();
            let tags: Vec<_> = verdict.tags.iter().map(|it| it.said(now)).collect();
            let cause = facts.root_cause().filter(|_| verdict.state.is_problem());
            let cause = cause.map(|(object, verdict)| {
                let error = object.last_error.clone().filter(|it| !verdict.why.contains(&**it));
                Item::new("Waits for", object.key.to_string())
                    .tone(tone(verdict.state))
                    .link(link(&object.key, Some(object)))
                    .detail(Some(match error {
                        Some(error) => format!("{}: {} — {error}", verdict.state, verdict.why),
                        None => format!("{}: {}", verdict.state, verdict.why),
                    }))
            });
            let sources = facts.sources().into_iter().map(|it| Item::new("Source", it).mono());
            let revisions = facts.revisions().into_iter().map(|it| item(it).mono());
            let settings = facts.settings().into_iter().map(item);
            Header {
                tone: tone(verdict.state),
                sentence: facts.sentence(&verdict),
                tags: tags.join(" · "),
                cause,
                facts: sources.chain(revisions).chain(settings).collect(),
                sections: self.sections(facts),
            }
        })
    }

    fn sections(&self, facts: &Facts) -> Vec<Section> {
        let Detail { history, unsynced, failed } = &self.detail;
        let more = |count: usize| {
            (count > 0).then(|| Item::new("", format!("and {count} more")).tone(Tone::Dim))
        };
        let chain = facts.chain().into_iter().map(|it| self.chained(&it)).collect();
        let mut operation: Vec<_> = facts.operation().into_iter().map(item).collect();
        operation.extend(failed.first.iter().map(|it| {
            let what = named(&it.kind, it.namespace.as_deref(), &it.name);
            Item::new("Failed", what).tone(Tone::Bad).detail(it.message.clone())
        }));
        operation.extend(more(failed.more));
        let mut out: Vec<_> = unsynced
            .first
            .iter()
            .map(|it| {
                let version = it.version.as_deref().unwrap_or("v1");
                let version = match &*it.group {
                    "" => version.to_owned(),
                    group => format!("{group}/{version}"),
                };
                let pruned = it.needs_pruning.then_some("needs pruning");
                let said = [it.status.as_deref(), it.health.as_deref(), pruned];
                let said = said.into_iter().flatten().collect::<Vec<_>>().join(" · ");
                // What an Application of another cluster deploys isn't in this one.
                let link = Link::new(&version, &it.kind, it.namespace.as_deref(), &it.name);
                let link = self.object.elsewhere().is_none().then_some(link);
                Item::new(&it.kind, named("", it.namespace.as_deref(), &it.name))
                    .tone(Tone::Waiting)
                    .link(link)
                    .detail((!said.is_empty()).then_some(said))
            })
            .collect();
        out.extend(more(unsynced.more));
        let history = history.iter().enumerate().map(|(at, it)| {
            let revisions: Vec<_> = it.revisions.iter().map(|it| shown(it)).collect();
            let when = it.at.map(|at| format!("deployed {}", ago(at, facts.now)));
            Item::new(if at == 0 { "Live" } else { "" }, revisions.join(" · ")).mono().detail(when)
        });
        let all = [
            ("Chain", chain),
            ("Last operation", operation),
            ("Out of sync", out),
            ("History", history.collect()),
        ];
        let all = all.into_iter().filter(|it: &(_, Vec<Item>)| !it.1.is_empty());
        all.map(|(title, items)| Section::new(title, items)).collect()
    }

    fn chained(&self, it: &Chained) -> Item {
        let peer = self.peers.get(&it.key);
        let object = peer.and_then(|it| it.object.as_ref());
        let said = match (&it.verdict, peer) {
            (Some(verdict), _) => format!("{}: {}", verdict.state, verdict.why),
            (None, Some(_)) => "it couldn't be read".into(),
            (None, None) if it.key.namespace.is_none() => "open it to see how it stands".into(),
            (None, None) => "not read yet".into(),
        };
        Item::new(it.how.to_string(), it.key.to_string())
            .tone(it.verdict.as_ref().map_or(Tone::Dim, |it| tone(it.state)))
            .link(link(&it.key, object))
            .detail(Some(said))
    }
}

/// The path of a GET of `key`; `None` where the server has no such kind.
pub(crate) fn path(key: &Key, discovery: &Discovery) -> Option<String> {
    let is_it = |kind: &overterm_kube_rows::kind::Kind| {
        (&*kind.group, &*kind.resource) == (key.role.group(), key.role.resource())
    };
    let served = discovery.kinds().iter().find(|it| is_it(&it.kind))?;
    let place = Place::new(served.kind.clone(), key.role.kind(), None, &key.name);
    Some(Place { namespace: key.namespace.clone(), ..place }.path())
}

/// `None` where nobody knows in which namespace it is.
fn link(key: &Key, object: Option<&Deployed>) -> Option<Link> {
    let version = match object {
        Some(object) if !object.api_version.is_empty() => object.api_version.clone(),
        // Which version of it there is, whoever opens it finds out.
        _ => format!("{}/v1", key.role.group()),
    };
    let namespace = key.namespace.as_deref()?;
    Some(Link::new(&version, key.role.kind(), Some(namespace), &key.name))
}

fn named(kind: &str, namespace: Option<&str>, name: &str) -> String {
    let space = if kind.is_empty() { "" } else { " " };
    match namespace {
        Some(namespace) => format!("{kind}{space}{namespace}/{name}"),
        None => format!("{kind}{space}{name}"),
    }
}

fn item(fact: Fact) -> Item {
    Item::new(fact.label, fact.value).detail(fact.when)
}

fn tone(state: State) -> Tone {
    match state {
        State::Failed | State::Blocked => Tone::Bad,
        State::Stuck | State::Drift | State::Progressing => Tone::Waiting,
        State::Ready => Tone::Good,
        State::Paused | State::Unknown => Tone::Dim,
    }
}
