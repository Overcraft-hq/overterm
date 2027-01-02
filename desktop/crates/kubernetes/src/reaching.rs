//! Where a saved connection to a pod's database answers now: the near end of its forward,
//! which is started again as the person connects.
//!
//! - **Only a person's connect starts one.** An agent's goes by one that forwards already, or
//!   is told that there is none.
//! - **One that is there is used**, one that stopped is started again on its own port where
//!   that is free, and only then is there a new one. On production it is asked first, as any
//!   forward is. All of it listens on 127.0.0.1 alone.
//! - Two that ask for the same at once wait for one start.

use std::rc::Rc;
use std::time::Duration;

use futures::FutureExt as _;
use futures::future::Shared;
use gpui::{App, AsyncApp, Entity, Task, WeakEntity};
use overterm_database::connection::Connection;
use overterm_database::origin::{Place, Pod, PodOwner};
use overterm_kube::forward::{Target, To, free_port, unusable};
use overterm_kube_detail::database::{LOOPBACK, is_member};
use overterm_window::Confirmation;

use crate::changing::WRITTEN;
use crate::clusters::Clusters;
use crate::forwarding::{NO_FREE, question};
use crate::forwards::{Forward, Goes, State, Wanted};

/// One is waited for so long.
const PATIENCE: Duration = Duration::from_secs(30);
/// Between two looks at it.
const LOOKS: Duration = Duration::from_millis(100);
const QUITS: &str = "Overterm is quitting.";

/// Who asks the person, in the window that is in front. With no window it is a no.
pub type Agrees = Rc<dyn Fn(Confirmation, &mut App) -> Task<bool>>;
/// A start that somebody waits for: the near end, or why there is none.
pub(crate) type Coming = Shared<Task<Result<u16, String>>>;

/// The connection with the address it has now. `None`: no pod's, and its own address holds.
pub fn reaches(
    clusters: &Entity<Clusters>,
    connection: &Connection,
    by_a_person: bool,
    agrees: Agrees,
    cx: &mut App,
) -> Option<Task<Result<Connection, String>>> {
    let origin = connection.origin.as_ref()?;
    let Place::Pod(pod) = origin.place()? else { return None };
    let (pod, said) = (pod.clone(), origin.said());
    let connection = connection.clone();
    let near = connection.port.and_then(|it| u16::try_from(it).ok()).filter(|it| *it > 0);
    let at = move |local: u16| Connection {
        host: LOOPBACK.into(),
        port: Some(local.into()),
        ..connection
    };
    if !by_a_person {
        let all = clusters.read(cx).forwards();
        let goes = all.iter().find(|it| is_of(it, &pod) && matches!(it.state, State::Goes(_)));
        let goes = goes.map(|it| it.kept.goes.local).ok_or_else(|| {
            format!(
                "It is reached through a port-forward to {said}, which isn't running: only you \
                 start one — connect from the Databases page."
            )
        });
        return Some(Task::ready(goes.map(at)));
    }
    if !clusters.read(cx).options().is_on {
        return Some(Task::ready(Err(format!(
            "{said} is in a cluster, and Kubernetes is off in Settings ▸ Kubernetes."
        ))));
    }
    let under_way = clusters.read(cx).coming.iter().find(|it| it.0 == pod).map(|it| it.1.clone());
    let coming = under_way.unwrap_or_else(|| {
        let (this, of) = (clusters.downgrade(), pod.clone());
        let comes = cx.spawn(async move |cx| {
            let came = comes(&this, &of, &said, near, agrees, cx).await;
            let _ = this.update(cx, |it, _| it.coming.retain(|it| it.0 != of));
            came
        });
        let coming = comes.shared();
        clusters.update(cx, |it, _| it.coming.push((pod, coming.clone())));
        coming
    });
    Some(cx.spawn(async move |_| coming.await.map(at)))
}

/// Whether it leads to that database: a StatefulSet's by any of its pods.
fn is_of(it: &Forward, pod: &Pod) -> bool {
    let goes = &it.kept.goes;
    let target = &goes.target;
    let is_it = match (pod.owner, target.to) {
        (PodOwner::Statefulset, To::Pod) => is_member(&target.name, &pod.name),
        (owner, to) => to == to_of(owner) && target.name == pod.name,
    };
    is_it
        && it.kept.context == pod.context
        && target.namespace == pod.namespace
        && i64::from(goes.remote) == pod.port
}

fn to_of(owner: PodOwner) -> To {
    match owner {
        PodOwner::Deployment => To::Deployment,
        PodOwner::Statefulset => To::StatefulSet,
        PodOwner::Service => To::Service,
        PodOwner::Pod => To::Pod,
    }
}

/// The near end of its forward, once that listens.
async fn comes(
    this: &WeakEntity<Clusters>,
    pod: &Pod,
    said: &str,
    near: Option<u16>,
    agrees: Agrees,
    cx: &mut AsyncApp,
) -> Result<u16, String> {
    let quits = |_| QUITS.to_owned();
    // No page may have read the files yet, and the context may be another's by now.
    let read = this.update(cx, |it, cx| it.read_through(cx)).map_err(quits)?;
    if !read.await {
        return Err(WRITTEN.into());
    }
    let target =
        Target { to: to_of(pod.owner), namespace: pod.namespace.clone(), name: pod.name.clone() };
    let known = this.read_with(cx, |it, _| {
        let Some(context) = it.contexts.get(&pod.context).cloned() else {
            let gone = it.failed.clone().unwrap_or_else(|| {
                format!(
                    "{} is no longer in the kubeconfig, so {said} can't be reached.",
                    pod.context
                )
            });
            return Err(gone);
        };
        let ways = it.ways().ok_or(crate::changing::OFF)?;
        if let Some(why) = ways.refused_forward(&context, &target) {
            return Err(why);
        }
        let all = || it.forwards().iter().filter(|it| is_of(it, pod));
        let goes = all().find(|it| matches!(it.state, State::Goes(_)));
        let goes = goes.or_else(|| all().find(|it| !it.state.is_stopped())).map(|it| it.id);
        let stopped = all().find(|it| it.state.is_stopped() && it.context.is_some());
        let stopped = stopped.map(|it| (it.id, it.kept.goes.clone()));
        Ok((context, goes, stopped, it.taken_ports()))
    });
    let (context, goes, stopped, taken) = known.map_err(quits)??;
    let id = match goes {
        Some(id) => id,
        None => {
            let remote = u16::try_from(pod.port).map_err(|_| NO_FREE.to_owned())?;
            let finds = cx.background_executor().spawn(async move {
                let its = stopped.filter(|it| unusable(it.1.local, &taken).is_none());
                let free = || free_port(near.filter(|it| *it >= 1024), &taken);
                (its.is_none().then(free).flatten(), its)
            });
            let (free, again) = finds.await;
            let goes = match &again {
                Some((_, goes)) => goes.clone(),
                None => {
                    let local = free.ok_or(NO_FREE)?;
                    Goes { target, remote, local, is_https: false }
                }
            };
            let wanted = Wanted { context, goes };
            asks(this, &wanted, agrees, cx).await?;
            let started = this.update(cx, |it, cx| match again {
                Some((id, _)) => {
                    it.start_forward_again(id, cx);
                    id
                }
                None => {
                    let id = it.start_forward(wanted, cx);
                    it.forward_prefers(id, pod.pod.clone());
                    id
                }
            });
            started.map_err(quits)?
        }
    };
    listens(this, id, said, cx).await
}

/// On production it is asked first, once for each target as long as the app runs.
async fn asks(
    this: &WeakEntity<Clusters>,
    wanted: &Wanted,
    agrees: Agrees,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let (context, target) = (&wanted.context, &wanted.goes.target);
    let quits = |_| QUITS.to_owned();
    let has_agreed = this.read_with(cx, |it, _| it.has_agreed(context, target)).map_err(quits)?;
    if !context.is_as_production() || has_agreed {
        return Ok(());
    }
    let note = "The connection is reached through it. It is listed on the Kubernetes page, and \
                stopped there.";
    let mut asks = question(wanted, Some(note.into()));
    asks.button = "Forward and Connect".into();
    if !cx.update(|cx| agrees(asks, cx)).await {
        return Err(format!(
            "Not connected: no port-forward was started to {target} in {}, which is production.",
            context.title()
        ));
    }
    this.update(cx, |it, _| it.agrees(context, target)).map_err(quits)
}

async fn listens(
    this: &WeakEntity<Clusters>,
    id: u64,
    said: &str,
    cx: &mut AsyncApp,
) -> Result<u16, String> {
    let quits = |_| QUITS.to_owned();
    let executor = cx.background_executor().clone();
    this.update(cx, |it, cx| it.forward_is_wanted(id, cx)).map_err(quits)?.await;
    let began = executor.now();
    loop {
        let state = this
            .read_with(cx, |it, _| it.forward(id).map(|it| (it.state.clone(), it.kept.goes.local)));
        let why = match state.map_err(quits)? {
            None => return Err(format!("The forward to {said} was stopped.")),
            Some((State::Goes(_), local)) => return Ok(local),
            Some((State::Stopped(why), _)) => {
                return Err(format!("The forward to {said} stopped — {why}"));
            }
            Some((State::Waits(why), _)) => format!(" ({why})"),
            Some(_) => String::new(),
        };
        if executor.now().saturating_duration_since(began) > PATIENCE {
            return Err(format!("The forward to {said} didn't come up in 30 seconds{why}."));
        }
        // Nobody may look at a page, which one that waits for its next try would wait for.
        let wakes = this.update(cx, |it, cx| it.forward_is_wanted(id, cx)).map_err(quits)?;
        drop(wakes);
        executor.timer(LOOKS).await;
    }
}
