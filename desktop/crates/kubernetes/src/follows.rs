//! The rollouts and the commits on their way that somebody follows, for the whole app: they
//! go on while the page is put away, and the tab that each began in is marked at its end, whichever window has it by then.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context as Cx, Task};
use overterm_agents::attention::{Mark, Source};
use overterm_git::program::Git;
use overterm_kube::{Context, Ways};
use overterm_kube_detail::follow::{End, FAILS, Follow, Until, has_rollout};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::git::Commit;
use overterm_kube_gitops::lands::Lands;
use overterm_kube_gitops::reach::Run;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_layout::PaneId;
use overterm_window::window_of;

use crate::clusters::{Clusters, wall};
use crate::page::Page;
use crate::rail::ask;

/// An object longer than this isn't read.
const LONGEST: usize = 4 << 20;

pub struct Followed {
    context: Context,
    follow: Arc<Follow>,
    /// The pane that was in front as it began.
    from: Option<PaneId>,
    _reads: Task<()>,
}

enum Read {
    Goes,
    Ends(End),
    Failed(String),
}

/// The checkout whose git says which commit was made from which.
#[derive(Clone)]
struct Asked {
    git: Git,
    root: PathBuf,
}

async fn read(
    ways: Ways,
    context: Context,
    follow: Arc<Follow>,
    git: Option<Asked>,
    now: Duration,
) -> Read {
    let object = Ask { path: follow.place.path(), accept: "application/json" };
    match ways.get_at_most(LONGEST, &context, For::Asked, object).await {
        Ok(it) if (200..300).contains(&it.code) => {
            let run = git.map(|it| move |words| ask(&it.git, &it.root, words));
            let run = run.as_ref().map(|it| it as &Run);
            match follow.read(&it.body, now, wall(), run) {
                Ok(end) => end.map_or(Read::Goes, Read::Ends),
                Err(why) => Read::Failed(why),
            }
        }
        Ok(it) if it.code == 404 => Read::Ends(follow.gone()),
        Ok(it) => {
            let status = Status::of_answer(it.code, it.retry_after.as_deref(), &it.body);
            Read::Failed(match status.message.is_empty() {
                true => format!("the answer was {}", it.code),
                false => status.message,
            })
        }
        Err(why) => Read::Failed(why.said(&context.name)),
    }
}

impl Clusters {
    pub fn is_followed(&self, context: &Context, place: &Place) -> bool {
        self.follows.iter().any(|it| it.is(context, place))
    }

    #[cfg(test)]
    pub fn is_following(&self) -> bool {
        !self.follows.is_empty()
    }

    pub fn stop_follow(&mut self, context: &Context, place: &Place, cx: &mut Cx<Self>) {
        self.follows.retain(|it| !it.is(context, place));
        cx.notify();
    }

    /// Until its rollout is over. One that is followed already goes on as it did.
    pub fn follow_rollout(
        &mut self,
        context: &Context,
        place: &Place,
        from: Option<PaneId>,
        cx: &mut Cx<Self>,
    ) -> Result<(), String> {
        if !has_rollout(&place.kind) {
            let only = "Only a Deployment, a StatefulSet or a DaemonSet has a rollout to follow.";
            return Err(only.into());
        }
        self.follow(context, place, Until::RolledOut, None, from, cx)
    }

    /// Until it has applied what is checked out at `root`.
    pub fn follow_commit(
        &mut self,
        context: &Context,
        place: &Place,
        (lands, root): (Lands, PathBuf),
        from: Option<PaneId>,
        cx: &mut Cx<Self>,
    ) -> Result<(), String> {
        let git = self.processes.as_ref().and_then(|it| {
            let git = Git::new(it, &self.platform().environment())?;
            Some(Asked { git, root })
        });
        let git = git.ok_or("There is no git to ask which commit is in which.")?;
        self.follow(context, place, Until::Lands(lands), Some(git), from, cx)
    }

    /// The commit that is waited for.
    pub fn awaited(&self, context: &Context, place: &Place) -> Option<&Commit> {
        let one = self.follows.iter().find(|it| it.is(context, place))?;
        match &one.follow.until {
            Until::Lands(it) => Some(&it.commit),
            Until::RolledOut => None,
        }
    }

    fn follow(
        &mut self,
        context: &Context,
        place: &Place,
        until: Until,
        git: Option<Asked>,
        from: Option<PaneId>,
        cx: &mut Cx<Self>,
    ) -> Result<(), String> {
        if self.is_followed(context, place) {
            return Ok(());
        }
        let most = self.options().follows;
        if self.follows.len() >= most {
            let many = if most == 1 { "1 is" } else { &*format!("{most} are") };
            return Err(format!(
                "{many} followed already, as many as kubernetes.backgroundWatches allows."
            ));
        }
        let executor = cx.background_executor().clone();
        let began = executor.now();
        let title = context.title().to_owned();
        let place = place.clone();
        let follow = Follow { place, context: title, since: Duration::ZERO, until };
        let follow = Arc::new(follow);
        let (of, asked) = (follow.clone(), context.clone());
        let _reads = cx.spawn(async move |this, cx| {
            let mut failed = 0;
            let end = loop {
                let now = executor.now().saturating_duration_since(began);
                let ways = this.read_with(cx, |it, _| {
                    // Another that has its name by now isn't the one that was meant.
                    let context = it.contexts.as_asked(&asked).cloned();
                    context.ok_or_else(|| asked.moved()).map(|at| (it.ways().cloned(), at))
                });
                let is = match ways {
                    Err(_) => return,
                    Ok(Err(why)) => break of.unread(&why),
                    Ok(Ok((None, _))) => Read::Failed("Kubernetes is off".into()),
                    Ok(Ok((Some(ways), at))) => {
                        executor.spawn(read(ways, at, of.clone(), git.clone(), now)).await
                    }
                };
                match is {
                    Read::Goes => failed = 0,
                    Read::Ends(end) => break end,
                    Read::Failed(why) => {
                        failed += 1;
                        if failed >= FAILS {
                            break of.unread(&why);
                        }
                    }
                }
                executor.timer(of.every()).await;
            };
            let _ = this.update(cx, |it, cx| it.ends_follow(&asked, &of.place, end, cx));
        });
        self.follows.push(Followed { context: context.clone(), follow, from, _reads });
        cx.notify();
        Ok(())
    }

    fn ends_follow(&mut self, context: &Context, place: &Place, end: End, cx: &mut Cx<Self>) {
        let Some(at) = self.follows.iter().position(|it| it.is(context, place)) else { return };
        let one = self.follows.remove(at);
        // Not while this is changed: a window's page looks at it.
        cx.defer(move |cx| marks(one.from, end, cx));
        cx.notify();
    }
}

impl Followed {
    fn is(&self, context: &Context, place: &Place) -> bool {
        self.context.name == context.name && self.follow.place == *place
    }
}

/// The tab says how it ended, whoever looks at another.
fn marks(from: Option<PaneId>, end: End, cx: &mut App) {
    let window = |it| Some((it, window_of(it, cx)?));
    let Some((pane, window)) = from.and_then(window) else { return };
    let mark = if end.is_failed { Mark::Failed } else { Mark::Done };
    let words = overterm_agents::shown::line(&end.words);
    let _ = window.update(cx, |it, window, cx| {
        it.tell(pane, Source::Run, mark, &words, window, cx);
    });
}

impl Page {
    pub fn is_followed(&self, place: &Place, cx: &App) -> bool {
        let looks = self.looks.as_ref();
        looks.is_some_and(|it| self.clusters.read(cx).is_followed(&it.context, place))
    }

    /// Its rollout is followed, or isn't any more.
    pub fn toggle_follow(&mut self, place: &Place, cx: &mut Cx<Self>) {
        let Some(context) = self.looks.as_ref().map(|it| it.context.clone()) else { return };
        let says = match self.is_followed(place, cx) {
            true => {
                self.clusters.update(cx, |it, cx| it.stop_follow(&context, place, cx));
                "Its rollout isn't followed any more.".to_owned()
            }
            false => self.begins_follow(&context, place, cx).unwrap_or_else(|why| why),
        };
        self.say(says, cx);
    }

    /// What is said as it begins, or why it doesn't.
    fn begins_follow(
        &mut self,
        context: &Context,
        place: &Place,
        cx: &mut Cx<Self>,
    ) -> Result<String, String> {
        let from = self.window.read_with(cx, |it, _| it.front()).ok().flatten();
        self.clusters.update(cx, |it, cx| it.follow_rollout(context, place, from, cx))?;
        Ok("Its rollout is followed: this tab is marked when it is over.".into())
    }

    /// After a change that rolls something out, where `kubernetes.followAfterWrite` says so.
    /// One that can't be followed is no news: the change was done.
    pub fn follows_after(&mut self, context: &str, place: &Place, cx: &mut Cx<Self>) -> String {
        let clusters = self.clusters.read(cx);
        let context = clusters.contexts.get(context).cloned();
        let Some(context) = context.filter(|_| clusters.options().follows_writes) else {
            return String::new();
        };
        if !has_rollout(&place.kind) {
            return String::new();
        }
        self.begins_follow(&context, place, cx).map(|it| format!(" {it}")).unwrap_or_default()
    }
}

/// What the button and the menu's line for it are called.
pub fn title(is_followed: bool) -> &'static str {
    if is_followed { "Stop Following Rollout" } else { "Follow Rollout" }
}
