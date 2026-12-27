//! New Task, tied to the app: the sheet over the window (`overterm-tasks-view`), and once
//! the worktree is there its tab, the setup's command typed in it, the agent started behind
//! that, and what the agent is to do sent to it.
//!
//! One step waits for the one before. The command goes to the shell's prompt and to nothing
//! else; the agent is started by [`Agents::start`], as every other is, and only once the
//! command has ended well or the person says so; the words go to the agent alone, never to
//! a question of its or to a shell. Where a step can't be done the window asks or says so,
//! and what there is by then stays.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::select;
use ghostty_vt::{CommandMark, CommandStep, Event};
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, WeakEntity, Window};
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_agents::screen::Screen;
use overterm_agents::start::Conversation;
use overterm_disk::git::Program;
use overterm_field::here;
use overterm_git::program::Git;
use overterm_layout::Opening;
use overterm_platform::{Folder, Platform};
use overterm_settings::value::Value;
use overterm_tasks::fields::Location;
use overterm_tasks::making::{Made, main_checkout};
use overterm_tasks::setup::Setups;
use overterm_tasks::words::{EVERY, Look, Step, Waits, typed};
use overterm_tasks::{Task, Tasks};
use overterm_tasks_view::{NewTask, Offer, Request, TaskEvent};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_terraform_view::{Preparing, Terraform};
use overterm_window::{Answered, Corner, Question, Workspace, windows};

use crate::agents::Agents;
use crate::editing::Editing;
use crate::host::types;

/// So long do the setup and the agent wait for Terraform's providers. An init goes on behind
/// them.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

/// What New Task keeps: the tasks it began, and what each repository's new worktrees begin
/// with. Read once somebody asks for it. Its functions block.
#[derive(Clone)]
pub struct Began {
    platform: Platform,
    files: Arc<OnceLock<Mutex<(Tasks, Setups)>>>,
}

impl Began {
    pub fn new(platform: &Platform) -> Self {
        Self { platform: platform.clone(), files: Arc::default() }
    }

    fn files<R>(&self, with: impl FnOnce(&mut Tasks, &mut Setups) -> R) -> R {
        let open = || {
            let folder = self.platform.folders().path(Folder::Support);
            let tasks = Tasks::open(folder.join("tasks.json"));
            Mutex::new((tasks, Setups::open(folder.join("task-setups.json"))))
        };
        let mut files = self.files.get_or_init(open).lock().unwrap_or_else(PoisonError::into_inner);
        let (tasks, setups) = &mut *files;
        with(tasks, setups)
    }

    /// The task, and its repository's setup for the next one. Why one isn't written.
    fn note(&self, task: Task, request: &Request) -> Option<String> {
        let said = |what: &str, error: std::io::Error| format!("{what} couldn’t be kept: {error}.");
        if let Err(error) = self.platform.folders().make(Folder::Support) {
            return Some(said("The task", error));
        }
        self.files(|tasks, setups| {
            let kept = match setups.of(&request.repository) == request.setup {
                true => Ok(()),
                false => setups.set(&request.repository, &request.setup),
            };
            let began = tasks.begin(task).map_err(|it| said("The task", it));
            began.and(kept.map_err(|it| said("The setup", it))).err()
        })
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<Task> {
        self.files(|tasks, _| tasks.all().to_vec())
    }
}

/// The sheet, for the repository of the tab in front.
pub fn ask(
    editing: &Editing,
    workspace: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let folder = workspace.directory().map(Path::to_owned);
    let folder =
        folder.unwrap_or_else(|| editing.launch.platform.folders().path(Folder::Home).to_owned());
    let settings = editing.settings.read(cx);
    let word = |key: &str| settings.value(key).as_ref().and_then(Value::as_str).map(str::to_owned);
    let agent = word("agents.newTaskAgent").unwrap_or_default();
    let location = Location::named(&word("agents.worktreeLocation").unwrap_or_default());
    let clones = settings.value("agents.cloneDependencies").and_then(|it| it.as_bool());
    let agents = editing.agents.read(cx).isolations(cx);
    let (launch, began) = (editing.launch.clone(), editing.began.clone());
    let read = cx.background_executor().spawn(async move {
        let environment = launch.platform.environment();
        let git = Git::new(&launch.processes, &environment);
        let git = git.ok_or_else(|| "There is no git on this app’s PATH.".to_owned())?;
        let (repository, branch) = main_checkout(&git, &folder).ok_or_else(|| {
            "Open a tab inside a git repository first; the task’s worktree is created from it."
                .to_owned()
        })?;
        let (setup, note) = began.files(|tasks, setups| {
            let note = setups.note().or(tasks.note()).map(str::to_owned);
            (setups.of(&repository), note)
        });
        let offer = Offer {
            base: branch.unwrap_or_else(|| "HEAD".into()),
            repository,
            location,
            setup,
            clones: clones != Some(false),
            agents: agents(),
            agent: Agent::ALL.into_iter().find(|it| it.command() == agent),
            git,
            disk: Program::new(&launch.processes, &environment),
        };
        Ok::<_, String>((offer, note))
    });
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
                show(workspace, &editing, offer, window, cx);
            }
        });
    })
    .detach();
}

fn show(
    workspace: &mut Workspace,
    editing: &Editing,
    offer: Offer,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let theme = *workspace.theme();
    let sheet = cx.new(|cx| NewTask::new(offer, theme, cx));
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
    let editing = editing.clone();
    let hears = here::subscribe(&sheet, window, cx, move |it, _, event, window, cx| match event {
        TaskEvent::Closed => it.hide_sheet(window, cx),
        TaskEvent::Said(field, said) => it.field_said(field, said, cx),
        TaskEvent::Made(made) => {
            it.hide_sheet(window, cx);
            let (made, request) = (**made).clone();
            begin(it, &editing, made, request, window, cx);
        }
    });
    // It ends with the sheet.
    hears.detach();
    let first = gpui::Focusable::focus_handle(sheet.read(cx), cx);
    workspace.show_sheet(sheet, first, window, cx);
}

/// The worktree is there: its tab, and all that comes in it.
fn begin(
    workspace: &mut Workspace,
    editing: &Editing,
    made: Made,
    request: Request,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let after = workspace.tabs().selected_id();
    let folder = Some(made.worktree.clone());
    let tab = workspace.open_terminal(folder, Opening::Here, after, window, cx);
    workspace.name_tab(tab, &made.branch, window, cx);
    let terminal = workspace.terminals().find(|it| it.0 == tab).map(|it| it.1.downgrade());
    let mut task = Task::new(&made.worktree, &request.repository, &made.branch, Timestamp::now());
    (task.base, task.text, task.agent) =
        (request.base.clone(), request.text.clone(), request.agent);
    let (began, noted) = (editing.began.clone(), request.clone());
    let kept = cx.background_executor().spawn(async move { began.note(task, &noted) });
    let lacks = made.lacks();
    let is_wanted = editing.settings.read(cx).is_on("terraform.newWorktreeInit");
    let prepares = |it: &Terraform| it.prepare(made.worktree.clone(), request.repository.clone());
    let preparing = is_wanted.then(|| prepares(editing.terraform.read(cx)));
    let (over, is_over) = oneshot::channel::<()>();
    cx.spawn_in(window, async move |this, cx| {
        // What is said takes the place of what was: so all of it, each time.
        let words: Vec<String> = lacks.into_iter().chain(kept.await).collect();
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
    let Some(terminal) = terminal else { return };
    let agents = editing.agents.clone();
    // The app's: the tab may be another window's before the end of it.
    let app: &mut App = cx;
    app.spawn(async move |cx| {
        // The setup's command and the agent may go by it.
        let late = cx.background_executor().timer(PATIENCE);
        select(is_over, late).await;
        goes_on(&agents, &terminal, &request, cx).await
    })
    .detach();
}

/// So many are named.
fn named(roots: &[String]) -> String {
    const NAMED: usize = 3;
    let more = roots.len().saturating_sub(NAMED);
    let names = roots.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    if more == 0 { names } else { format!("{names} and {more} more") }
}

fn say(workspace: &mut Workspace, words: String, window: &mut Window, cx: &mut Context<Workspace>) {
    let corner = Corner { title: "New Task".into(), words: words.into(), open: None };
    workspace.show_corner(corner, |_, _, _| (), window, cx);
}

/// None: the pane is gone, or nothing more is to be done in it.
async fn goes_on(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    request: &Request,
    cx: &mut AsyncApp,
) -> Option<()> {
    let command = &request.setup.command;
    if !command.is_empty() {
        let ended = run(terminal, command, cx).await?;
        let why = ended.words(command);
        let agent = match (request.agent, why) {
            (_, None) => request.agent?,
            (None, Some(why)) => {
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
            (Some(agent), Some(why)) => {
                let question = Question {
                    title: format!("{} isn’t started yet.", agent.product()).into(),
                    words: why.into(),
                    answers: vec![format!("Start {}", agent.name()).into(), "Not Now".into()],
                };
                if asks(terminal, &question, cx).await? != Some(0) {
                    return None;
                }
                agent
            }
        };
        start(agents, terminal, agent, request.is_isolated, cx)?;
    } else {
        start(agents, terminal, request.agent?, request.is_isolated, cx)?;
    }
    let (agent, words) = (request.agent?, typed(&request.text)?);
    let why = send(agents, terminal, words, cx).await?;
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

fn start(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    agent: Agent,
    is_isolated: bool,
    cx: &mut AsyncApp,
) -> Option<()> {
    let pane = terminal.upgrade()?;
    cx.update(|cx| {
        agents.update(cx, |it, cx| it.start(&pane, agent, Conversation::New, is_isolated, cx));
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
    drop(pane);
    match types(terminal, command, true, cx).await? {
        Err(why) => return Some(Ended::NotTyped(why)),
        Ok(false) => return Some(Ended::Unknown),
        Ok(true) => {}
    }
    // With the pane the one that tells is gone.
    Some(match told.next().await? {
        Some(0) => Ended::Well,
        code => Ended::With(code),
    })
}

/// Sends the task once the agent waits for words. Why it wasn't sent, if it wasn't.
async fn send(
    agents: &Entity<Agents>,
    terminal: &WeakEntity<TerminalPane>,
    words: &str,
    cx: &mut AsyncApp,
) -> Option<String> {
    let now = |cx: &AsyncApp| cx.background_executor().now();
    let mut waits = Waits::new(now(cx));
    loop {
        cx.background_executor().timer(EVERY).await;
        let pane = terminal.upgrade()?;
        let is_started = cx.update(|cx| agents.read(cx).is_started(&pane));
        let (typed, shows) = pane.read_with(cx, |it, _| (it.typed_into(), it.shows()));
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
            typed,
            screen: &screen,
        };
        match waits.look(look, now(cx)) {
            Step::Wait => {}
            Step::Late => {
                return Some("It wasn’t ready for it within a minute. The task is kept.".into());
            }
            Step::Typed => {
                return Some("Something else was typed there first. The task is kept.".into());
            }
            Step::Deliver => {
                let words = words.to_owned();
                let sent = in_its_window(terminal, cx, move |it, _, cx| {
                    let pane = it.pane_of(&pane)?;
                    Some(it.reply(pane, &words, cx))
                });
                match sent.flatten()?.await {
                    Answered::Done => return None,
                    Answered::Unsent => {
                        return Some("It was typed there and not sent: look in its tab.".into());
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
async fn asks(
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
fn in_its_window<R>(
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

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests;
