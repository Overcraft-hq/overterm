//! Ask an Agent (#162) with its window: who can be asked, and how the words get there. The
//! sheet is `overterm-ask-agent`'s, what is in them `overterm_agents::brief`'s. They go by
//! `Workspace::reply_with_lines` alone, which types nothing where something is asked.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Entity, Window};
use overterm_agents::brief::Brief;
use overterm_agents::card::Agent;
use overterm_ask_agent::{AskAgent, AskEvent, Goes, Target};
use overterm_field::here;
use overterm_layout::PaneId;
use overterm_platform::{Folder, checkout_of};
use overterm_settings::value::Value;
use overterm_terminal::TerminalPane;
use overterm_window::{Answered, Corner, Node, Question, Workspace};

use crate::editing::Editing;
use crate::tasks;

const TITLE: &str = "Ask an Agent";

pub fn ask(
    editing: &Editing,
    brief: Brief,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if brief.is_empty() || workspace.has_sheet() {
        return;
    }
    let targets = targets(editing, &brief, workspace, cx);
    let Some(about) = brief.folder.clone().filter(|_| brief.is_made) else {
        let targets = targets.into_iter().map(|it| it.0).collect();
        return open(editing, brief, targets, workspace, window, cx);
    };
    // Who works in the checkout that this is about. A worktree may lie inside another one,
    // and an agent there is of that.
    let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
    let found = cx.background_executor().spawn(async move {
        let top = |folder: &Path| {
            let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
            checkout_of(&folder, Some(&home)).to_owned()
        };
        let about = top(&about);
        let targets = targets.into_iter().map(|(target, folder)| {
            let folder = folder.map(|it| top(&it));
            let is_elsewhere = folder.as_ref() != Some(&about);
            let name = folder.as_ref().and_then(|it| it.file_name()).filter(|_| is_elsewhere);
            let is = match name {
                Some(name) => format!("{}, in {}", target.is, name.to_string_lossy()),
                None => target.is,
            };
            Target { is, is_elsewhere, ..target }
        });
        let mut targets: Vec<_> = targets.collect();
        targets.sort_by_key(|it| it.is_elsewhere);
        targets
    });
    let editing = editing.clone();
    cx.spawn_in(window, async move |this, cx| {
        let targets = found.await;
        here::update(&this, cx, |it, window, cx| {
            if !it.has_sheet() {
                open(&editing, brief, targets, it, window, cx);
            }
        });
    })
    .detach();
}

fn open(
    editing: &Editing,
    brief: Brief,
    targets: Vec<Target>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let news = news(editing, cx);
    let (theme, folder) = (*workspace.theme(), brief.folder.clone());
    let sheet = cx.new(|cx| AskAgent::new(brief, targets.clone(), news.clone(), theme, cx));
    for agent in news {
        // One that nobody can say of is offered: its shell says it then.
        let Some(is_missing) = editing.agents.update(cx, |it, cx| it.is_missing(agent, cx)) else {
            continue;
        };
        let sheet = sheet.downgrade();
        cx.spawn(async move |_, cx| {
            if is_missing.await {
                let _ = sheet.update(cx, |it, cx| it.is_missing(agent, cx));
            }
        })
        .detach();
    }
    let editing = editing.clone();
    let hears = here::subscribe(&sheet, window, cx, move |it, _, event, window, cx| match event {
        AskEvent::Closed => it.hide_sheet(window, cx),
        AskEvent::Said(field, said) => it.field_said(field, said, cx),
        AskEvent::Copies(text) => it.copy(text.clone(), cx),
        AskEvent::Sends { text, goes, stays } => {
            it.hide_sheet(window, cx);
            match goes {
                Goes::New(agent) => {
                    begin(it, &editing, *agent, folder.clone(), text.clone(), window, cx);
                }
                Goes::To(pane) => {
                    let name = targets.iter().find(|it| it.pane == *pane);
                    let name = name.map(|it| it.name.clone()).unwrap_or_default();
                    if !stays {
                        it.go_to_pane(*pane, window, cx);
                    }
                    if !waits(it, &editing, *pane, &name, text, window, cx) {
                        send(it, *pane, name, text.clone(), *stays, window, cx);
                    }
                }
            }
        }
    });
    // It ends with the sheet.
    hears.detach();
    let first = gpui::Focusable::focus_handle(sheet.read(cx), cx);
    let read = sheet.downgrade();
    workspace.show_sheet(sheet, first, window, cx);
    // What is sent, as it is now: `ask.prompt`.
    workspace.describe_sheet(move |cx| {
        let Some(prompt) = read.upgrade().map(|it| it.read(cx).prompt(cx)) else {
            return Vec::new();
        };
        vec![Node::new("said").id("ask.prompt").text(&prompt.text)]
    });
}

/// Those that can be started, the one of New Task first; Claude Code where that is only a
/// shell.
fn news(editing: &Editing, cx: &App) -> Vec<Agent> {
    let chosen = editing.settings.read(cx).value("agents.newTaskAgent");
    let chosen = chosen.as_ref().and_then(Value::as_str).unwrap_or_default();
    let mut all: Vec<_> = Agent::ALL.into_iter().collect();
    all.sort_by_key(|it| it.command() != chosen);
    all
}

/// Each with the folder that it is in.
fn targets(
    editing: &Editing,
    brief: &Brief,
    workspace: &Workspace,
    cx: &App,
) -> Vec<(Target, Option<PathBuf>)> {
    // What a page asks about no pane has said.
    let but = workspace.front().filter(|_| !brief.is_made);
    let agents = workspace.agents_to_ask(but).into_iter();
    let prompts = editing.agents.read(cx).prompts().read(cx);
    let targets = agents.map(|(pane, agent, name)| {
        let tab = workspace.tabs().of_pane(pane);
        let asks = tab.is_some_and(|it| workspace.standing(it.id).waiting.is_some());
        let works = tab.is_some_and(|it| it.activity.is_working());
        let terminal = terminal_of(workspace, pane);
        let waits = terminal.is_some_and(|it| prompts.works(it));
        let does = match (asks, waits, works) {
            (true, ..) => ", asks you something",
            (_, true, _) => ", at work: it gets this after its turn",
            (_, _, true) => ", working",
            _ => "",
        };
        let is = format!("{}{does}", agent.product());
        let folder = terminal.and_then(|it| workspace.folder_of(it)).map(ToOwned::to_owned);
        (Target { pane, name, is, asks, is_elsewhere: false }, folder)
    });
    targets.collect()
}

fn terminal_of(workspace: &Workspace, pane: PaneId) -> Option<&Entity<TerminalPane>> {
    let mut terminals = workspace.terminals().map(|it| it.1);
    terminals.find(|it| workspace.pane_of(it) == Some(pane))
}

/// Among those that wait for that pane, if its agent is at work: it goes once that turn is
/// over, by the same rules as any other of them. Whether it was one for the queue.
fn waits(
    workspace: &mut Workspace,
    editing: &Editing,
    pane: PaneId,
    name: &str,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> bool {
    let prompts = editing.agents.read(cx).prompts().clone();
    let terminal = terminal_of(workspace, pane).filter(|it| prompts.read(cx).works(it)).cloned();
    let Some(terminal) = terminal else { return false };
    if !prompts.update(cx, |it, cx| it.adds(&terminal, text, cx)) {
        let text = text.to_owned();
        let answered = move |it: &mut Workspace,
                             answer: Option<usize>,
                             _: &mut Window,
                             cx: &mut Context<Workspace>| {
            if answer == Some(0) {
                it.copy(text, cx);
            }
        };
        let why = "It is at work, and as many prompts as are held wait for it already.";
        workspace.ask_corner(unsent(name, why), answered, window, cx);
        return true;
    }
    let corner = Corner {
        title: format!("Queued for {name}").into(),
        words: "It is at work. This goes to it once its turn is over.".into(),
        open: Some("Show the Queue".into()),
    };
    let opened = move |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        crate::prompts::show(&prompts, pane, it, window, cx);
    };
    workspace.show_corner(corner, opened, window, cx);
    true
}

fn send(
    workspace: &mut Workspace,
    pane: PaneId,
    name: String,
    text: String,
    stays: bool,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let sent = workspace.reply_with_lines(pane, &text, cx);
    cx.spawn_in(window, async move |this, cx| {
        let answered = sent.await;
        here::update(&this, cx, |it, window, cx| {
            let why = match answered {
                Answered::Done if stays => {
                    let words = format!("Sent to {name}.").into();
                    let corner = Corner { title: TITLE.into(), words, open: None };
                    it.show_corner(corner, |_, _, _| (), window, cx);
                    return;
                }
                Answered::Done => return,
                Answered::Changed => {
                    "It asks something, and words would answer that. Nothing was \
                                      typed."
                }
                Answered::ByLines => {
                    "It takes only one line at a time, and each would have been \
                                      sent by itself. Nothing was typed."
                }
                other => other.says().unwrap_or_default(),
            };
            let answered = move |it: &mut Workspace,
                                 answer: Option<usize>,
                                 _: &mut Window,
                                 cx: &mut Context<Workspace>| {
                if answer == Some(0) {
                    it.copy(text, cx);
                }
            };
            it.ask_corner(unsent(&name, why), answered, window, cx);
        });
    })
    .detach();
}

/// Nothing that was written is lost where it didn't go.
fn unsent(name: &str, why: &str) -> Question {
    Question {
        title: format!("It wasn’t sent to {name}.").into(),
        words: why.to_owned().into(),
        answers: vec!["Copy the Text".into(), "Dismiss".into()],
    }
}

fn begin(
    workspace: &mut Workspace,
    editing: &Editing,
    agent: Agent,
    folder: Option<std::path::PathBuf>,
    text: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(terminal) = workspace.open_agent(agent, folder, window, cx) else { return };
    let (agents, terminal) = (editing.agents.clone(), terminal.downgrade());
    // The app's: the tab may be another window's before it has begun.
    let app: &mut App = cx;
    app.spawn(async move |cx| {
        let why = tasks::send(&agents, &terminal, &text, cx).await?;
        let question = unsent(agent.product(), why.says());
        if tasks::asks(&terminal, &question, cx).await? == Some(0) {
            tasks::in_its_window(&terminal, cx, move |it, _, cx| it.copy(text, cx));
        }
        Some(())
    })
    .detach();
}
