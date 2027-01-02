//! The clusters for the agents' tools, which ask on threads of their own whether a page is
//! on screen or not.
//!
//! They have the contexts, the ways and the choices that the page has. The files are looked
//! at for each question, for nobody else may be looking at them; what they were and what a
//! cluster was asked for is kept for the next.

use std::path::Path;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::{BoxFuture, FutureExt as _};
use gpui::{App, AsyncApp, Entity, WeakEntity};
use overterm_git::program::Git;
use overterm_kube_agents::{Clusters as Theirs, Worktree};
use overterm_platform::Platform;
use overterm_platform::process::Processes;

use crate::clusters::Clusters;
use crate::rail::{Place, ask, top_of};

type Answer = Result<Theirs, String>;

/// Who waits for them, and the top of the checkout that one works in.
struct Wants {
    top: Option<String>,
    says: oneshot::Sender<Answer>,
}

/// Asks the app for its clusters, from any thread.
#[derive(Clone)]
pub struct Asker {
    asks: mpsc::UnboundedSender<Wants>,
    platform: Platform,
}

const OFF: &str = "Kubernetes is off — Settings ▸ Kubernetes.";
const GONE: &str = "The app is closing.";
const OTHERS: &str = "The settings of Kubernetes change just now: ask again.";
/// So often the files are read anew for one question while the settings change.
const LOOKS: usize = 5;

impl Asker {
    pub fn new(clusters: &Entity<Clusters>, cx: &mut App) -> Self {
        let (asks, mut asked) = mpsc::unbounded::<Wants>();
        let platform = clusters.read(cx).platform().clone();
        let clusters = clusters.downgrade();
        let answers = async move |cx: &mut AsyncApp| {
            // One after the other: what the first read is there for the next.
            while let Some(wants) = asked.next().await {
                // An agent that was stopped meanwhile waits for nothing.
                if !wants.says.is_canceled() && answer(&clusters, wants, cx).await.is_err() {
                    return;
                }
            }
        };
        cx.spawn(answers).detach();
        Self { asks, platform }
    }

    /// `folder` is where the agent works. Which checkout that is in is looked up here, on
    /// the disk.
    pub fn clusters(&self, folder: Option<&Path>) -> BoxFuture<'static, Answer> {
        let (says, answer) = oneshot::channel();
        let top = folder.and_then(|it| top_of(it, &self.platform));
        let top = top.map(|it| it.to_string_lossy().into_owned());
        let _ = self.asks.unbounded_send(Wants { top, says });
        async move { answer.await.unwrap_or_else(|_| Err(GONE.into())) }.boxed()
    }
}

/// Answers with what was read by the settings that hold at that moment. By older ones a
/// context may stand there as nobody's production that the person has marked since.
async fn answer(
    clusters: &WeakEntity<Clusters>,
    Wants { top, says }: Wants,
    cx: &mut AsyncApp,
) -> Result<(), Gone> {
    let mut wants = Some(says);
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
            is_so.then(|| says(it.for_agents(top.as_deref()))).is_some()
        });
        if is_said.map_err(|_| Gone)? {
            return Ok(());
        }
    }
    says(Err(OTHERS.into()));
    Ok(())
}

/// A bound checkout for the agents' tools, read now: git runs for it, so it isn't for the
/// main thread.
pub fn worktree(top: &str, platform: &Platform, processes: &Processes) -> Worktree {
    let root = Path::new(top).to_owned();
    let Place { checkout, manifests, stands, unlisted, .. } =
        Place::read(&root, platform, processes);
    let git = Git::new(processes, &platform.environment());
    let git = move |words| match &git {
        Some(git) => ask(git, &root, words),
        None => Err("git isn't installed.".into()),
    };
    Worktree { checkout, manifests, stands, unlisted, git: Box::new(git) }
}

/// There is no app any more. Who waits hears it by nobody answering.
struct Gone;

impl Clusters {
    fn for_agents(&self, top: Option<&str>) -> Answer {
        if !self.options().is_on {
            return Err(OFF.into());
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
            binding: top.and_then(|it| self.bindings.of(it)).cloned(),
        })
    }
}
