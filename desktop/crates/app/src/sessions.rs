//! What the agent of a tab came to, saved as a note: what New Task kept of it, which
//! conversation it has and what that cost by its own log. Git's part is the notes' own.

use std::rc::Rc;

use gpui::{App, Window};
use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_editor::Target;
use overterm_info::Logs;
use overterm_layout::TabId;
use overterm_notes_view::{Cost, Notes, Session, Told};
use overterm_palette_view::{Entry, Group};
use overterm_window::{Corner, Workspace, windows};

use crate::editing::Editing;
use crate::host::{change_open, go_to};

pub const NAME: &str = "Save Session to Note";

/// For the tab in front, whether an agent is known in it or not: its branch's work is there.
pub fn row(editing: &Editing, workspace: &Workspace, cx: &App) -> Option<Entry> {
    if !editing.notes.read(cx).is_on() {
        return None;
    }
    let (editing, tab) = (editing.clone(), workspace.tabs().selected_id()?);
    let run = move |_: &mut Window, cx: &mut App| save(&editing, tab, cx);
    let says = "The task, commits, changed files and cost, linked from the branch’s note";
    let mut entry = Entry::new(Group::Action, "note.session", NAME, run).subtitle(says);
    entry.verb = Some("save it");
    Some(entry)
}

/// Of a tab in whatever window, which shows the note then.
pub fn save(editing: &Editing, tab: TabId, cx: &mut App) {
    let editing = editing.clone();
    // The windows are read, the one that asks too.
    cx.defer(move |cx| save_now(&editing, tab, cx));
}

fn save_now(editing: &Editing, tab: TabId, cx: &mut App) {
    let has = windows(cx).into_iter().find_map(|window| {
        let it = window.read(cx).ok()?;
        let found = it.tabs().get(tab)?;
        let agents = editing.agents.read(cx);
        let saved = it.terminals_in(found).into_iter().find_map(|it| agents.saved(it));
        Some((window, found.directory.clone(), saved))
    });
    let Some((window, folder, saved)) = has else { return };
    let Some(folder) = folder else {
        let why = "It isn’t known which folder this tab is in.".to_owned();
        let _ = window.update(cx, |it, window, cx| tell(why, it, window, cx));
        return;
    };
    if !editing.notes.read(cx).has_vault() {
        // Which offers to choose one.
        let _ = window.update(cx, |it, window, cx| {
            if it.shown_panel().is_none_or(|it| it.about().id != "notes") {
                it.show_panel("notes", window, cx);
            }
        });
        return;
    }
    let runs = saved.and_then(|it| {
        let agent = Agent::ALL.into_iter().find(|agent| agent.command() == it.agent)?;
        Some((agent, it.session))
    });
    let (began, logs, notes) = (editing.began.clone(), editing.logs.clone(), editing.notes.clone());
    let told = cx.background_executor().spawn(async move {
        let real = overterm_platform::real_path(&folder).unwrap_or_else(|_| folder.clone());
        // It is kept by the path that it was begun with, which may have a link on its way or
        // be one of Windows' short names.
        let task = began.around(&folder).or_else(|| began.around(&real));
        let (agent, conversation) = match (runs, &task) {
            // The task may know the conversation of the same agent.
            (Some((agent, None)), Some(task)) if task.agent == Some(agent) => {
                (Some(agent), task.session.clone())
            }
            (Some((agent, session)), _) => (Some(agent), session),
            (None, Some(task)) => (task.agent, task.session.clone()),
            (None, None) => (None, None),
        };
        let cost = match agent {
            None => Cost::NoAgent,
            Some(agent) if !Logs::reads(agent) => Cost::NotRead,
            Some(agent) => {
                let of = task.as_ref().map_or(&real, |it| &it.worktree);
                let sum = logs.spent(agent, conversation.as_deref(), of, Timestamp::now());
                sum.map_or(Cost::NotFound, |sum| {
                    let estimate = sum.estimate();
                    Cost::Read {
                        dollars: estimate.dollars.map(|it| it.amount()),
                        is_partly: estimate.unpriced > 0 || estimate.is_at_least,
                        tokens: sum.words(),
                        models: sum
                            .models
                            .iter()
                            .filter_map(|it| Some(it.model.as_ref()?.to_string()))
                            .collect(),
                    }
                })
            }
        };
        let pull_request = task.as_ref().and_then(|it| it.pull_request.as_ref());
        let pull_request = pull_request.map(|it| format!("#{} ({})", it.number, it.state.name()));
        let session = Session {
            task: task.as_ref().map(|it| it.text.clone()).unwrap_or_default(),
            agent: agent.map(|it| it.name().to_owned()),
            conversation,
            pull_request,
            cost,
            ..Session::default()
        };
        Told { folder: real, base: task.map(|it| it.base), session }
    });
    cx.spawn(async move |cx| {
        let told = told.await;
        let saving = cx.update(|cx| Notes::save_session(&notes, told, Rc::new(change_open), cx));
        match saving.await {
            Ok(file) => cx.update(|cx| go_to(&Target::File(file), Some(window), cx)),
            Err(why) => {
                let _ = window.update(cx, |it, window, cx| tell(why, it, window, cx));
            }
        }
    })
    .detach();
}

fn tell(why: String, it: &mut Workspace, window: &mut Window, cx: &mut gpui::Context<Workspace>) {
    let corner = Corner { title: NAME.into(), words: why.into(), open: None };
    it.show_corner(corner, |_, _, _| (), window, cx);
}
