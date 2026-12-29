//! The clusters for the agents' tools, which ask on threads of their own whether a page is
//! on screen or not.
//!
//! They have the contexts, the ways and the choices that the page has. The files are looked
//! at for each question, for nobody else may be looking at them; what they were and what a
//! cluster was asked for is kept for the next.

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::{BoxFuture, FutureExt as _};
use gpui::{App, AsyncApp, Entity, WeakEntity};
use overterm_kube_agents::Clusters as Theirs;

use crate::clusters::Clusters;

type Answer = Result<Theirs, String>;

/// Asks the app for its clusters, from any thread.
#[derive(Clone)]
pub struct Asker(mpsc::UnboundedSender<oneshot::Sender<Answer>>);

const OFF: &str = "Kubernetes is off — Settings ▸ Kubernetes.";
const GONE: &str = "The app is closing.";
const OTHERS: &str = "The settings of Kubernetes change just now: ask again.";
/// So often the files are read anew for one question while the settings change.
const LOOKS: usize = 5;

impl Asker {
    pub fn new(clusters: &Entity<Clusters>, cx: &mut App) -> Self {
        let (asks, mut asked) = mpsc::unbounded::<oneshot::Sender<Answer>>();
        let clusters = clusters.downgrade();
        let answers = async move |cx: &mut AsyncApp| {
            // One after the other: what the first read is there for the next.
            while let Some(wants) = asked.next().await {
                // An agent that was stopped meanwhile waits for nothing.
                if !wants.is_canceled() && answer(&clusters, wants, cx).await.is_err() {
                    return;
                }
            }
        };
        cx.spawn(answers).detach();
        Self(asks)
    }

    pub fn clusters(&self) -> BoxFuture<'static, Answer> {
        let (wants, answer) = oneshot::channel();
        let _ = self.0.unbounded_send(wants);
        async move { answer.await.unwrap_or_else(|_| Err(GONE.into())) }.boxed()
    }
}

/// Answers with what was read by the settings that hold at that moment. By older ones a
/// context may stand there as nobody's production that the person has marked since.
async fn answer(
    clusters: &WeakEntity<Clusters>,
    wants: oneshot::Sender<Answer>,
    cx: &mut AsyncApp,
) -> Result<(), Gone> {
    let mut wants = Some(wants);
    let mut says = |answer| {
        if let Some(wants) = wants.take() {
            let _ = wants.send(answer);
        }
    };
    for _ in 0..LOOKS {
        let begun = clusters.update(cx, |it, cx| (it.options().clone(), it.look_once(cx)));
        let (options, Some(look)) = begun.map_err(|_| Gone)? else {
            says(Err(OFF.into()));
            return Ok(());
        };
        look.await;
        // In one go: between a look at the settings and the answer nobody changes them.
        let is_said = clusters.read_with(cx, |it, _| {
            let is_so = *it.options() == options;
            is_so.then(|| says(it.for_agents())).is_some()
        });
        if is_said.map_err(|_| Gone)? {
            return Ok(());
        }
    }
    says(Err(OTHERS.into()));
    Ok(())
}

/// There is no app any more. Who waits hears it by nobody answering.
struct Gone;

impl Clusters {
    fn for_agents(&self) -> Answer {
        if !self.options().is_on {
            return Err(OFF.into());
        }
        if let Some(why) = self.cannot {
            return Err(why.into());
        }
        let Some(ways) = self.ways() else {
            let why = self.failed.clone();
            return Err(why.unwrap_or_else(|| "The kubeconfig wasn't read yet.".into()));
        };
        let scope =
            |it: &overterm_kube::Context| Some((it.name.clone(), self.remembered.scope(&it.name)?));
        Ok(Theirs {
            contexts: self.contexts.clone(),
            problems: self.unread.iter().map(ToString::to_string).collect(),
            ways: ways.clone(),
            selected: self.remembered.context().map(Into::into),
            scopes: self.contexts.iter().filter_map(scope).collect(),
        })
    }
}
