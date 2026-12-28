//! The checkouts as they were at the agents' turns: when one is kept, and what the view at
//! the right (`overterm-checkpoints-view`) is shown of them.
//!
//! One is taken when an agent's turn ends, and before something is typed to it. Nobody waits
//! for it: git takes a while in a large checkout, on a thread of its own. What a checkpoint
//! is, where it lies and how it is put back is `overterm-checkpoints`'.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    App, AppContext as _, AsyncApp, AsyncWindowContext, Context, Entity, Task, WeakEntity, Window,
};
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_checkpoints::checkpoint::first_choice;
use overterm_checkpoints::restore::{Change, Question, Refused, What};
use overterm_checkpoints::{Checkpoint, Checkpoints, Reason, Since, Trouble};
use overterm_checkpoints_view::{Diff, Does, Read, Source, Why, changed};
use overterm_field::here;
use overterm_git::program::Git;
use overterm_git::status::ChangedFile;
use overterm_info::Logs;
use overterm_platform::process::Cancel;
use overterm_platform::{Folder, checkout_of, is_deleted};
use overterm_tasks::removing;
use overterm_terminal::Launch;
use overterm_usage::edits::{Checkout, Edits};
use overterm_usage::places::Places;
use overterm_usage::reasons::differing;
use overterm_window::{Moment, Workspace, ask, windows};

use crate::settings::Settings;
use crate::tasks::say_of;

/// Whether the person wants them. On, unless he says no.
const SETTING: &str = "agents.checkpoints";
/// The windows are there first.
const AFTER_THE_START: Duration = Duration::from_secs(10);
/// So many reasons of a file.
const REASONS: usize = 3;
/// So many files are named in a question.
const NAMED: usize = 12;

/// One for the app.
pub struct Records {
    /// None: there is no git.
    checkpoints: Option<Checkpoints>,
    git: Option<Git>,
    home: PathBuf,
    settings: Entity<Settings>,
    /// The agents' logs. Nothing of them is read before somebody looks.
    edits: Arc<Mutex<Edited>>,
    /// The folders whose checkouts are kept now, and what is to be taken after that.
    taking: HashMap<PathBuf, Option<(Reason, Agent)>>,
    /// Why the last one of a checkout wasn't taken, by its top.
    skipped: HashMap<PathBuf, String>,
    _forgets: Task<()>,
}

#[derive(Default)]
struct Edited {
    find: Option<Box<dyn FnOnce() -> Places + Send>>,
    edits: Option<Edits>,
}

/// Whoever waited for it doesn't any more.
struct Stops(Arc<AtomicBool>, Cancel);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        self.1.cancel();
    }
}

/// Off the interface's thread, and stopped with its task.
fn reads<R: Send + 'static>(
    cx: &App,
    read: impl FnOnce(&AtomicBool, &Cancel) -> R + Send + 'static,
) -> Task<R> {
    let (flag, cancel) = (Arc::new(AtomicBool::new(false)), Cancel::new());
    let stops = Stops(flag.clone(), cancel.clone());
    let read = cx.background_executor().spawn(async move { read(&flag, &cancel) });
    cx.spawn(async move |_| {
        let _stops = stops;
        read.await
    })
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

impl Records {
    pub fn new(launch: &Launch, settings: &Entity<Settings>, cx: &mut App) -> Entity<Self> {
        let (platform, processes) = (&launch.platform, &launch.processes);
        let environment = platform.environment();
        let home = platform.folders().path(Folder::Home).to_owned();
        let base = platform.folders().path(Folder::Support).join("Checkpoints");
        let checkpoints = Checkpoints::new(base, processes, &environment);
        let git = Git::new(processes, &environment);
        let find = {
            let home = home.clone();
            move || Places::find(&home, |name| environment.get(name).map(ToOwned::to_owned))
        };
        let edits = Edited { find: Some(Box::new(find)), edits: None };
        let kept = checkpoints.clone();
        cx.new(|cx| Self {
            checkpoints,
            git,
            home,
            settings: settings.clone(),
            edits: Arc::new(Mutex::new(edits)),
            taking: HashMap::new(),
            skipped: HashMap::new(),
            _forgets: cx.background_executor().spawn({
                let wait = cx.background_executor().timer(AFTER_THE_START);
                async move {
                    wait.await;
                    let Some(kept) = kept else { return };
                    if let Err(error) = kept.forget_deleted(is_deleted) {
                        eprintln!("overterm: old checkpoints stay: {error}");
                    }
                }
            }),
        })
    }

    fn is_on(&self, cx: &App) -> bool {
        self.settings.read(cx).value(SETTING).and_then(|it| it.as_bool()) != Some(false)
    }

    /// An agent that works in `folder` is at such a moment: its checkout is kept as it is.
    pub fn at(&mut self, moment: Moment, agent: Agent, folder: &Path, cx: &mut Context<Self>) {
        let Some(checkpoints) = self.checkpoints.clone().filter(|_| self.is_on(cx)) else { return };
        let reason = match moment {
            Moment::TurnEnded => Reason::TurnEnded,
            Moment::BeforePrompt => Reason::BeforePrompt,
        };
        if let Some(next) = self.taking.get_mut(folder) {
            // Both would have the same picture: a turn is counted.
            let counts = matches!(next, Some((Reason::TurnEnded, _)));
            if !counts || reason == Reason::TurnEnded {
                *next = Some((reason, agent));
            }
            return;
        }
        self.taking.insert(folder.to_owned(), None);
        let (folder, home) = (folder.to_owned(), self.home.clone());
        cx.spawn(async move |this, cx| {
            let mut next = Some((reason, agent));
            while let Some((reason, agent)) = next.take() {
                let (checkpoints, folder, home) =
                    (checkpoints.clone(), folder.clone(), home.clone());
                let at = folder.clone();
                let taken = cx.background_executor().spawn(async move {
                    let (agent, now) = (Some(agent.name()), Timestamp::now());
                    let taken = checkpoints.take(&folder, reason, agent, now, &Cancel::new());
                    (checkout_of(&folder, Some(&home)), taken)
                });
                let (top, taken) = taken.await;
                let waits = this.update(cx, |this, cx| {
                    match taken {
                        Ok(_) => drop(this.skipped.remove(&top)),
                        Err(Trouble::NoCheckout) => {}
                        Err(Trouble::Skipped(why)) => drop(this.skipped.insert(top, why)),
                        Err(error) => {
                            this.skipped.insert(top, format!("Not taken: {error}"));
                        }
                    }
                    changed(cx);
                    let waits = this.taking.get_mut(&at).and_then(Option::take);
                    if waits.is_none() {
                        this.taking.remove(&at);
                    }
                    waits
                });
                next = waits.ok().flatten();
            }
        })
        .detach();
    }

    /// Whether one is on its way.
    #[cfg(test)]
    pub fn is_taking(&self) -> bool {
        !self.taking.is_empty()
    }
}

/// The view's part of the app.
pub struct Shown(pub Entity<Records>);

impl Shown {
    fn checkpoints(&self, cx: &App) -> Option<Checkpoints> {
        self.0.read(cx).checkpoints.clone()
    }
}

const NO_GIT: &str = "There is no git on this app’s PATH.";

impl Source for Shown {
    fn read(&self, folder: PathBuf, picked: Option<String>, cx: &mut App) -> Task<Read> {
        let records = self.0.read(cx);
        let Some(checkpoints) = records.checkpoints.clone() else {
            return Task::ready(Read { note: Some(NO_GIT.into()), ..Read::default() });
        };
        let (is_on, home) = (records.is_on(cx), records.home.clone());
        let skipped = records.skipped.clone();
        reads(cx, move |_, cancel| {
            // First: while one is put back this waits for its end.
            let interrupted = checkpoints.interrupted(&folder, cancel).ok().flatten();
            let choose = |all: &[Checkpoint], now: &str| {
                let picked = picked.and_then(|id| all.iter().find(|it| it.id == id));
                picked.or_else(|| first_choice(all, Some(now))).cloned()
            };
            let since = match checkpoints.since(&folder, choose, cancel) {
                Ok(since) => since,
                Err(trouble) => {
                    let note = Some(first_large(&trouble.to_string()));
                    return Read { since: None, note, interrupted };
                }
            };
            let note = skipped.get(&checkout_of(&folder, Some(&home))).cloned();
            let none = || {
                let words = match is_on {
                    true => "No checkpoints yet: one is taken when an agent’s turn ends here.",
                    false => "Checkpoints are off: Settings ▸ Agents ▸ Checkpoints.",
                };
                words.to_owned()
            };
            let note = if since.is_none() { note.or_else(|| Some(none())) } else { note };
            Read { since: since.map(Arc::new), note, interrupted }
        })
    }

    fn why(&self, folder: PathBuf, since: Arc<Since>, cx: &mut App) -> Task<Why> {
        let records = self.0.read(cx);
        let (git, home, edits) = (records.git.clone(), records.home.clone(), records.edits.clone());
        let agents = agents(cx);
        reads(cx, move |stop, _| {
            let top = checkout_of(&folder, Some(&home));
            let within = real(&top);
            let mut unread: Vec<String> = agents
                .into_iter()
                .filter(|it| !Logs::reads(it.agent) && real(&it.folder).starts_with(&within))
                .map(|it| it.agent.name().to_owned())
                .collect();
            unread.sort();
            unread.dedup();
            let worktrees = git.and_then(|git| removing::worktrees(&git, &top).ok());
            let worktrees = worktrees.unwrap_or_default();
            let name = |path: &Path| path.to_string_lossy().into_owned();
            let worktrees: Vec<String> =
                worktrees.iter().map(|it| name(&removing::path_of(it))).collect();
            let mut edited = edits.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(find) = edited.find.take() {
                edited.edits = Some(Edits::new(find()));
            }
            let Some(edits) = edited.edits.as_mut() else { return Why::default() };
            let checkout = Checkout { folder: &name(&top), worktrees: &worktrees };
            let mut found = edits.made(checkout, since.one.at, stop).files;
            let all = since.files.iter().filter_map(|file| {
                let edits = found.remove(&file.path)?;
                let edits: Vec<_> = differing(&edits, REASONS).into_iter().cloned().collect();
                Some((file.path.clone(), edits))
            });
            Why { edits: all.collect(), unread }
        })
    }

    fn diff(
        &self,
        folder: PathBuf,
        since: Arc<Since>,
        file: ChangedFile,
        cx: &mut App,
    ) -> Task<Result<Diff, String>> {
        let Some(checkpoints) = self.checkpoints(cx) else {
            return Task::ready(Err(NO_GIT.into()));
        };
        reads(cx, move |_, cancel| {
            let said = checkpoints.diff(&folder, &since, &file, cancel);
            said.map(|it| Diff::new(&it)).map_err(|it| first_large(&it.to_string()))
        })
    }

    fn does(&self, what: Does, folder: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(checkpoints) = self.checkpoints(cx) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let done = match what {
                Does::Restore(to) => restores(checkpoints, folder, *to, cx).await,
                Does::LeaveInterrupted => {
                    let leave =
                        async move { checkpoints.leave_interrupted(&folder, &Cancel::new()) };
                    let left = cx.background_executor().spawn(leave).await;
                    left.map(|()| None).map_err(|it| it.to_string())
                }
            };
            let _ = cx.update(|_, cx| changed(cx));
            says(&this, done.unwrap_or_else(Some), cx);
        })
        .detach();
    }
}

fn says(this: &WeakEntity<Workspace>, words: Option<String>, cx: &mut AsyncWindowContext) {
    if let Some(words) = words {
        here::update(this, cx, |it, window, cx| say_of("Checkpoints", it, words, window, cx));
    }
}

fn first_large(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|it| it.to_uppercase().chain(letters).collect::<String>());
    first.unwrap_or_default()
}

struct Runs {
    agent: Agent,
    folder: PathBuf,
    is_working: bool,
}

/// The agents in every window's tabs.
fn agents(cx: &App) -> Vec<Runs> {
    let mut all = Vec::new();
    for window in windows(cx) {
        let Ok(it) = window.read(cx) else { continue };
        for tab in it.tabs().iter() {
            let agent = it.standing(tab.id).agent;
            if let (Some(agent), Some(folder)) = (agent, tab.directory.clone()) {
                all.push(Runs { agent, folder, is_working: tab.activity.is_working() });
            }
        }
    }
    all
}

/// The files with text in an editor that isn't on the disk, of every window.
fn unsaved(cx: &App) -> Vec<PathBuf> {
    let windows = windows(cx);
    let windows = windows.iter().filter_map(|it| it.read(cx).ok());
    let items = windows.flat_map(|it| it.items().map(|it| it.1));
    items.filter(|it| it.is_unsaved(cx)).map(|it| it.file(cx)).collect()
}

fn listed(files: &[Change]) -> String {
    let mut lines: Vec<String> =
        files.iter().take(NAMED).map(|it| format!("• {}: {}", it.name.shown(), it.what)).collect();
    if let Some(more) = files.len().checked_sub(NAMED).filter(|it| *it > 0) {
        lines.push(format!("and {more} more"));
    }
    lines.join("\n")
}

/// All that is said before the yes. What goes is said first, however many stay.
fn detail(question: &Question, working: &[&str]) -> String {
    let mut files = question.files.clone();
    files.sort_by_key(|it| match it.what {
        What::Removed => 0,
        What::WrittenBack => 1,
        What::BroughtBack => 2,
        What::Left(_) => 3,
    });
    let warning = Question::warning(working);
    let parts = [warning, Some(listed(&files)), Some(Question::NOTE.to_owned())];
    parts.into_iter().flatten().collect::<Vec<_>>().join("\n\n")
}

/// The checkout as it was, once the person has said yes to each file of it. What is said at
/// the end; as an error, why nothing was done.
async fn restores(
    checkpoints: Checkpoints,
    folder: PathBuf,
    to: Checkpoint,
    cx: &mut AsyncWindowContext,
) -> Result<Option<String>, String> {
    let read = {
        let (checkpoints, to) = (checkpoints.clone(), to.clone());
        async move { checkpoints.question(&folder, &to, &Cancel::new()) }
    };
    let read = cx.background_executor().spawn(read).await;
    let mut question = read.map_err(|it| first_large(&it.to_string()))?;
    let mut again = false;
    loop {
        if question.does_nothing() {
            return Ok(Some(match question.files.as_slice() {
                [] => format!("The checkout is as it was at “{}”.", to.title()),
                files => format!("There is nothing to put back:\n{}", listed(files)),
            }));
        }
        let working = working_in(&question.place.worktree, cx).await;
        let working: Vec<&str> = working.iter().map(String::as_str).collect();
        let mut detail = detail(&question, &working);
        if again {
            detail = format!("The checkout changed since you were asked.\n\n{detail}");
        }
        let answers = ["Restore".to_owned(), "Cancel".to_owned()];
        if ask(&question.title(), &detail, &answers, cx).await.is_none() {
            return Ok(None);
        }
        // The app's own way in: one window can't be read through another's.
        let app: &mut AsyncApp = cx;
        let unsaved = app.update(|cx| unsaved(cx));
        let (checkpoints, agreed) = (checkpoints.clone(), question);
        let restore = async move {
            let (not, now) = (BTreeSet::new(), Timestamp::now());
            checkpoints.restore(&agreed, &not, &unsaved, now, &Cancel::new())
        };
        match cx.background_executor().spawn(restore).await {
            Ok(done) => return Ok(Some(done.summary())),
            Err(Refused::Changed(now)) => (question, again) = (*now, true),
            Err(why) => return Err(why.to_string()),
        }
    }
}

/// The agents that are at work in a checkout, by their names.
async fn working_in(top: &Path, cx: &mut AsyncWindowContext) -> Vec<String> {
    let app: &mut AsyncApp = cx;
    let agents = app.update(|cx| agents(cx));
    let top = top.to_owned();
    let read = async move {
        let top = real(&top);
        let here = agents.iter().filter(|it| it.is_working && real(&it.folder).starts_with(&top));
        let mut names: Vec<String> = here.map(|it| it.agent.name().to_owned()).collect();
        names.sort();
        names.dedup();
        names
    };
    cx.background_executor().spawn(read).await
}

#[cfg(test)]
mod tests;
