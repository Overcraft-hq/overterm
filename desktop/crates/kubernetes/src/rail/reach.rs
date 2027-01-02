//! Whether what is checked out has got to the cluster, for each that deploys it: the
//! checkout's git is asked in the background, one after another, and an answer is kept for as
//! long as nothing that git reads is another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{App, AppContext as _, Context as Cx, Task, Window};
use overterm_git::program::Git;
use overterm_git::review::Source;
use overterm_kube::Context;
use overterm_kube_detail::object::Place as At;
use overterm_kube_gitops::checkout::deploys::{Goes, Line};
use overterm_kube_gitops::reach::{Answer, Asks, Stands, answer};
use overterm_kube_gitops::summary::served;

use super::Rail;
use super::reading::{Place, ask};
use super::runs::Runs;
use super::view::Name;
use crate::detail::place_of;
use crate::going::To;

/// So many are held against the checkout, those that own what is bound first: each is some
/// runs of git, and a repository may be a thousand Applications'.
const MOST: usize = 50;
/// What git printed is kept for the next question up to this: a branch's commit, not a
/// list of files.
const SHORT: usize = 4 << 10;

/// Shows a review of a checkout.
pub type Reviews = Rc<dyn Fn(PathBuf, Source, &mut Window, &mut App)>;
pub(super) type Known = Arc<Mutex<HashMap<Vec<String>, Result<String, String>>>>;

/// What kind of line it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    Reached,
    Failed,
    Besides,
}

#[derive(Default)]
pub struct Reaches {
    /// What the checkout was at when these were answered.
    stands: Option<Stands>,
    /// By the line's name, each to what was asked: `None` once the checkout is at something
    /// else, and it stays until another is there.
    answers: HashMap<String, (Option<Asks>, Answer)>,
    /// What git said since: most of the questions have the same branch in them.
    pub(super) known: Known,
    pub runs: Runs,
    asking: Option<Task<()>>,
    looking: Option<Task<()>>,
    telling: Option<Task<()>>,
    /// How often git was asked.
    #[cfg(test)]
    pub answered: usize,
}

impl Reaches {
    pub fn of(&self, name: &str) -> Option<&Answer> {
        self.answers.get(name).map(|it| &it.1)
    }

    /// Nobody looks. What is known stays.
    pub fn rest(&mut self) {
        (self.asking, self.looking) = (None, None);
        if self.runs.asking.take().is_some() {
            self.runs.of = None;
        }
    }
}

/// Asks the checkout's git, and what it printed only once.
pub(super) fn asker<'a>(
    git: &'a Git,
    root: &'a Path,
    known: &'a Known,
) -> impl Fn(Vec<String>) -> Result<String, String> + 'a {
    move |words| {
        if let Some(it) = known.lock().unwrap().get(&words) {
            return it.clone();
        }
        let said = ask(git, root, words.clone());
        let (Ok(text) | Err(text)) = &said;
        if text.len() <= SHORT {
            known.lock().unwrap().insert(words, said.clone());
        }
        said
    }
}

impl Rail {
    /// The checkout and what it is at, while somebody looks. What was said of it when it was
    /// at something else is to be asked again.
    pub(super) fn stands_now(&mut self) -> Option<(Arc<Place>, Stands)> {
        let place = self.checkout().cloned()?;
        let stands = place.stands.clone().filter(|_| self.is_shown)?;
        if self.reaches.stands.as_ref() != Some(&stands) {
            self.reaches.asking = None;
            self.reaches.known = Known::default();
            self.reaches.stands = Some(stands.clone());
            self.reaches.answers.values_mut().for_each(|it| it.0 = None);
            (self.reaches.runs.asking, self.reaches.runs.of) = (None, None);
        }
        Some((place, stands))
    }

    /// Asks for the next that isn't known.
    pub(super) fn reach(&mut self, cx: &mut Cx<Self>) {
        let Some((place, stands)) = self.stands_now() else { return };
        if self.reaches.asking.is_some() {
            return;
        }
        let asks = self.deploys.lines.iter().filter_map(|it| Some((&it.name, it.reach.as_ref()?)));
        let is_new = |name: &String, asks: &Asks| {
            self.reaches.answers.get(name).is_none_or(|it| it.0.as_ref() != Some(asks))
        };
        let next = asks.take(MOST).find(|(name, it)| is_new(name, &it.asks));
        let Some((name, asks)) = next.map(|(name, it)| (name.clone(), it.asks.clone())) else {
            // Those that are gone would only grow in number.
            let names: Vec<&String> = self.deploys.lines.iter().map(|it| &it.name).collect();
            if !names.is_empty() {
                self.reaches.answers.retain(|name, _| names.contains(&name));
            }
            return;
        };
        let platform = self.clusters.read(cx).platform().clone();
        let (processes, known) = (self.processes.clone(), self.reaches.known.clone());
        let of = asks.clone();
        let answered = cx.background_spawn(async move {
            let git = Git::new(&processes, &platform.environment())?;
            let root = &place.checkout.root;
            let run = asker(&git, root, &known);
            Some(answer(&of, &stands, root, &run))
        });
        self.reaches.asking = Some(cx.spawn(async move |this, cx| {
            let answer = answered.await;
            let _ = this.update(cx, |this, cx| {
                this.reaches.asking = None;
                let Some(answer) = answer else { return };
                #[cfg(test)]
                {
                    this.reaches.answered += 1;
                }
                this.reaches.answers.insert(name, (Some(asks), answer));
                this.reach(cx);
                cx.notify();
            });
        }));
    }

    /// Whether somebody committed, switched or fetched since; then all of the checkout is
    /// read again.
    pub(super) fn look_again(&mut self, cx: &mut Cx<Self>) {
        let Some(place) = self.checkout().filter(|it| it.stands.is_some()).cloned() else {
            return;
        };
        let platform = self.clusters.read(cx).platform().clone();
        let processes = self.processes.clone();
        let of = place.clone();
        let read = cx.background_spawn(async move {
            let git = Git::new(&processes, &platform.environment())?;
            Stands::read(&|words| ask(&git, &of.checkout.root, words))
        });
        self.reaches.looking = Some(cx.spawn(async move |this, cx| {
            let stands = read.await;
            let _ = this.update(cx, |this, cx| {
                if stands.is_some() && stands != place.stands {
                    this.place(cx);
                }
            });
        }));
    }

    /// Asks an agent why a line isn't well: of what deploys the checkout with what its git
    /// says, where that was asked.
    pub(super) fn ask_agent(&mut self, name: &Name, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(to) = self.asks_of(name) else { return };
        let To::WhyDeploys(goes, _) = &to else { return self.open(Some(to), window, cx) };
        let goes = goes.clone();
        let line = self.deploys.lines.iter().find(|it| it.goes.as_ref() == Some(&goes));
        let known = line.and_then(|it| it.reach.clone().zip(self.reaches.of(&it.name).cloned()));
        let stands = self.reaches.stands.clone().zip(self.checkout().cloned());
        let Some(((question, answer), (stands, place))) = known.zip(stands) else {
            return self.open(Some(to), window, cx);
        };
        let platform = self.clusters.read(cx).platform().clone();
        let processes = self.processes.clone();
        let told = cx.background_spawn(async move {
            let git = Git::new(&processes, &platform.environment());
            let root = &place.checkout.root;
            let run = |words| match &git {
                Some(git) => ask(git, root, words),
                None => Err("git isn't installed.".into()),
            };
            let name = root.file_name().map(|it| it.to_string_lossy()).unwrap_or_default();
            question.told(&answer, &stands, &name, &run)
        });
        self.reaches.telling = Some(cx.spawn_in(window, async move |this, cx| {
            let besides = told.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.open(Some(To::WhyDeploys(goes, besides)), window, cx);
            });
        }));
    }

    /// Whether there are more than are held against the checkout.
    pub(super) fn passes_over(&self) -> Option<String> {
        let count = self.deploys.lines.iter().filter(|it| it.reach.is_some()).count();
        (count > MOST).then(|| format!("Only the first {MOST} are held against this checkout."))
    }

    /// What is said of it, as it is now with what the checkout said.
    pub(crate) fn reached(&self, line: &Line) -> Vec<(String, Says)> {
        let of = line.reach.as_ref().zip(self.reaches.of(&line.name));
        let Some(((question, answer), stands)) = of.zip(self.reaches.stands.as_ref()) else {
            return Vec::new();
        };
        let mut said =
            vec![(answer.manifests.clone(), Says::Reached), (question.source(), Says::Besides)];
        said.extend(question.attempted(stands).map(|it| (it, Says::Failed)));
        let unchanged = answer.changed.iter().filter(|it| {
            // The others are what is pressed for them.
            it.files.is_empty() || self.reviews.is_none()
        });
        let besides = answer.fetched.iter().chain(&answer.since).cloned();
        let besides = besides.chain(unchanged.map(ToString::to_string));
        let besides = besides.chain(answer.besides.iter().cloned());
        said.extend(besides.map(|it| (it, Says::Besides)));
        if answer.is_of_last_fetch {
            said.push(("as of the last fetch".into(), Says::Besides));
        }
        said
    }

    /// Where a line's object is, to ask for it alone.
    fn place_of(&self, line: &Line) -> Option<(Context, At)> {
        let Some(Goes::Object(key)) = &line.goes else { return None };
        let looks = self.looks.as_ref()?;
        let served = served(looks.discovery.as_ref()?).find(|it| it.0 == key.role)?.1;
        let at = place_of(served, key.namespace.as_deref(), &key.name);
        Some((looks.context.clone(), at))
    }

    /// What the button for waiting is called, and whether it is waited for. `None` where what
    /// is checked out is there, or nobody could tell once it is.
    pub(super) fn awaits(&self, line: &Line, answer: &Answer, cx: &App) -> Option<(String, bool)> {
        let (context, at) = self.place_of(line)?;
        if let Some(commit) = self.clusters.read(cx).awaited(&context, &at) {
            return Some((format!("Stop Waiting for {}", commit.short()), true));
        }
        let head = self.reaches.stands.as_ref()?.head.as_ref().filter(|_| answer.is_ahead)?;
        line.reach.as_ref()?.lands(head)?;
        Some((format!("Follow until {}", head.short()), false))
    }

    pub(super) fn toggle_await(&mut self, line: &Line, cx: &mut Cx<Self>) {
        let Some((context, at)) = self.place_of(line) else { return };
        let head = self.reaches.stands.as_ref().and_then(|it| it.head.clone());
        let lands = head.zip(line.reach.as_ref()).and_then(|(head, it)| it.lands(&head));
        let root = self.checkout().map(|it| it.checkout.root.clone());
        let window = self.page.read(cx).window.clone();
        let from = window.read_with(cx, |it, _| it.front()).ok().flatten();
        let said = self.clusters.update(cx, |it, cx| {
            if it.awaited(&context, &at).is_some() {
                it.stop_follow(&context, &at, cx);
                return Ok(());
            }
            let Some(what) = lands.zip(root) else { return Ok(()) };
            it.follow_commit(&context, &at, what, from, cx)
        });
        self.says = said.err();
        cx.notify();
    }

    pub(super) fn review(&self, source: Source, window: &mut Window, cx: &mut Cx<Self>) {
        let Some((opens, place)) = self.reviews.clone().zip(self.checkout()) else { return };
        let root = place.checkout.root.clone();
        window.defer(cx, move |window, cx| opens(root, source, window, cx));
    }
}
