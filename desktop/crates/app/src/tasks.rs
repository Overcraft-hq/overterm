//! New Task, tied to the app: the sheet over the window (`overterm-tasks-view`), and once
//! the worktree is there its tab, the setup's command typed in it, the agent started behind
//! that, and what the agent is to do sent to it.
//!
//! One step waits for the one before. The command goes to the shell's prompt and to nothing
//! else; the agent is started by [`Agents::start`], as every other is, and only once the
//! command has ended well or the person says so; the words go to the agent alone, never to
//! a question of its or to a shell. Where a step can't be done the window asks or says so,
//! and what there is by then stays.

mod ports;
mod shown;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::select;
use ghostty_vt::{CommandMark, CommandStep, Event};
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, Task as Doing, WeakEntity, Window};
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_agent_container::offer::is_mac_project;
use overterm_agent_tools::task::{Ended as SheetEnded, Ends, Opening as Proposal};
use overterm_agents::screen::Screen;
use overterm_disk::git::Program;
use overterm_field::here;
use overterm_git::program::Git;
use overterm_kubernetes::{Clusters, TaskContexts};
use overterm_layout::{Opening, TabId};
use overterm_platform::{Folder, Platform};
use overterm_saved_layouts::SavedLayout;
use overterm_settings::value::Value;
use overterm_tasks::compare::stem;
use overterm_tasks::fields::Location;
use overterm_tasks::making::{Made, main_checkout};
use overterm_tasks::presets::{Preset, Presets};
use overterm_tasks::proposal::{self, Proposed};
use overterm_tasks::setup::{Setup, Setups};
use overterm_tasks::words::{EVERY, Look, Step, Waits, typed};
use overterm_tasks::{Proposer, Task, Tasks};
use overterm_tasks_view::{
    Contexts, Fill, NewTask, Offer, Request, TaskEvent, changed, show_comparison,
};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_terraform_view::{Preparing, Terraform};
use overterm_window::{Answered, Corner, Front, Node, Question, Row, RowKind, Workspace, windows};

use crate::agents::{Agents, way_of};
use crate::editing::Editing;
use crate::host::types;
use crate::layouts;
use crate::pinned::pins;

pub use ports::Reserved;
pub use shown::{Shown, opens};

/// So long do the setup and the agent wait for Terraform's providers. An init goes on behind
/// them.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

/// What New Task keeps: the tasks it began, and what each repository's new worktrees begin
/// with. Read once somebody asks for it. Its functions block.
#[derive(Clone)]
pub struct Began {
    platform: Platform,
    files: Arc<OnceLock<Mutex<Files>>>,
    pub reserved: Reserved,
}

struct Files {
    tasks: Tasks,
    setups: Setups,
    presets: Presets,
}

impl Began {
    pub fn new(platform: &Platform) -> Self {
        let reserved = Reserved::open(platform);
        Self { platform: platform.clone(), files: Arc::default(), reserved }
    }

    /// The worktrees of the tasks whose agents are held, and how.
    pub fn isolated(&self) -> Vec<(PathBuf, String)> {
        self.files(|it| {
            let all = it.tasks.all().iter().filter(|it| !it.is_archived());
            let how = |it: &Task| way_of(it.is_isolated, it.container.as_deref());
            all.filter_map(|it| Some((it.worktree.clone(), how(it)?))).collect()
        })
    }

    fn files<R>(&self, with: impl FnOnce(&mut Files) -> R) -> R {
        let open = || {
            let folder = self.platform.folders().path(Folder::Support);
            Mutex::new(Files {
                tasks: Tasks::open(folder.join("tasks.json")),
                setups: Setups::open(folder.join("task-setups.json")),
                presets: Presets::open(folder.join("task-presets.json")),
            })
        };
        let mut files = self.files.get_or_init(open).lock().unwrap_or_else(PoisonError::into_inner);
        with(&mut files)
    }

    /// The task whose worktree a folder is in.
    pub fn around(&self, folder: &Path) -> Option<Task> {
        self.files(|it| it.tasks.around(folder).cloned())
    }

    /// How many tasks that an agent proposed from this pane or checkout are open.
    pub fn proposed(&self, pane: &str, checkout: &Path) -> usize {
        self.files(|it| it.tasks.proposed(pane, checkout, Path::is_dir))
    }

    /// Changes a repository's presets. Those there are then, or why it isn't written.
    fn presets(
        &self,
        repository: &Path,
        change: impl FnOnce(&mut Presets) -> std::io::Result<()>,
    ) -> Result<Vec<Preset>, String> {
        let said = |error: std::io::Error| format!("The presets couldn’t be kept: {error}.");
        self.platform.folders().make(Folder::Support).map_err(said)?;
        self.files(|it| {
            change(&mut it.presets).map_err(said)?;
            Ok(it.presets.of(repository))
        })
    }

    /// The task, and its repository's setup for the next one. Why one isn't written.
    fn note(&self, task: Task, request: &Request) -> Option<String> {
        let said = |what: &str, error: std::io::Error| format!("{what} couldn’t be kept: {error}.");
        if let Err(error) = self.platform.folders().make(Folder::Support) {
            return Some(said("The task", error));
        }
        self.files(|Files { tasks, setups, .. }| {
            let before = setups.of(&request.repository);
            // One that came with a preset is the preset's, but for the ports: no preset has
            // them.
            let setup = match request.preset {
                Some(_) => Setup { ports: request.setup.ports.clone(), ..before.clone() },
                None => request.setup.clone(),
            };
            let kept =
                if setup == before { Ok(()) } else { setups.set(&request.repository, &setup) };
            let began = tasks.begin(task).map_err(|it| said("The task", it));
            began.and(kept.map_err(|it| said("The setup", it))).err()
        })
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<Task> {
        self.files(|it| it.tasks.all().to_vec())
    }
}

/// A row for each preset of the repository in front, which opens the sheet with it.
pub fn preset_rows(editing: &Editing, front: &Front, cx: &mut App) -> Option<Doing<Vec<Row>>> {
    let (launch, began) = (editing.launch.clone(), editing.began.clone());
    let folder = front.directory.clone()?;
    let read = cx.background_executor().spawn(async move {
        let git = Git::new(&launch.processes, &launch.platform.environment())?;
        let (repository, _) = main_checkout(&git, &folder)?;
        Some(began.files(|it| it.presets.of(&repository)))
    });
    let editing = editing.clone();
    Some(cx.spawn(async move |_| {
        let row = |preset: Preset| {
            let (editing, name) = (editing.clone(), preset.name.clone());
            let asks = move |window: &mut Window, cx: &mut App| {
                let Some(workspace) = window.root::<Workspace>().flatten() else { return };
                let name = Some(name.clone());
                workspace.update(cx, |it, cx| ask(&editing, it, name, window, cx));
            };
            let (id, title) = (format!("preset:{}", preset.name), &preset.name);
            Row::new(RowKind::Preset, id, format!("New Task: {title}"), asks)
                .detail(preset.summary())
        };
        read.await.into_iter().flatten().map(row).collect()
    }))
}

/// The sheet, for the repository of the tab in front, with one of its presets where that is
/// asked for.
pub fn ask(
    editing: &Editing,
    workspace: &Workspace,
    preset: Option<String>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    ask_filled(editing, workspace, preset, None, window, cx);
}

/// What the sheet begins with.
#[derive(Default)]
struct Filled {
    preset: Option<String>,
    fill: Option<Fill>,
    /// What an agent proposed, and who hears how the sheet ended.
    proposal: Option<(Proposed, Proposer, Ends)>,
}

/// Agents' proposals open New Task from here on.
pub fn takes_proposals(editing: &Editing, cx: &mut App) {
    let own = editing.clone();
    let opens: crate::agents::Opens = Rc::new(move |opening, workspace, window, cx| {
        propose(&own, opening, workspace, window, cx)
    });
    editing.agents.update(cx, |it, _| it.opens_tasks_with(opens));
}

const TAKEN: &str =
    "Another sheet is open in your pane’s window: nothing was opened. Ask again once it is closed.";
const CHANGED: &str =
    "Your repository changed while the card waited: nothing was opened. Ask again.";

/// The sheet as an agent proposed it, for the repository that the card named and no other.
fn propose(
    editing: &Editing,
    opening: Proposal,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if workspace.has_sheet() {
        return opening.refuse(TAKEN);
    }
    let read = offer(editing, opening.place.checkout.clone(), cx);
    let editing = editing.clone();
    cx.spawn_in(window, async move |this, cx| {
        let read = read.await;
        // With the window gone it is dropped, and the call hears that it is over.
        here::update(&this, cx, |workspace, window, cx| match read {
            _ if workspace.has_sheet() => opening.refuse(TAKEN),
            Err(why) => opening.refuse(why),
            Ok((offer, _)) if offer.repository != opening.place.repository => {
                opening.refuse(CHANGED);
            }
            Ok((offer, note)) => {
                if let Some(note) = note {
                    say(workspace, note, window, cx);
                }
                let (pane, proposed, place, ends) = opening.into_parts();
                let agent = proposed.by.clone();
                let proposer = Proposer { agent, pane, checkout: place.checkout };
                let proposal = Some((proposed, proposer, ends));
                let filled = Filled { proposal, ..Filled::default() };
                show(workspace, &editing, offer, filled, window, cx);
            }
        });
    })
    .detach();
}

/// What the agent that proposed it hears of what the person made of it.
fn told_of(all: &[(Made, Request)]) -> SheetEnded {
    let changed = all.iter().find_map(|it| it.1.origin.as_ref());
    SheetEnded::Created(proposal::Made {
        tasks: all.iter().map(|it| (it.0.branch.clone(), it.0.worktree.clone())).collect(),
        changed: changed.map(|it| it.changed.clone()).unwrap_or_default(),
        has_agent: all.iter().any(|it| it.1.agent.is_some()),
    })
}

/// The same, its fields filled: a pull request's branch.
pub fn ask_filled(
    editing: &Editing,
    workspace: &Workspace,
    preset: Option<String>,
    fill: Option<Fill>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let folder = workspace.directory().map(Path::to_owned);
    let folder =
        folder.unwrap_or_else(|| editing.launch.platform.folders().path(Folder::Home).to_owned());
    let read = offer(editing, folder, cx);
    let editing = editing.clone();
    cx.spawn_in(window, async move |this, cx| {
        let read = read.await;
        here::update(&this, cx, |workspace, window, cx| match read {
            _ if workspace.has_sheet() => {}
            Err(why) => say(workspace, why, window, cx),
            Ok((offer, note)) => {
                if let Some(note) = note {
                    say(workspace, note, window, cx);
                }
                let filled = Filled { preset, fill, proposal: None };
                show(workspace, &editing, offer, filled, window, cx);
            }
        });
    })
    .detach();
}

/// What the sheet has to offer for the repository that a folder is in, and what is to be
/// said of it; or why there is none.
fn offer(
    editing: &Editing,
    folder: PathBuf,
    cx: &App,
) -> Doing<Result<(Offer, Option<String>), String>> {
    let settings = editing.settings.read(cx);
    let word = |key: &str| settings.value(key).as_ref().and_then(Value::as_str).map(str::to_owned);
    let agent = word("agents.newTaskAgent").unwrap_or_default();
    let location = Location::named(&word("agents.worktreeLocation").unwrap_or_default());
    let clones = settings.value("agents.cloneDependencies").and_then(|it| it.as_bool());
    let agents = editing.agents.read(cx).isolations(cx);
    let containers = editing.agents.read(cx).containers_for_tasks(cx);
    let layouts = layouts::file(editing);
    let (launch, began) = (editing.launch.clone(), editing.began.clone());
    let sampler = editing.panes.read(cx).readings().read(cx).sampler().clone();
    cx.background_executor().spawn(async move {
        let environment = launch.platform.environment();
        let git = Git::new(&launch.processes, &environment);
        let git = git.ok_or_else(|| "There is no git on this app’s PATH.".to_owned())?;
        let (repository, branch) = main_checkout(&git, &folder).ok_or_else(|| {
            "Open a tab inside a git repository first; the task’s worktree is created from it."
                .to_owned()
        })?;
        let (setup, presets, note) = began.files(|Files { tasks, setups, presets }| {
            let note = setups.note().or(presets.note()).or(tasks.note()).map(str::to_owned);
            (setups.of(&repository), presets.of(&repository), note)
        });
        let note = note.or_else(|| began.reserved.note());
        let reserves = move |made: &Made, request: &Request| {
            let ports = &request.setup.ports;
            let (worktree, repository) = (&made.worktree, &request.repository);
            began.reserved.reserve(worktree, repository, &made.branch, ports, &sampler)
        };
        let containers = containers(is_mac_project(&repository));
        let offer = Offer {
            containers,
            layouts: overterm_saved_layouts::load(&layouts)
                .into_iter()
                .map(|it| (it.name.clone(), it.summary()))
                .collect(),
            base: branch.unwrap_or_else(|| "HEAD".into()),
            repository,
            location,
            setup,
            presets,
            clones: clones != Some(false),
            agents: agents(),
            reserves: Arc::new(reserves),
            agent: Agent::ALL.into_iter().find(|it| it.command() == agent),
            git,
            disk: Program::new(&launch.processes, &environment),
        };
        Ok::<_, String>((offer, note))
    })
}

fn show(
    workspace: &mut Workspace,
    editing: &Editing,
    offer: Offer,
    filled: Filled,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Filled { preset, fill, proposal } = filled;
    let theme = *workspace.theme();
    let repository = offer.repository.file_name().unwrap_or_default().to_string_lossy();
    // As a branch's note is named by it (`Checkouts`).
    let repository = repository.strip_suffix(".git").unwrap_or(&repository).to_owned();
    let notes = editing.notes.clone();
    let briefs =
        Rc::new(move |branch: &str, cx: &App| notes.read(cx).brief(&repository, branch, cx));
    let sheet = cx.new(|cx| NewTask::new(offer, theme, cx));
    sheet.update(cx, |it, cx| it.set_briefs(briefs, cx));
    if preset.is_some() {
        sheet.update(cx, |it, cx| it.pick(preset.as_deref(), cx));
    }
    if let Some(fill) = &fill {
        sheet.update(cx, |it, cx| it.fill(fill, cx));
    }
    // Dropped with what listens to the sheet: one that went any other way was given up.
    let mut ends = proposal.map(|(proposed, proposer, ends)| {
        sheet.update(cx, |it, cx| it.propose(proposed, proposer, cx));
        ends
    });
    for agent in Agent::ALL {
        let Some(missing) = editing.agents.update(cx, |it, cx| it.is_missing(agent, cx)) else {
            continue;
        };
        let sheet = sheet.downgrade();
        cx.spawn(async move |_, cx| {
            if missing.await {
                let _ = sheet.update(cx, |it, cx| it.set_missing(agent, cx));
            }
        })
        .detach();
    }
    let repository = sheet.read(cx).repository().to_owned();
    let contexts = editing.clusters.update(cx, |it, cx| it.for_tasks(&repository, cx));
    let read = sheet.downgrade();
    cx.spawn(async move |_, cx| {
        let Some(TaskContexts { choices, suggested, note }) = contexts.await else { return };
        let contexts = Contexts { choices, suggested, note };
        let _ = read.update(cx, |it, cx| it.set_contexts(contexts, cx));
    })
    .detach();
    let editing = editing.clone();
    let hears =
        here::subscribe(&sheet, window, cx, move |it, sheet, event, window, cx| match event {
            TaskEvent::Keeps(preset) => {
                let (preset, name) = (preset.clone(), preset.name.clone());
                changes(&editing, sheet, Some(name), cx, move |all, repository| {
                    all.save(repository, &preset)
                });
            }
            TaskEvent::Forgets(name) => {
                let name = name.clone();
                changes(&editing, sheet, None, cx, move |all, repository| {
                    all.remove(repository, &name)
                });
            }
            TaskEvent::Closed => {
                drop(ends.take());
                it.hide_sheet(window, cx);
            }
            TaskEvent::Builds => editing.agents.read(cx).images(cx).builds(window, cx),
            TaskEvent::Said(field, said) => it.field_said(field, said, cx),
            TaskEvent::Made(made) => {
                it.hide_sheet(window, cx);
                let (made, request) = (**made).clone();
                if let Some(ends) = ends.take() {
                    ends.say(told_of(&[(made.clone(), request.clone())]));
                }
                begin(it, &editing, made, request, window, cx);
            }
            TaskEvent::Tried(all, why) => {
                it.hide_sheet(window, cx);
                if let Some(ends) = ends.take() {
                    ends.say(told_of(all));
                }
                let like = it.front_terminal().cloned();
                let name = all.first().and_then(|(made, request)| {
                    Some((
                        stem(&made.branch, request.agent).to_owned(),
                        request.comparison.clone()?,
                    ))
                });
                let begun = all
                    .iter()
                    .cloned()
                    .map(|(made, request)| begin(it, &editing, made, request, window, cx));
                let tabs: Vec<TabId> = begun.collect();
                // Only one of them is in front, and all begin.
                let opened = it.terminals().filter(|it| tabs.contains(&it.0));
                for pane in opened.map(|it| it.1.clone()).collect::<Vec<_>>() {
                    let like = like.clone();
                    pane.update(cx, |it, cx| {
                        it.starts_unseen(like.as_ref().map(|it| it.read(cx)));
                    });
                }
                if let Some((name, comparison)) = name {
                    it.group_as(&tabs, &name, window, cx);
                    show_comparison(comparison, it, window, cx);
                }
                if let Some(why) = why {
                    say(it, why.clone(), window, cx);
                }
            }
        });
    // It ends with the sheet.
    hears.detach();
    let first = gpui::Focusable::focus_handle(sheet.read(cx), cx);
    let read = sheet.downgrade();
    workspace.show_sheet(sheet, first, window, cx);
    workspace.describe_sheet(move |cx| {
        let Some(filled) = read.upgrade().map(|it| it.read(cx).filled(cx)) else {
            return Vec::new();
        };
        let field = |id: &str, text: &str| Node::new("field").id(id).text(text);
        vec![
            field("task.branch", &filled.branch),
            field("task.base", filled.base.as_deref().unwrap_or_default()),
            field("task.text", &filled.text),
        ]
    });
}

/// Changes the presets of the sheet's repository, off the interface's thread, and tells the
/// sheet.
fn changes(
    editing: &Editing,
    sheet: &Entity<NewTask>,
    picked: Option<String>,
    cx: &mut Context<Workspace>,
    change: impl FnOnce(&mut Presets, &Path) -> std::io::Result<()> + Send + 'static,
) {
    let (began, repository) = (editing.began.clone(), sheet.read(cx).repository().to_owned());
    let changed = cx
        .background_executor()
        .spawn(async move { began.presets(&repository, |all| change(all, &repository)) });
    let sheet = sheet.downgrade();
    cx.spawn(async move |_, cx| {
        let changed = changed.await;
        let _ = sheet.update(cx, |it, cx| it.kept(changed, picked, cx));
    })
    .detach();
}

/// The worktree is there: its tab, and all that comes in it.
fn begin(
    workspace: &mut Workspace,
    editing: &Editing,
    made: Made,
    request: Request,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> TabId {
    let after = workspace.tabs().selected_id();
    let folder = Some(made.worktree.clone());
    let tab = workspace.open_terminal(folder, Opening::Here, after, window, cx);
    workspace.name_tab(tab, &made.branch, window, cx);
    cx.defer(|cx| crate::learning::note(overterm_onboarding::start_state::Event::TaskCreated, cx));
    let terminal = workspace.terminals().find(|it| it.0 == tab).map(|it| it.1.clone());
    // Before anything runs there: its agent is never given what would propose another.
    if let Some(pane) = terminal.as_ref().filter(|_| request.origin.is_some()) {
        editing.agents.update(cx, |it, cx| it.marks_proposed(pane, cx));
    }
    let terminal = terminal.map(|it| it.downgrade());
    let mut task = Task::new(&made.worktree, &request.repository, &made.branch, Timestamp::now());
    (task.base, task.text, task.agent) =
        (request.base.clone(), request.text.clone(), request.agent);
    (task.is_isolated, task.comparison) = (request.is_isolated, request.comparison.clone());
    task.container.clone_from(&request.container);
    task.proposer = request.origin.as_ref().map(|it| it.proposer.clone());
    let (began, noted) = (editing.began.clone(), request.clone());
    let kept = cx.background_executor().spawn(async move { began.note(task, &noted) });
    let layout = request.layout.clone().map(|name| (name, layouts::file(editing)));
    let layout = cx.background_executor().spawn(async move {
        let (name, file) = layout?;
        let found = overterm_saved_layouts::load(&file).into_iter().find(|it| it.name == name);
        Some(
            found.ok_or_else(|| format!("The layout “{name}” is no longer saved: none is opened.")),
        )
    });
    let (has_layout, its_layout) = oneshot::channel();
    let (lacks, unported) = (made.lacks(), request.unported.clone());
    let is_wanted = editing.settings.read(cx).is_on("terraform.newWorktreeInit");
    let prepares = |it: &Terraform| it.prepare(made.worktree.clone(), request.repository.clone());
    let preparing = is_wanted.then(|| prepares(editing.terraform.read(cx)));
    let (over, is_over) = oneshot::channel::<()>();
    cx.spawn_in(window, async move |this, cx| {
        // What is said takes the place of what was: so all of it, each time.
        let (layout, gone) = match layout.await {
            Some(Ok(layout)) => (Some(layout), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        let _ = has_layout.send(layout);
        let words = lacks.into_iter().chain(unported).chain(gone).chain(kept.await);
        let words: Vec<String> = words.collect();
        let _ = cx.update(|_, cx| changed(cx));
        if !words.is_empty() {
            here::update(&this, cx, |it, window, cx| say(it, words.join("\n"), window, cx));
        }
        let Some(Preparing { begins, lacks }) = preparing else { return drop(over) };
        if let Ok(roots) = begins.await {
            let begins = format!(
                "Terraform gets the providers of {}. What comes next here waits for that, {} \
                 minutes at most.",
                named(&roots),
                PATIENCE.as_secs() / 60
            );
            let words = [&words[..], &[begins]].concat().join("\n");
            here::update(&this, cx, |it, window, cx| say(it, words, window, cx));
        }
        let lacks = lacks.await.unwrap_or_default();
        drop(over);
        if !lacks.is_empty() {
            let words = [words, lacks].concat().join("\n");
            here::update(&this, cx, |it, window, cx| say(it, words, window, cx));
        }
    })
    .detach();
    let Some(terminal) = terminal else { return tab };
    let editing = editing.clone();
    let anew = editing.agents.read(cx).is_anew(made.worktree.clone(), cx);
    // The app's: the tab may be another window's before the end of it.
    let app: &mut App = cx;
    app.spawn(async move |cx| {
        // The setup's command and the agent may go by it.
        let late = cx.background_executor().timer(PATIENCE);
        select(is_over, late).await;
        anew.await;
        let layout = its_layout.await.ok().flatten();
        goes_there(&editing.clusters, &terminal, &request, layout.as_ref(), cx).await?;
        goes_on(&editing, &terminal, &made, &request, layout.as_ref(), cx).await
    })
    .detach();
    tab
}

/// Its `kubectl` goes to the context that was chosen, before anything runs there. Where it
/// can't, nothing runs by itself: it would be on another cluster than the person said.
async fn goes_there(
    clusters: &Entity<Clusters>,
    terminal: &WeakEntity<TerminalPane>,
    request: &Request,
    layout: Option<&SavedLayout>,
    cx: &mut AsyncApp,
) -> Option<()> {
    let Some(context) = &request.context else { return Some(()) };
    let pinned = pins(clusters, terminal, context, &request.repository, cx).await?;
    let Err(why) = pinned else { return Some(()) };
    let question = Question {
        title: format!("This terminal doesn’t go to {context}.").into(),
        words: format!(
            "{why} {} wait: a kubectl of theirs would go to your current context.",
            match layout {
                Some(_) => "The setup, the agent and the layout",
                None => "The setup and the agent",
            }
        )
        .into(),
        answers: vec!["Go On All the Same".into(), "Not Now".into()],
    };
    (asks(terminal, &question, cx).await? == Some(0)).then_some(())
}

/// So many are named.
fn named(roots: &[String]) -> String {
    const NAMED: usize = 3;
    let more = roots.len().saturating_sub(NAMED);
    let names = roots.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    if more == 0 { names } else { format!("{names} and {more} more") }
}

fn say(workspace: &mut Workspace, words: String, window: &mut Window, cx: &mut Context<Workspace>) {
    say_of("New Task", workspace, words, window, cx);
}

pub(crate) fn say_of(
    title: &'static str,
    workspace: &mut Workspace,
    words: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let corner = Corner { title: title.into(), words: words.into(), open: None };
    workspace.show_corner(corner, |_, _, _| (), window, cx);
}

/// None: the pane is gone, or nothing more is to be done in it.
async fn goes_on(
    editing: &Editing,
    terminal: &WeakEntity<TerminalPane>,
    made: &Made,
    request: &Request,
    layout: Option<&SavedLayout>,
    cx: &mut AsyncApp,
) -> Option<()> {
    let agents = &editing.agents;
    sets_up(agents, terminal, &made.worktree, request, layout, cx).await?;
    if let Some(agent) = request.agent {
        start(agents, terminal, agent, request, cx)?;
    }
    if let Some(layout) = layout {
        let place = (&*made.worktree, &*made.branch);
        let how = way_of(request.is_isolated, request.container.as_deref());
        layouts::open_beside(editing, layout, terminal, place, how, cx).await?;
    }
    let (agent, words) = (request.agent?, typed(&request.text)?);
    // They come to it as a person's would.
    let sent = request.origin.as_ref().map(|it| proposal::sent(words, &it.proposer.agent));
    let words = sent.as_deref().unwrap_or(words);
    let why = match request.container {
        // Nobody here sees when the agent in there waits for words, and not for a login.
        Some(_) => "It isn’t sent into a container by itself: paste it once the agent has \
                    started. The task is kept."
            .to_owned(),
        None => send(agents, terminal, words, cx).await?.of_a_task(),
    };
    let question = Question {
        title: format!("The task wasn’t sent to {}.", agent.product()).into(),
        words: why.into(),
        answers: vec!["Copy the Task".into(), "Dismiss".into()],
    };
    if asks(terminal, &question, cx).await? == Some(0) {
        let words = words.to_owned();
        in_its_window(terminal, cx, move |it, _, cx| it.copy(words, cx));
    }
    None
}

/// The setup's command, before anything else begins. None: the pane is gone, or what comes
/// next isn't to begin.
async fn sets_up(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    worktree: &Path,
    request: &Request,
    layout: Option<&SavedLayout>,
    cx: &mut AsyncApp,
) -> Option<()> {
    let command = &request.setup.command;
    if command.is_empty() {
        return Some(());
    }
    let line = match &request.container {
        // It is the repository's own program, and what it makes is for a Linux.
        Some(network) => {
            in_its_container(agents, terminal, (network, worktree), command, cx).await?
        }
        None => Ok(command.clone()),
    };
    let ended = match line {
        Ok(line) => run(terminal, &line, cx).await?,
        Err(why) => Ended::NotTyped(why),
    };
    let Some(why) = ended.words(command) else { return Some(()) };
    let layout = layout.map(|it| &it.name);
    let (title, words, answer) = match (request.agent, layout) {
        (Some(agent), layout) => (
            format!("{} isn’t started yet.", agent.product()),
            layout.map_or(why.clone(), |it| format!("{why}\nThe layout “{it}” waits too.")),
            format!("Start {}", agent.name()),
        ),
        (None, Some(layout)) => {
            (format!("The layout “{layout}” isn’t opened yet."), why, "Open It".to_owned())
        }
        (None, None) => {
            // Its shell shows how it ended; that nothing was typed it doesn't.
            if matches!(ended, Ended::NotTyped(_)) {
                let question = Question {
                    title: "The setup didn’t run.".into(),
                    words: why.into(),
                    answers: vec!["OK".into()],
                };
                asks(terminal, &question, cx).await;
            }
            return None;
        }
    };
    let question = Question {
        title: title.into(),
        words: words.into(),
        answers: vec![answer.into(), "Not Now".into()],
    };
    (asks(terminal, &question, cx).await? == Some(0)).then_some(())
}

/// The line that runs the setup in the task's container. None: the pane is gone.
async fn in_its_container(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    place: (&str, &Path),
    command: &str,
    cx: &mut AsyncApp,
) -> Option<Result<String, String>> {
    let shell = loop {
        let shell = terminal.read_with(cx, |it, _| it.root().and(it.program()).map(str::to_owned));
        match shell.ok()? {
            Some(shell) => break shell,
            None => cx.background_executor().timer(Duration::from_millis(50)).await,
        }
    };
    let pane = terminal.upgrade()?;
    let line = cx.update(|cx| {
        let (network, worktree) = (place.0, place.1.to_owned());
        agents.update(cx, |it, cx| {
            it.in_its_container(&pane, (network, worktree), &shell, command.to_owned(), cx)
        })
    });
    drop(pane);
    Some(line.await)
}

fn start(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    agent: Agent,
    request: &Request,
    cx: &mut AsyncApp,
) -> Option<()> {
    let pane = terminal.upgrade()?;
    cx.update(|cx| {
        let arguments = request.arguments.clone();
        agents.update(cx, |it, cx| {
            let how = way_of(request.is_isolated, request.container.as_deref());
            it.start_task(&pane, agent, arguments, how, cx);
        });
    });
    Some(())
}

/// How the setup's command ended.
enum Ended {
    Well,
    With(Option<i32>),
    /// The shell doesn't say when a command of its is over.
    Unknown,
    NotTyped(String),
}

impl Ended {
    /// None where the agent may start.
    fn words(&self, command: &str) -> Option<String> {
        Some(match self {
            Self::Well => return None,
            Self::With(Some(code)) => format!("The setup ended with {code}: {command}"),
            Self::With(None) => format!("The shell didn’t say how the setup ended: {command}"),
            Self::Unknown => {
                format!(
                    "This shell doesn’t say when the setup is done. Look at it first: {command}"
                )
            }
            Self::NotTyped(why) => format!("The setup wasn’t typed: {why}. It is: {command}"),
        })
    }
}

/// Types the command at the shell's prompt, and waits until it is over.
async fn run(
    terminal: &WeakEntity<TerminalPane>,
    command: &str,
    cx: &mut AsyncApp,
) -> Option<Ended> {
    let (tell, mut told) = mpsc::unbounded();
    let pane = terminal.upgrade()?;
    let _heard = cx.update(|cx| {
        cx.subscribe(&pane, move |_, event, _| {
            // Without how long it ran it is a prompt that nothing was run at.
            if let PaneEvent::Said(Event::Command(CommandMark {
                step: CommandStep::End { exit_code, ran: Some(_) },
                ..
            })) = event
            {
                let _ = tell.unbounded_send(*exit_code);
            }
        })
    });
    let says_how = pane.read_with(cx, |it, _| it.says_how_one_ends());
    drop(pane);
    match types(terminal, command, true, cx).await? {
        Err(why) => return Some(Ended::NotTyped(why)),
        Ok(marks) if !marks || !says_how => return Some(Ended::Unknown),
        Ok(_) => {}
    }
    // With the pane the one that tells is gone.
    Some(match told.next().await? {
        Some(0) => Ended::Well,
        code => Ended::With(code),
    })
}

/// Why words weren't sent to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotSent {
    Late,
    /// Somebody typed there.
    Second,
    ByLines,
    /// They stand there.
    Typed,
}

impl NotSent {
    pub fn says(self) -> &'static str {
        match self {
            Self::Late => "It wasn’t ready for it within a minute.",
            Self::Second => "Something else was typed there first.",
            Self::ByLines => {
                "It takes only one line at a time, and this has more: each would have been sent \
                 by itself. Nothing was typed."
            }
            Self::Typed => "It was typed there and not sent: look in its tab.",
        }
    }

    fn of_a_task(self) -> String {
        match self {
            Self::Typed => self.says().to_owned(),
            _ => format!("{} The task is kept.", self.says()),
        }
    }
}

/// Sends words once the agent waits for some. Why they weren't sent, if they weren't.
pub(crate) async fn send(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    words: &str,
    cx: &mut AsyncApp,
) -> Option<NotSent> {
    let now = |cx: &AsyncApp| cx.background_executor().now();
    let mut waits = Waits::new(now(cx));
    loop {
        cx.background_executor().timer(EVERY).await;
        let pane = terminal.upgrade()?;
        let is_started = cx.update(|cx| agents.read(cx).is_started(&pane));
        let (typed, takes_a_paste, shows) =
            pane.read_with(cx, |it, _| (it.typed_into(), it.takes_a_paste(), it.shows()));
        let read = async move {
            let (text, columns) = shows();
            let takes_words = Screen::new(&text, columns).asks().takes_words();
            (text, takes_words)
        };
        let (screen, takes_words) = cx.background_executor().spawn(read).await;
        let runs = in_its_window(terminal, cx, {
            let pane = pane.clone();
            move |it, _, _| it.pane_of(&pane).is_some_and(|it_is| it.has_agent(it_is))
        });
        let look = Look {
            runs: runs == Some(true),
            // One that isn't started yet waits for its shell, or for the person.
            asks: !is_started || !takes_words,
            takes_a_paste,
            typed,
            screen: &screen,
        };
        match waits.look(look, now(cx)) {
            Step::Wait => {}
            Step::Late => {
                return Some(NotSent::Late);
            }
            Step::Typed => {
                return Some(NotSent::Second);
            }
            Step::Deliver => {
                let words = words.to_owned();
                let sent = in_its_window(terminal, cx, move |it, _, cx| {
                    let pane = it.pane_of(&pane)?;
                    Some(it.reply_with_lines(pane, &words, cx))
                });
                match sent.flatten()?.await {
                    Answered::Done => return None,
                    Answered::Unsent => {
                        return Some(NotSent::Typed);
                    }
                    Answered::ByLines => {
                        return Some(NotSent::ByLines);
                    }
                    // Nothing was typed: something came in between.
                    _ => {}
                }
            }
        }
    }
}

/// Asks in the window that has the pane, once no other question stands there. None: it is
/// gone, or the question.
pub(crate) async fn asks(
    terminal: &WeakEntity<TerminalPane>,
    question: &Question,
    cx: &mut AsyncApp,
) -> Option<Option<usize>> {
    const AGAIN: Duration = Duration::from_millis(500);
    loop {
        terminal.upgrade()?;
        let (tell, told) = oneshot::channel();
        let question = question.clone();
        let asked = in_its_window(terminal, cx, move |it, window, cx| {
            if it.question().is_some() {
                return false;
            }
            let answered = move |_: &mut Workspace,
                                 answer: Option<usize>,
                                 _: &mut Window,
                                 _: &mut Context<Workspace>| {
                let _ = tell.send(answer);
            };
            it.ask_corner(question, answered, window, cx);
            true
        });
        if asked == Some(true) {
            return told.await.ok();
        }
        cx.background_executor().timer(AGAIN).await;
    }
}

/// None where no window has it just now: it is on its way to another, or closed.
pub(crate) fn in_its_window<R>(
    terminal: &WeakEntity<TerminalPane>,
    cx: &mut AsyncApp,
    does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> Option<R> {
    let pane = terminal.upgrade()?;
    cx.update(|cx| {
        let has = |it: &Workspace| it.pane_of(&pane).is_some();
        let window = windows(cx).into_iter().find(|it| it.read(cx).is_ok_and(has))?;
        window.update(cx, does).ok()
    })
}

#[cfg(test)]
mod tests;
