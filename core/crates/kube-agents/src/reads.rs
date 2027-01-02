//! What is asked of a cluster for one call: each read with its end, and how one that failed
//! is said.

use std::fmt;
use std::pin::pin;
use std::sync::{Arc, PoisonError};
use std::task::Poll;
use std::time::Duration;

use futures::future::{self, Either};
use overterm_bridge::{Call, ToolError};
use overterm_kube::{Asks, Client, Context, Kept, Unanswered};
use overterm_kube_detail::object::Object;
use overterm_kube_rows::ask::{Ask, Listing};
use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::Table;
use serde_json::Value;

use crate::Agents;
use crate::place::{Place, text};
use crate::text::scrubbed;

/// So long one read may take: a person may be signing in in a browser meanwhile.
pub(crate) const WAITS: Duration = Duration::from_secs(30);

/// How long it is known what a cluster serves.
const KNOWN: Duration = Duration::from_secs(300);

/// What a context's cluster serves.
pub(crate) struct Known {
    context: Context,
    discovery: Arc<Discovery>,
    /// By the ways' clock.
    read: Duration,
}

/// Why something wasn't read.
#[derive(Debug)]
pub(crate) enum Failed {
    /// The call is over.
    GivenUp(ToolError),
    /// It took longer than this.
    Late(Duration),
    Refused(Status),
    /// There is no way, or the answer is nothing that can be read.
    Said(String),
}

impl Failed {
    pub fn is_forbidden(&self) -> bool {
        matches!(self, Self::Refused(status) if status.is_forbidden())
    }

    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Refused(status) if status.code == 404)
    }
}

/// As an answer has it, masked.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::GivenUp(_) => f.write_str("the call was given up"),
            Self::Late(waits) => write!(
                f,
                "The cluster didn't answer in {} seconds (a sign-in in the browser may be \
                 waiting).",
                waits.as_secs()
            ),
            Self::Refused(status) if status.is_forbidden() => {
                write!(f, "Not allowed: {}", scrubbed(&status.message))
            }
            Self::Refused(status) if status.message.is_empty() => {
                write!(f, "The server answered {}.", status.code)
            }
            Self::Refused(status) => f.write_str(&scrubbed(&status.message)),
            Self::Said(why) => f.write_str(&scrubbed(why)),
        }
    }
}

impl From<Failed> for ToolError {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::GivenUp(error) => error,
            failed => Self::refused(failed.to_string()),
        }
    }
}

pub(crate) type Read<T> = Result<T, Failed>;

impl Place {
    /// Milliseconds since 1970.
    pub fn now(&self) -> i64 {
        self.ways.clock().now().clock
    }

    /// Waits for `read` on this thread, until it takes too long or nobody wants it.
    pub fn within<T>(&self, call: &Call, read: impl Future<Output = T>) -> Read<T> {
        let clock = self.ways.clock();
        let late = clock.sleep_until(clock.now().since + self.waits);
        match call.wait(future::select(pin!(read), late)) {
            Ok(Either::Left((read, _))) => Ok(read),
            Ok(Either::Right(_)) => Err(Failed::Late(self.waits)),
            Err(given_up) => Err(Failed::GivenUp(given_up)),
        }
    }

    /// One GET.
    pub fn get(&self, call: &Call, ask: Ask) -> Read<Vec<u8>> {
        let answer = self.within(call, self.ways.get(&self.context, For::Asked, ask))?;
        self.took(answer)
    }

    pub fn took(&self, answer: Result<overterm_kube::Answer, Unanswered>) -> Read<Vec<u8>> {
        let answer = answer.map_err(|why| Failed::Said(why.said(&self.context.name)))?;
        if (200..300).contains(&answer.code) {
            return Ok(answer.body);
        }
        let retry_after = answer.retry_after.as_deref();
        Err(Failed::Refused(Status::of_answer(answer.code, retry_after, &answer.body)))
    }

    /// The first `most` rows of a list.
    pub fn rows(&self, call: &Call, listing: &Listing, most: usize) -> Read<Table> {
        let answer = self.get(call, listing.first(most))?;
        listing.reader().read(&answer, None).map_err(|it| Failed::Said(it.to_string()))
    }

    /// One object whole. Neither a Secret nor a ConfigMap is ever asked for, and no Secret
    /// comes out of it.
    pub fn object(
        &self,
        call: &Call,
        kind: &Served,
        namespace: Option<&str>,
        name: &str,
    ) -> Read<Object> {
        let place = overterm_kube_detail::object::Place::new(
            kind.kind.clone(),
            &kind.name,
            namespace,
            name,
        );
        if place.is_secret() {
            return Err(Failed::Said("A Secret is never read for an agent.".into()));
        }
        if is_map(&kind.kind) {
            return Err(Failed::Said("A ConfigMap is never read for an agent.".into()));
        }
        let ask = Ask { path: place.path(), accept: overterm_kube_detail::JSON };
        let answer = self.get(call, ask)?;
        Object::read(&answer).map_err(|it| Failed::Said(it.to_string()))
    }

    /// The items of a list of objects, and where the next page begins.
    pub fn items(&self, call: &Call, path: String) -> Read<(Vec<Value>, Option<String>)> {
        let answer = self.get(call, Ask { path, accept: overterm_kube_detail::JSON })?;
        let mut list: Value = serde_json::from_slice(&answer)
            .map_err(|_| Failed::Said("The server's answer is no list.".into()))?;
        let next = list["metadata"]["continue"].as_str().filter(|it| !it.is_empty());
        let next = next.map(Into::into);
        let Value::Array(items) = list["items"].take() else { return Ok((Vec::new(), next)) };
        Ok((items, next))
    }

    /// Runs what asks the cluster by itself until `done` says something. Everything it asks
    /// is over then.
    pub fn runs<A: Asks, T>(
        &self,
        call: &Call,
        (kept, runs): (Kept<A>, impl Future<Output = ()>),
        mut done: impl FnMut(&mut A) -> Option<T>,
    ) -> Read<T> {
        let mut runs = pin!(runs);
        // It is asked and told in here alone, so nobody else has to say when to look.
        let read = future::poll_fn(|context| {
            let is_over = runs.as_mut().poll(context).is_ready();
            match kept.read(&mut done) {
                Some(it) => Poll::Ready(Some(it)),
                None if is_over => Poll::Ready(None),
                None => Poll::Pending,
            }
        });
        let ended = || Failed::Said("The reads were stopped before they finished.".into());
        self.within(call, read)?.ok_or_else(ended)
    }

    /// Whoever asks the cluster by itself is had from this.
    pub fn client(&self) -> Client {
        Client::new(&self.ways, &self.context, For::Asked, || {}).0
    }
}

impl Agents {
    /// What the cluster serves, as it was read in the last minutes or is now.
    pub(crate) fn discovery(&self, call: &Call, place: &Place) -> Read<Arc<Discovery>> {
        let now = place.ways.clock().now().since;
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|it| now.saturating_sub(it.read) < KNOWN);
        let is_it = |it: &&Known| {
            it.context.name == place.context.name && it.context.is_same_way(&place.context)
        };
        if let Some(known) = kept.iter().find(is_it) {
            return Ok(known.discovery.clone());
        }
        drop(kept);
        let (client, runs) = Client::new(&place.ways, &place.context, For::Asked, || {});
        let cluster = client.cluster();
        cluster.with(|it, now| it.look(true, now));
        let mut runs = pin!(runs);
        let read = future::poll_fn(|context| {
            let _ = runs.as_mut().poll(context);
            cluster.read(|it| match (it.discovery(), it.problem()) {
                (Some(discovery), _) => Poll::Ready(Ok(Arc::new(discovery.clone()))),
                (None, Some(why)) => Poll::Ready(Err(Failed::Refused(why.clone()))),
                _ => Poll::Pending,
            })
        });
        let discovery = place.within(call, read)??;
        let (context, read) = (place.context.clone(), place.ways.clock().now().since);
        let known = Known { context, discovery: discovery.clone(), read };
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|it| it.context.name != known.context.name);
        kept.push(known);
        Ok(discovery)
    }

    /// The kind that a call names, else `usual`.
    pub(crate) fn kind(
        &self,
        call: &Call,
        place: &Place,
        tool: &str,
        usual: Option<&str>,
    ) -> Result<Served, ToolError> {
        let Some(wanted) = text(call, "kind").or(usual) else {
            let why = format!("{tool} needs “kind” — pods, deploy, svc, a CRD's plural…");
            return Err(ToolError::arguments(why));
        };
        let discovery = self.discovery(call, place)?;
        find(&discovery, wanted).cloned().ok_or_else(|| {
            let name = &place.context.name;
            ToolError::refused(format!("{name} serves no kind “{wanted}”."))
        })
    }
}

/// Short names that aren't the server's, but k9s's: agents and people know them.
const SHORT: [(&str, &str); 8] = [
    ("dp", "deployments.apps"),
    ("sec", "secrets"),
    ("jo", "jobs.batch"),
    ("np", "networkpolicies.networking.k8s.io"),
    ("cr", "clusterroles.rbac.authorization.k8s.io"),
    ("crb", "clusterrolebindings.rbac.authorization.k8s.io"),
    ("rb", "rolebindings.rbac.authorization.k8s.io"),
    ("ro", "roles.rbac.authorization.k8s.io"),
];

pub(crate) fn find<'a>(discovery: &'a Discovery, name: &str) -> Option<&'a Served> {
    let short = SHORT.iter().find(|it| it.0.eq_ignore_ascii_case(name.trim()));
    short.and_then(|it| discovery.find(it.1)).or_else(|| discovery.find(name))
}

/// `pod`, or its plural where the server says no singular.
pub(crate) fn singular(kind: &Served) -> &str {
    if kind.singular.is_empty() { &kind.kind.resource } else { &kind.singular }
}

pub(crate) fn is_secret(kind: &Kind) -> bool {
    kind.group.is_empty() && &*kind.resource == "secrets"
}

pub(crate) fn is_map(kind: &Kind) -> bool {
    kind.group.is_empty() && &*kind.resource == "configmaps"
}

/// Pods as the API has them wherever it is asked.
pub(crate) fn pods() -> Served {
    core("pods", "Pod", "pod", true)
}

pub(crate) fn core(plural: &str, name: &str, singular: &str, namespaced: bool) -> Served {
    let mut served = api("", "v1", plural, name, singular);
    served.kind.namespaced = namespaced;
    served
}

/// A kind of a namespace's objects that every server has so.
pub(crate) fn api(group: &str, version: &str, plural: &str, name: &str, singular: &str) -> Served {
    Served {
        kind: Kind::new(group, version, plural, true),
        name: name.into(),
        singular: singular.into(),
        short: Vec::new(),
        categories: Vec::new(),
        verbs: Default::default(),
        subresources: Vec::new(),
    }
}

/// What a list is asked with.
pub(crate) fn selectors(label: Option<&str>, field: Option<&str>) -> Selectors {
    Selectors { label: label.map(Into::into), field: field.map(Into::into) }
}
