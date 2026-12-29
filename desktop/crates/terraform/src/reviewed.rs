//! Terraform in a review, over its files: the roots that would do something else for it,
//! production first, each planned where the review's head is checked out, and the plans
//! posted to its pull request.
//!
//! - **It reads while its review is on screen**, and nothing before a file of Terraform's is
//!   among those that changed, or one of a module or a root.
//! - **A plan is asked about each time** ([`reviewing`](crate::reviewing)).
//! - **What is posted is what was shown**, to the letter, after a yes to it. All is read again
//!   after that yes, the pull request too, and where it is another by then the person is asked
//!   again.
//! - Nothing here knows the review's view: it is told what is reviewed ([`Reviewed`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyView, App, Context, Entity, SharedString, Task, WeakEntity, Window, prelude::*};
use overterm_field::here;
use overterm_git::review::Source;
use overterm_git::worktree;
use overterm_github::program::{Gh, answer};
use overterm_github::pull_request::Summary;
use overterm_platform::Platform;
use overterm_platform::process::{Cancel, Processes};
use overterm_terraform::agent::{self, Titled};
use overterm_terraform::apply::Question;
use overterm_terraform::marked::Badge;
use overterm_terraform::review::{
    self, Candidate, Head, Posted, Tree, Wanted, comment, head, in_order, is_same_commit, postable,
    short,
};
use overterm_terraform::roots::is_terraforms;
use overterm_terraform_run::session::{Place, PlanNow, PlanRun};
use overterm_terraform_run::{Old, Scope, What};
use overterm_window::{ChromeTheme, Workspace};

use crate::asking::confirmation;
use crate::hands::{At, Does};
use crate::jobs::Job;
use crate::known::{Shared, Terraform};
use crate::page::ago;
use crate::panel::{Roots, RootsPanel};
use crate::plan::sentence;
use crate::reading::{Listed, Overview, Reading, name};
use crate::reviewing::ForReview;

/// How often it is looked how the plans go.
const OFTEN: Duration = Duration::from_millis(500);

/// A review whose files are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewed {
    /// The checkout that it is looked at from.
    pub root: PathBuf,
    pub source: Source,
    /// The files that it changes, from the checkout's top, a renamed one's old path too.
    pub changed: Vec<String>,
}

/// The section as a window has it.
#[derive(Clone)]
pub struct ReviewedRoots(pub(crate) Entity<Section>);

impl ReviewedRoots {
    pub fn new(
        app: &Entity<Terraform>,
        roots: &Roots,
        platform: &Platform,
        processes: &Processes,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let gh = Gh::find(processes, &platform.environment());
        let (window, app, roots) = (cx.weak_entity(), app.clone(), roots.0.clone());
        Self(cx.new(|cx| Section {
            _settings: cx.observe(&app, |this: &mut Section, _, cx| this.read(cx)),
            app,
            roots,
            window,
            gh: gh.map(|gh| GitHub { gh, processes: processes.clone() }),
            theme: ChromeTheme::default(),
            reviewed: None,
            found: None,
            is_folded: false,
            says: None,
            reading: None,
            looking: None,
            posting: None,
        }))
    }

    /// With this one in place of the person's: a test's stand-in.
    #[cfg(test)]
    pub fn with_gh(self, gh: Gh, processes: Processes, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.gh = Some(GitHub { gh, processes }));
        self
    }

    pub fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    pub fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }

    /// The review that is on screen, with its files read. `None` while there is none: then
    /// nothing is read.
    pub fn look(&self, reviewed: Option<Reviewed>, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            if it.reviewed.as_ref().map(|it| (&it.root, &it.source))
                != reviewed.as_ref().map(|it| (&it.root, &it.source))
            {
                (it.found, it.says) = (None, None);
            }
            it.reviewed = reviewed;
            it.read(cx);
        });
    }
}

#[derive(Clone)]
pub(crate) struct GitHub {
    gh: Gh,
    processes: Processes,
}

pub(crate) struct Section {
    app: Entity<Terraform>,
    roots: Entity<RootsPanel>,
    window: WeakEntity<Workspace>,
    gh: Option<GitHub>,
    pub theme: ChromeTheme,
    reviewed: Option<Reviewed>,
    /// `None` until it is read, and where it touches no root.
    pub found: Option<Arc<Found>>,
    pub is_folded: bool,
    /// What became of the last press.
    pub says: Option<SharedString>,
    reading: Option<Task<()>>,
    looking: Option<Task<()>>,
    /// It goes on when the review is left: what was said yes to is done.
    pub posting: Option<Task<()>>,
    _settings: gpui::Subscription,
}

/// What a review touches, as it was a moment ago.
pub(crate) struct Found {
    /// Of the checkout that has the head, else of the one that is looked from.
    overview: Arc<Overview>,
    /// That checkout as the panel knows it.
    top: PathBuf,
    pub head: Option<Head>,
    /// `pull request #4`.
    pub of: String,
    pub commit: Option<String>,
    pub pull: Option<i64>,
    /// The pull request's branch.
    branch: String,
    /// Why nobody can say where the head is.
    pub problem: Option<String>,
    pub roots: Vec<Touched>,
}

pub(crate) struct Touched {
    pub path: String,
    pub why: String,
    pub badge: Option<Badge>,
    is_production: bool,
    /// `None` where the checkout doesn't have it.
    pub place: Option<Place>,
}

impl Found {
    /// Whether what is reviewed is there to be planned.
    pub fn is_here(&self) -> bool {
        self.head.as_ref().is_some_and(|it| it.behind.is_none())
    }
}

/// A comment as it was shown.
struct Shown {
    number: i64,
    plans: Vec<Posted>,
    left: Vec<String>,
    text: String,
}

impl Section {
    fn read(&mut self, cx: &mut Context<Self>) {
        let is_on = self.app.read(cx).is_on;
        let Some(reviewed) = self.reviewed.clone().filter(|_| is_on) else {
            (self.reading, self.looking, self.found) = (None, None, None);
            return cx.notify();
        };
        let (shared, gh) = (self.app.read(cx).shared.clone(), self.gh.clone());
        let found =
            cx.background_executor().spawn(async move { find(&shared, gh.as_ref(), &reviewed) });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.found = found.map(Arc::new);
                this.look(cx);
                cx.notify();
            });
        }));
    }

    /// The plans go on in the session, whoever began them.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = self.found.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(OFTEN).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
    }

    /// The last plan of a root in the head's checkout.
    pub fn last(&self, root: &Touched, cx: &App) -> Option<PlanRun> {
        self.app.read(cx).session().plans(root.place.as_ref()?).into_iter().next()
    }

    /// Whether that is of another commit than the one that is reviewed.
    pub fn is_of_another(&self, run: &PlanRun, found: &Found, cx: &App) -> bool {
        let stamps = self.app.read(cx).shared.stamps();
        let wanted = found.commit.as_deref().zip(stamps.get(run.id()));
        wanted.is_some_and(|(wanted, at)| !is_same_commit(&at.commit, wanted))
    }

    pub fn plan(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.does(path, Does::Plan(Scope::All), window, cx);
    }

    /// With its own question, which is asked each time.
    pub fn init(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.does(path, Does::Run(Job::Init), window, cx);
    }

    fn does(&mut self, path: &str, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.found.clone().filter(|it| it.is_here()) else { return };
        self.says = None;
        let review = ForReview { of: found.of.clone(), commit: found.commit.clone(), told: None };
        let at = At {
            top: found.top.clone(),
            overview: found.overview.clone(),
            path: path.to_owned(),
            review: Some(review),
        };
        self.roots.update(cx, |it, cx| it.begin(does, at, window, cx));
        cx.notify();
    }

    // Posting.

    pub fn post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compose(None, window, cx);
    }

    /// `agreed` is what the person has just said yes to: it is posted where it still is so.
    fn compose(&mut self, agreed: Option<Shown>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(reviewed), Some(found), Some(gh)) =
            (self.reviewed.clone(), self.found.clone(), self.gh.clone())
        else {
            self.says = agreed.map(|_| "Nothing was posted: the review was left.".into());
            return cx.notify();
        };
        self.says = Some(if agreed.is_some() { "Posting…" } else { "Reading the plans…" }.into());
        cx.notify();
        let shared = self.app.read(cx).shared.clone();
        let done = cx.background_executor().spawn(async move {
            let shown = compose(&shared, &gh, &reviewed, &found)?;
            let is_same = |agreed: &Shown| {
                agreed.number == shown.number && ageless(&agreed.plans) == ageless(&shown.plans)
            };
            match agreed.filter(is_same) {
                Some(agreed) => gh.post(&reviewed.root, agreed).map(|_| None),
                None => Ok(Some(shown)),
            }
        });
        let was_agreed = self.says.as_deref() == Some("Posting…");
        self.posting = Some(cx.spawn_in(window, async move |this, cx| {
            let done: Result<Option<Shown>, String> = done.await;
            let _ = here::update(&this, cx, |this, window, cx| {
                this.posting = None;
                match done {
                    Err(why) => this.says = Some(why.into()),
                    Ok(None) => this.says = Some("The plans were posted.".into()),
                    Ok(Some(shown)) => {
                        this.says = None;
                        this.ask(shown, was_agreed, window, cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn ask(&mut self, shown: Shown, is_again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut lines =
            vec!["Posted as it reads here, by your gh, with what is secret masked:".to_owned()];
        // Each line whole: what a line begins with is a part of it.
        lines.extend(shown.text.split('\n').map(|it| format!("│ {it}")));
        if !shown.left.is_empty() {
            lines.push(String::new());
            lines.push("Left out:".to_owned());
            lines.extend(shown.left.iter().map(|it| format!("  {it}")));
        }
        let question = Question {
            title: format!("Post to pull request #{}?", shown.number),
            scope: "GitHub · a comment that everyone who can read the pull request sees".into(),
            lines,
            typed: None,
            moves: None,
            button: "Post",
            is_production: false,
            // It is in people's mail at once: Return doesn't post it.
            is_destructive: true,
        };
        let asks = confirmation(
            &question,
            is_again.then_some("It is another by now than you were asked."),
        );
        let (this, workspace) = (cx.weak_entity(), self.window.clone());
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if yes {
                    this.compose(Some(shown), window, cx);
                }
            });
        };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }
}

/// They grow older while they are read.
fn ageless(plans: &[Posted]) -> Vec<Posted> {
    plans.iter().map(|it| Posted { age: String::new(), ..it.clone() }).collect()
}

/// It reads, blocking. `None`: it touches no root.
fn find(shared: &Shared, gh: Option<&GitHub>, reviewed: &Reviewed) -> Option<Found> {
    let listed = Listed::read(shared, &reviewed.root)?;
    let file = |path: &str| path.rsplit('/').next().is_some_and(is_terraforms);
    if listed.touched(&reviewed.changed).is_empty() && !reviewed.changed.iter().any(|it| file(it)) {
        return None;
    }
    let git = |asked: &[&str]| shared.git(listed.checkout.top(), asked);
    let worktrees = git(&["worktree", "list", "--porcelain"]).unwrap_or_default();
    let trees = worktree::parse(&worktrees).into_iter().filter(|it| !it.bare && !it.prunable);
    let trees: Vec<Tree> = trees
        .map(|it| Tree { folder: it.path.into(), branch: it.branch, commit: it.head })
        .collect();
    let is_own =
        |tree: &&Tree| tree.folder.canonicalize().is_ok_and(|it| it == listed.checkout.top());
    let own = trees.iter().find(is_own).cloned().unwrap_or_else(|| Tree {
        folder: reviewed.root.clone(),
        branch: None,
        commit: None,
    });

    let resolved = |it: &str| {
        let commit = format!("{it}^{{commit}}");
        let asked = ["rev-parse", "--verify", "--quiet", "--end-of-options", &commit];
        git(&asked).map(|it| it.trim().to_owned()).filter(|it| review::is_commit(it))
    };
    let at = |it: &str| Wanted::of(it, resolved(it));
    let (mut pull, mut branch, mut problem) = (None, String::new(), None);
    let (of, wanted) = match &reviewed.source {
        Source::Branch { branch, .. } => (format!("the branch {}", name(branch)), Wanted::Here),
        Source::Uncommitted { .. } => ("what isn’t committed".to_owned(), Wanted::Here),
        Source::Range { base, head } => (format!("{} since {}", said(head), said(base)), at(head)),
        Source::Commits { from, to } if from == to => (format!("commit {}", said(to)), at(to)),
        Source::Commits { from, to } => (format!("commits {} to {}", said(from), said(to)), at(to)),
        Source::Paths { head, .. } => (said(head), at(head)),
        Source::PullRequest(number) => {
            pull = Some(*number);
            let read = match gh {
                Some(gh) => gh.pull_request(&reviewed.root, *number),
                None => Err("GitHub’s gh isn’t installed.".to_owned()),
            };
            let read = read.map_err(|why| problem = Some(why)).ok();
            branch = read.as_ref().map(|it| it.branch.clone()).unwrap_or_default();
            let wanted = Wanted::PullRequest {
                branch: branch.clone(),
                is_a_forks: read.as_ref().is_none_or(|it| it.cross_repository),
                commit: read.and_then(|it| it.head_oid).filter(|it| review::is_commit(it)),
            };
            (format!("pull request #{number}"), wanted)
        }
    };
    let head = head(&wanted, &own, &trees);

    // The roots are as the head has them, where it is here.
    let is_elsewhere = |it: &&Head| it.behind.is_none() && it.tree.folder != own.folder;
    let elsewhere = head.as_ref().filter(is_elsewhere).map(|it| it.tree.folder.clone());
    let (top, listed) = match elsewhere {
        Some(top) => (top.clone(), Listed::read(shared, &top)?),
        None => (reviewed.root.clone(), listed),
    };
    let touched = listed.touched(&reviewed.changed);
    if touched.is_empty() {
        return None;
    }
    let overview = Overview::of(shared, listed);
    let is_here = |path: &str| overview.list.roots().any(|it| it.path == path);
    let roots = touched.into_iter().map(|(path, why)| {
        let judged = overview.judge(shared, &path, None, &[]);
        let root = overview.checkout.root(&path).filter(|_| is_here(&path));
        let is_there = root.is_some();
        Touched {
            why: why.to_string(),
            badge: judged.badge().filter(|_| is_there),
            is_production: is_there && judged.mark().is_production,
            place: root.map(|root| overview.place(&path, &root)),
            path,
        }
    });
    let mut roots: Vec<Touched> = roots.collect();
    in_order(&mut roots, |it| (it.is_production, &it.path));
    let commit = wanted.commit().map(str::to_owned);
    let overview = Arc::new(overview);
    Some(Found { overview, top, head, of, commit, pull, branch, problem, roots })
}

/// A commit or a name in a sentence.
fn said(it: &str) -> String {
    if review::is_commit(it) { short(it).to_owned() } else { name(it) }
}

/// The comment as it would be posted now. An error where there is nothing to post.
fn compose(
    shared: &Shared,
    gh: &GitHub,
    reviewed: &Reviewed,
    before: &Found,
) -> Result<Shown, String> {
    let nothing = |why: &str| Err(format!("Nothing was posted. {why}"));
    let Some(found) = find(shared, Some(gh), reviewed) else {
        return nothing("The review touches no root any more.");
    };
    if let Some(why) = &found.problem {
        return nothing(&sentence(why));
    }
    let (Some(number), Some(commit)) = (found.pull, &found.commit) else {
        return nothing("Nobody can say at which commit the pull request is.");
    };
    // What is on screen is of that one too.
    let is_same = before.commit.as_deref().is_some_and(|it| is_same_commit(it, commit));
    if !is_same {
        let why = format!("The pull request is at {} by now. Reload the review.", short(commit));
        return nothing(&why);
    }
    if !found.is_here() {
        return nothing("No checkout here is at the pull request’s head.");
    }
    let mut candidates = Vec::new();
    let mut left = Vec::new();
    for root in &found.roots {
        let run = root.place.as_ref().map(|it| shared.session.plans(it));
        let run = run.and_then(|it| it.into_iter().next());
        match run.as_ref().map(|run| (run, run.now())) {
            Some((run, PlanNow::Planned(shown))) => {
                candidates.push(candidate(shared, &root.path, run, &shown));
            }
            Some((run, _)) if !run.is_over() => {
                left.push(format!("{}: its plan goes on.", name(&root.path)));
            }
            Some(_) => left.push(format!("{}: its last plan has failed.", name(&root.path))),
            None => left.push(format!("{}: it isn’t planned.", name(&root.path))),
        }
    }
    let (plans, not_posted) = postable(candidates, commit, &found.branch);
    left.splice(0..0, not_posted);
    if plans.is_empty() {
        return nothing(&left.join(" "));
    }
    let text = comment(&plans);
    Ok(Shown { number, plans, left, text })
}

fn candidate(
    shared: &Shared,
    root: &str,
    run: &PlanRun,
    shown: &overterm_terraform_run::session::Shown,
) -> Candidate {
    let place = run.place();
    let reading = Reading::of(shared, &shown.plan, place, run.files());
    let of = Titled {
        root: &place.root,
        workspace: &place.workspace,
        branch: reading.branch.as_deref(),
        is_part: matches!(run.scope(), Scope::Only(_)),
        is_drift_check: *run.scope() == Scope::Drift,
    };
    let old = shared.session.old(run);
    let stamp = shared.stamps().get(run.id()).cloned();
    let applied = |it: &overterm_terraform_run::Logged| {
        it.what == What::Apply && it.place == *place && it.began >= run.began()
    };
    let part = match run.scope() {
        _ if shown.plan.has_errored => Some("a plan that ended with an error"),
        _ if !shown.plan.is_complete => Some("a plan of a part of the changes"),
        Scope::All => None,
        Scope::Destroy => Some("a plan that destroys everything"),
        Scope::Drift => Some("a look for drift"),
        Scope::Only(_) => Some("a plan of some addresses"),
        Scope::Replacing(_) => Some("a plan that makes some of it anew"),
    };
    Candidate {
        root: root.to_owned(),
        summary: agent::summary(&shown.plan.for_agent(), &reading.chains, &of),
        is_clean: stamp.as_ref().is_some_and(|it| it.loose.is_none()) && old != Some(Old::Files),
        commit: stamp.map(|it| it.commit),
        part,
        was_applied: shared.session.logged().iter().any(applied),
        age: run.began().elapsed().map(ago).unwrap_or_default(),
        stale: old.map(|it| it.to_string()),
    }
}

impl GitHub {
    fn pull_request(&self, folder: &Path, number: i64) -> Result<Summary, String> {
        const FIELDS: &str =
            "number,title,headRefName,headRefOid,isCrossRepository,baseRefName,state,isDraft,url";
        let asked = ["pr", "view", &number.to_string(), "--json", FIELDS].map(str::to_owned);
        let said = self.gh.run(folder, &asked, &Cancel::new()).map_err(|why| why.to_string())?;
        let read = Summary::parse_list(format!("[{said}]").as_bytes());
        let read = read.ok().and_then(|it| it.into_iter().next()).filter(|it| it.number == number);
        read.ok_or_else(|| "What gh says of the pull request can’t be read.".to_owned())
    }

    fn post(&self, folder: &Path, shown: Shown) -> Result<(), String> {
        let asked = ["pr", "comment", &shown.number.to_string(), "--body-file", "-"];
        let run = self.gh.read(folder, &asked.map(str::to_owned)).input(shown.text);
        let said = answer(self.processes.run(run, &Cancel::new()));
        // It may have got there all the same: nobody is told that it hasn't.
        said.map(drop).map_err(|why| {
            format!("gh says: {why} Look at the pull request before you post again.")
        })
    }
}
