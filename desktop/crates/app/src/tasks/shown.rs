//! What the board and the comparison are shown of, and what they ask for.
//!
//! A worktree goes only by `removing::remove`, with the losses that the person was shown,
//! and only while no tab is in it. Whatever is asked about is read before the question and
//! once more after it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AsyncApp, AsyncWindowContext, Context, Entity, Task, WeakEntity, Window};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::agent::Agent;
use overterm_activity::inside;
use overterm_activity::page::Census;
use overterm_activity::sampler::Sampler;
use overterm_activity::system;
use overterm_agents::start::Conversation;
use overterm_field::here;
use overterm_git::program::Git;
use overterm_info::Logs;
use overterm_layout::{Opening, TabId};
use overterm_platform::{Folder, is_deleted};
use overterm_tasks::archive::{self, Facts};
use overterm_tasks::board::Worktree;
use overterm_tasks::compare::{Changed, Cost};
use overterm_tasks::making::main_checkout;
use overterm_tasks::removing::{self, Losses, Removed};
use overterm_tasks::{Archived, Task as Begun, copy};
use overterm_tasks_view::{Does, Measured, Read, Source, changed};
use overterm_terminal::TerminalPane;
use overterm_window::{Question, Workspace, ask, go_to_tab, windows};

use super::{Ended, Files, asks, run, say_of};
use crate::editing::Editing;

/// How long what runs in a folder is looked for before the question.
const LOOKS: Duration = Duration::from_secs(3);

pub struct Shown(pub Editing);

/// An agent that runs in a tab: where, and which conversation it has.
type Runs = (PathBuf, Agent, Option<String>);

impl Shown {
    fn git(&self) -> Option<Git> {
        let launch = &self.0.launch;
        Git::new(&launch.processes, &launch.platform.environment())
    }

    /// The agents of every window's tabs, for their tasks.
    fn running(&self, cx: &App) -> Vec<Runs> {
        let agents = self.0.agents.read(cx);
        let mut all = Vec::new();
        for window in windows(cx) {
            let Ok(it) = window.read(cx) else { continue };
            for (tab, pane) in it.terminals() {
                let folder = it.tabs().get(tab).and_then(|it| it.directory.clone());
                let (Some(folder), Some(saved)) = (folder, agents.saved(pane)) else { continue };
                let agent = Agent::ALL.into_iter().find(|it| it.command() == saved.agent);
                all.extend(agent.map(|agent| (folder, agent, saved.session)));
            }
        }
        all
    }
}

fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_owned())
}

impl Source for Shown {
    fn read(&self, front: Option<PathBuf>, folders: Vec<PathBuf>, cx: &mut App) -> Task<Read> {
        let (git, began, running) = (self.git(), self.0.began.clone(), self.running(cx));
        cx.background_executor().spawn(async move {
            let real = folders.into_iter().map(|it| (it.clone(), self::real(&it)));
            let real: HashMap<PathBuf, PathBuf> = real.collect();
            let (tasks, note) = began.files(|Files { tasks, .. }| {
                let mut kept = tasks.forget_deleted(is_deleted);
                for (folder, agent, session) in &running {
                    let folder = real.get(folder).unwrap_or(folder);
                    let now = Timestamp::now();
                    kept = kept.and(tasks.note_agent(folder, *agent, session.as_deref(), now));
                }
                let error = kept.err().map(|it| format!("The tasks couldn’t be kept: {it}."));
                let error = error.or(began.reserved.forget_deleted().err());
                (tasks.all().to_vec(), error.or(tasks.note().map(str::to_owned)))
            });
            let repository = git.as_ref().zip(front);
            let repository = repository.and_then(|(git, it)| Some((git, main_checkout(git, &it)?)));
            let main = repository.as_ref().map(|(_, (path, branch))| Worktree {
                path: self::real(path),
                branch: branch.clone(),
                pull_request: None,
            });
            let worktrees = repository.and_then(|(git, it)| removing::worktrees(git, &it.0).ok());
            // The first is the repository's own checkout.
            let worktrees = worktrees.into_iter().flatten().skip(1);
            let worktrees = worktrees.filter(|it| !it.bare).map(|it| Worktree {
                path: removing::path_of(&it),
                branch: it.branch,
                pull_request: None,
            });
            // Git lists one that was deleted until it is told to forget it.
            let worktrees: Vec<_> = worktrees.filter(|it| !is_deleted(&it.path)).collect();
            let there = tasks.iter().filter(|it| !it.is_archived()).map(|it| &it.worktree);
            let there = there.chain(worktrees.iter().map(|it| &it.path));
            let away: HashSet<PathBuf> = there.filter(|it| !it.is_dir()).cloned().collect();
            Read { tasks, worktrees, main, away, real, note }
        })
    }

    fn measure(
        &self,
        tasks: Vec<Begun>,
        costs: bool,
        cx: &mut App,
    ) -> Task<HashMap<PathBuf, Measured>> {
        let (git, logs) = (self.git(), self.0.logs.clone());
        cx.background_executor().spawn(async move {
            let one = |task: Begun| {
                let changed =
                    git.as_ref().and_then(|git| Changed::read(git, &task.worktree, &task.base));
                let losses = git
                    .as_ref()
                    .and_then(|git| Losses::read(git, &task.repository, &task.worktree).ok());
                let cost = costs.then(|| {
                    let Some(agent) = task.agent else { return Cost::NotRead };
                    if !Logs::reads(agent) {
                        return Cost::NotRead;
                    }
                    let (session, now) = (task.session.as_deref(), Timestamp::now());
                    match logs.spent(agent, session, &task.worktree, now) {
                        None => Cost::NotFound,
                        Some(sum) => Cost::Read {
                            dollars: sum.estimate().dollars.map(|it| it.amount()),
                            tokens: sum.tokens().total(),
                            last: sum.last,
                        },
                    }
                });
                let uncommitted = losses.map(|it| it.files());
                (task.worktree, Measured { changed, cost, uncommitted })
            };
            tasks.into_iter().map(one).collect()
        })
    }

    fn does(
        &self,
        what: Does,
        _: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match what {
            Does::Open(worktree) => self.open(worktree, true, window, cx),
            Does::OpenNew(folder) => self.open(folder, false, window, cx),
            Does::Restore(task) => self.restore(*task, window, cx),
            Does::Archive(worktree) => self.archive(worktree, window, cx),
            Does::Remove(worktree) => self.remove(worktree, window, cx).detach(),
            Does::CloseTabs(worktree) => close_tabs(worktree, window, cx),
            Does::Forget(task) => self.notes(window, cx, move |tasks| tasks.forget(&task)),
            Does::Keep { worktree, title, detail } => {
                let (began, answers) = (self.0.began.clone(), ["Keep This One", "Cancel"]);
                cx.spawn_in(window, async move |this, cx| {
                    let answers = answers.map(str::to_owned);
                    if ask(&title, &detail, &answers, cx).await.is_none() {
                        return;
                    }
                    let keep = cx.background_executor().spawn(async move {
                        began.files(|it| it.tasks.keep(&worktree, Timestamp::now()))
                    });
                    tells(&this, keep.await.map_err(|it| not_kept(&it)), cx);
                })
                .detach();
            }
        }
    }
}

fn not_kept(error: &std::io::Error) -> String {
    format!("The task couldn’t be kept: {error}.")
}

/// Whoever shows the tasks reads them again; what went wrong is said.
fn tells(this: &WeakEntity<Workspace>, done: Result<(), String>, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|_, cx| changed(cx));
    if let Err(why) = done {
        here::update(this, cx, |it, window, cx| say_of("Tasks", it, why, window, cx));
    }
}

/// The tabs in a folder, of each window, and those that were closed a moment ago and still
/// run there. Its disk may take its time: it isn't asked on the interface's thread.
async fn tabs_in(folder: &Path, cx: &mut AsyncWindowContext) -> Vec<TabId> {
    // The app's own way in: through a window that one can't be read, and its tabs would be
    // missed.
    let app: &mut AsyncApp = cx;
    let all = app.update(|cx| {
        let mut all: Vec<(TabId, PathBuf)> = Vec::new();
        for window in windows(cx) {
            let Ok(it) = window.read(cx) else { continue };
            let closing = it.tabs().closing().iter().map(|it| &it.tab);
            let tabs = it.tabs().iter().chain(closing);
            all.extend(tabs.filter_map(|it| Some((it.id, it.directory.clone()?))));
        }
        all
    });
    let folder = folder.to_owned();
    let is_in = async move {
        let folder = real(&folder);
        let is_in = |it: &(TabId, PathBuf)| real(&it.1).starts_with(&folder);
        all.into_iter().filter(is_in).map(|it| it.0).collect()
    };
    cx.background_executor().spawn(is_in).await
}

fn close_tabs(worktree: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |this, cx| {
        let all = tabs_in(&worktree, cx).await;
        here::update(&this, cx, |it, window, cx| {
            let is_here = |id: &TabId| it.tabs().get(*id).is_some();
            let own: Vec<TabId> = all.iter().copied().filter(is_here).collect();
            match (own.is_empty(), all.first().copied()) {
                (false, _) => it.close_tabs(own, window, cx),
                // Another window's: gone to, so that the person sees what he closes.
                (true, Some(tab)) => cx.defer(move |cx| go_to_tab(tab, cx)),
                (true, None) => {}
            }
        });
    })
    .detach();
}

/// What runs in a folder without a tab of ours, for the question. Not for the interface's
/// thread.
fn runs_in(sampler: &Sampler, folder: &Path, is_isolated: bool) -> String {
    const NOT_KNOWN: &str = "\n\nWhat else runs in it couldn’t be read.";
    let Some(snapshot) = sampler.census(Duration::from_secs(1)) else {
        return NOT_KNOWN.to_owned();
    };
    let census = Census::new(snapshot, sampler.context(), Arc::default(), TimeZone::UTC, None);
    let names = [folder.to_owned(), real(folder)];
    let folders = names.iter().map(|it| it.to_string_lossy().into_owned()).collect();
    let wanted = inside::Wanted { folders, with_tabs: true, is_isolated };
    let found = inside::read(&system::here(), &census, &wanted, LOOKS);
    if found.inside.is_empty() {
        return if found.is_whole { String::new() } else { NOT_KNOWN.to_owned() };
    }
    let lines: Vec<String> = found.inside.iter().map(|it| format!("\n• {}", it.line())).collect();
    let more = if found.is_whole { "" } else { "\nThere may be more." };
    format!("\n\nThese go on, in a folder that is gone:{}{more}", lines.concat())
}

/// Why nothing is removed yet.
fn has_tabs(all: &[TabId]) -> Option<String> {
    match all.len() {
        0 => None,
        1 => Some(
            "A tab is open in it. Close it first: its shell would be left in a deleted folder."
                .into(),
        ),
        many => Some(format!(
            "{many} tabs are open in it. Close them first: their shells would be left in a \
             deleted folder."
        )),
    }
}

impl Shown {
    /// Changes the tasks' file, off the interface's thread.
    fn notes(
        &self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
        change: impl FnOnce(&mut overterm_tasks::Tasks) -> std::io::Result<()> + Send + 'static,
    ) {
        let began = self.0.began.clone();
        let noted =
            cx.background_executor().spawn(async move { began.files(|it| change(&mut it.tasks)) });
        cx.spawn_in(window, async move |this, cx| {
            tells(&this, noted.await.map_err(|it| not_kept(&it)), cx);
        })
        .detach();
    }

    /// The tab that is there, else a new one, its agent back in its conversation.
    /// `looks`: a tab that is in it already does.
    fn open(
        &self,
        worktree: PathBuf,
        looks: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let editing = self.0.clone();
        cx.spawn_in(window, async move |this, cx| {
            let all = if looks { tabs_in(&worktree, cx).await } else { Vec::new() };
            if let Some(tab) = all.last().copied() {
                let _ = cx.update(|_, cx| cx.defer(move |cx| go_to_tab(tab, cx)));
                return;
            }
            let (began, folder) = (editing.began.clone(), worktree.clone());
            let read = async move {
                folder.is_dir().then(|| began.files(|it| it.tasks.of(&folder).cloned()))
            };
            let Some(task) = cx.background_executor().spawn(read).await else {
                let why = "Its folder can’t be reached: its disk may not be connected.";
                return tells(&this, Err(why.to_owned()), cx);
            };
            here::update(&this, cx, |it, window, cx| {
                let branch = task.as_ref().map(|it| it.branch.as_str());
                let pane = opens(&worktree, branch, it, window, cx);
                if let (Some(pane), Some(task)) = (pane, &task) {
                    Self(editing).goes_on(task, &pane, cx);
                }
            });
        })
        .detach();
    }

    /// Isolated as it was begun, or, where that can't be, not without a question.
    fn goes_on(&self, task: &Begun, pane: &Entity<TerminalPane>, cx: &mut App) {
        let Some(agent) = task.agent else { return };
        let conversation = task.session.clone().map_or(Conversation::Last, Conversation::Named);
        let how = crate::agents::way_of(task.is_isolated, task.container.as_deref());
        self.0.agents.update(cx, |it, cx| it.start(pane, agent, conversation, how, cx));
    }

    /// Whether it is gone. Every way to remove one asks here.
    fn remove(
        &self,
        worktree: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Task<bool> {
        let (git, began) = (self.git(), self.0.began.clone());
        let sampler = self.0.panes.read(cx).readings().read(cx).sampler().clone();
        let is_isolated = self.0.launch.platform.is_isolated();
        let ends = Arc::new(self.0.agents.read(cx).ends_container(worktree.clone(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let mut is_gone = false;
            let gone = async {
                let git = git.ok_or("There is no git on this app’s PATH.")?;
                let tabs = tabs_in(&worktree, cx).await;
                has_tabs(&tabs).map_or(Ok(()), Err)?;
                let read = {
                    let (git, worktree) = (git.clone(), worktree.clone());
                    async move {
                        let (repository, _) = main_checkout(&git, &worktree)
                            .ok_or("Its folder can’t be reached, or isn’t a worktree any more.")?;
                        let losses = Losses::read(&git, &repository, &worktree)?;
                        Ok::<_, String>((losses, runs_in(&sampler, &worktree, is_isolated)))
                    }
                };
                let (mut losses, inside) = cx.background_executor().spawn(read).await?;
                loop {
                    let detail = format!("{}{inside}", losses.detail());
                    let answers = [losses.verb().to_owned(), "Cancel".to_owned()];
                    if ask(&losses.title(), &detail, &answers, cx).await.is_none() {
                        return Ok(());
                    }
                    // One may have been opened while the question stood.
                    let tabs = tabs_in(&worktree, cx).await;
                    has_tabs(&tabs).map_or(Ok(()), Err)?;
                    let (git, agreed) = (git.clone(), losses);
                    let ends = ends.clone();
                    let removed = async move {
                        ends.stops()?;
                        removing::remove(&git, &agreed)
                    };
                    match cx.background_executor().spawn(removed).await? {
                        Removed::Gone => {
                            is_gone = true;
                            break;
                        }
                        // There is more to lose by now: that is asked about too.
                        Removed::Another(now) => losses = *now,
                    }
                }
                let forget = async move {
                    let released = began.reserved.release(&worktree);
                    let forgotten =
                        began.files(|Files { tasks, .. }| match tasks.of(&worktree).cloned() {
                            Some(task) => tasks.forget(&task),
                            None => Ok(()),
                        });
                    let removed = ends.removes();
                    forgotten.map_err(|it| not_kept(&it)).and(released).and(removed)
                };
                cx.background_executor().spawn(forget).await
            };
            let gone = gone.await;
            tells(&this, gone, cx);
            is_gone
        })
    }

    fn archive(&self, worktree: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
        let (git, began) = (self.git(), self.0.began.clone());
        let ends = self.0.agents.read(cx).ends_container(worktree.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let archived = async {
                let git = git.ok_or("There is no git on this app’s PATH.")?;
                let tabs = tabs_in(&worktree, cx).await;
                has_tabs(&tabs).map_or(Ok(()), Err)?;
                let read = {
                    let (git, began, worktree) = (git.clone(), began.clone(), worktree.clone());
                    async move {
                        let kept = began.files(|Files { tasks, setups, .. }| {
                            let task = tasks.of(&worktree).cloned()?;
                            let command = setups.of(&task.repository).archive;
                            Some((task, command))
                        });
                        let (task, command) = kept.ok_or("It isn’t a task any more.")?;
                        let losses = Losses::read(&git, &task.repository, &worktree)?;
                        Ok::<_, String>((task, command, losses))
                    }
                };
                let (task, command, losses) = cx.background_executor().spawn(read).await?;
                let files = losses.files();
                let facts = Facts {
                    name: task.title().to_owned(),
                    branch: losses.branch.clone(),
                    ..Facts::default()
                };
                if let Some(why) = facts.refusal(true) {
                    return Err(why);
                }
                let commits = Facts { uncommitted: files, ..facts.clone() }.commit_box();
                let mut detail = facts.detail();
                if let Some(commits) = &commits {
                    detail += &format!("\n\n{commits}: nothing of them is lost.");
                }
                if !command.is_empty() {
                    detail +=
                        &format!("\n\nThe repository’s own command isn’t run here yet: {command}");
                }
                detail += "\n\nWhat git ignores there goes.";
                let does = if commits.is_some() { "Commit and Archive" } else { "Archive" };
                let answers = [does.to_owned(), "Cancel".to_owned()];
                if ask(&facts.title(), &detail, &answers, cx).await.is_none() {
                    return Ok(());
                }
                let tabs = tabs_in(&worktree, cx).await;
                has_tabs(&tabs).map_or(Ok(()), Err)?;
                let does = async move {
                    ends.stops()?;
                    puts_away(&git, &began, &task, commits.is_some())?;
                    ends.removes()
                };
                cx.background_executor().spawn(does).await
            };
            let archived = archived.await;
            tells(&this, archived, cx);
        })
        .detach();
    }

    fn restore(&self, task: Begun, window: &mut Window, cx: &mut Context<Workspace>) {
        let (git, began, editing) = (self.git(), self.0.began.clone(), self.0.clone());
        let sampler = self.0.panes.read(cx).readings().read(cx).sampler().clone();
        let made = cx.background_executor().spawn(async move {
            let git = git.ok_or("There is no git on this app’s PATH.")?;
            let worktree = archive::restore(&git, &task)?;
            let noted = began.files(|Files { tasks, setups, .. }| {
                let noted = tasks.restore(&task, &worktree, Timestamp::now());
                noted.map(|()| setups.of(&task.repository))
            });
            // The worktree is there whatever the file says of it.
            let (setup, note) = match noted {
                Ok(setup) => (setup, None),
                Err(why) => (overterm_tasks::setup::Setup::default(), Some(not_kept(&why))),
            };
            let copied = copy::copy(&setup.copy, &task.repository, &worktree).skipped.into_iter();
            let copied = copied.map(|(path, why)| format!("{path} wasn’t copied: {why}."));
            // Before its first pane. They may be others than it had.
            let (repository, ports) = (&task.repository, &setup.ports);
            let unported =
                began.reserved.reserve(&worktree, repository, &task.branch, ports, &sampler);
            let words: Vec<String> = note.into_iter().chain(copied).chain(unported).collect();
            let mut task = task;
            (task.worktree, task.archived) = (worktree, None);
            Ok::<_, String>((task, setup.command, words))
        });
        cx.spawn_in(window, async move |this, cx| {
            let (task, command, words) = match made.await {
                Ok(made) => made,
                Err(why) => return tells(&this, Err(why), cx),
            };
            let noted = if words.is_empty() { Ok(()) } else { Err(words.join("\n")) };
            tells(&this, noted, cx);
            let opened = here::update(&this, cx, |it, window, cx| {
                opens(&task.worktree, Some(&task.branch), it, window, cx)
            });
            let Some(pane) = opened.flatten() else { return };
            let _ = cx.update(|_, cx| {
                // The app's: the tab may be another window's before the end of it.
                cx.spawn(async move |cx| {
                    takes_up(&editing, &task, &command, &pane.downgrade(), cx).await
                })
                .detach();
            });
        })
        .detach();
    }
}

impl overterm_disk_page::Hands for Shown {
    fn type_in_new_tab(
        &self,
        line: String,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let home = self.0.launch.platform.folders().path(Folder::Home).to_owned();
        crate::host::type_in(workspace, home, line, false, window, cx);
    }

    fn clean_docker(&self, _: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        window.dispatch_action(Box::new(overterm_window::AskPanel("docker.cleanUp")), cx);
    }

    fn remove_worktree(
        &self,
        worktree: PathBuf,
        _: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Task<bool> {
        self.remove(worktree, window, cx)
    }
}

/// First its work is on its branch, then it is noted, then its folder goes. Where the last
/// step fails the note is taken back.
fn puts_away(git: &Git, began: &super::Began, task: &Begun, commits: bool) -> Result<(), String> {
    let (repository, worktree) = (&*task.repository, &*task.worktree);
    let message = archive::message(Some(task));
    let (head, is_committed) = archive::commit(git, repository, worktree, commits, &message)?;
    let archived = Archived { at: Timestamp::now(), head: Some(head), is_committed };
    let noted = began.files(|it| it.tasks.archive(worktree, archived.clone(), archived.at));
    noted.map_err(|it| not_kept(&it))?;
    archive::clear(git, repository, worktree).map_err(|why| {
        let back = began.files(|Files { tasks, .. }| {
            let is_it = |it: &&Begun| it.archived.as_ref().is_some_and(|it| it.at == archived.at);
            match tasks.all().iter().find(is_it).cloned() {
                Some(it) => tasks.restore(&it, worktree, Timestamp::now()),
                None => Ok(()),
            }
        });
        let committed = if is_committed { " Its changes are committed to its branch." } else { "" };
        let back = back.err().map(|it| format!(" {}", not_kept(&it))).unwrap_or_default();
        format!("{why}{committed}{back}")
    })?;
    began.reserved.release(worktree)
}

/// A tab in that folder, with its shell.
pub fn opens(
    worktree: &Path,
    branch: Option<&str>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Entity<TerminalPane>> {
    let after = workspace.tabs().selected_id();
    let tab = workspace.open_terminal(Some(worktree.to_owned()), Opening::Here, after, window, cx);
    if let Some(branch) = branch {
        workspace.name_tab(tab, branch, window, cx);
    }
    workspace.terminals().find(|it| it.0 == tab).map(|it| it.1.clone())
}

/// A restored task's setup, and its agent if the person says so. None: the pane is gone, or
/// nothing more is to be done in it.
async fn takes_up(
    editing: &Editing,
    task: &Begun,
    command: &str,
    pane: &WeakEntity<TerminalPane>,
    cx: &mut AsyncApp,
) -> Option<()> {
    let ended = if command.is_empty() { Ended::Well } else { run(pane, command, cx).await? };
    let agent = task.agent?;
    let words = ended.words(command).unwrap_or_else(|| {
        format!("Its worktree is there again, on {}. It goes on in its conversation.", task.branch)
    });
    let question = Question {
        title: format!("Resume {}?", agent.product()).into(),
        words: words.into(),
        answers: vec![format!("Resume {}", agent.name()).into(), "Shell Only".into()],
    };
    if asks(pane, &question, cx).await? != Some(0) {
        return None;
    }
    let pane = pane.upgrade()?;
    cx.update(|cx| Shown(editing.clone()).goes_on(task, &pane, cx));
    Some(())
}
