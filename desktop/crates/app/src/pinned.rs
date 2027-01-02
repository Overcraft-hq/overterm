//! A terminal whose plain `kubectl` went to a cluster, open again: after a start, or as a
//! closed tab that comes back. It goes there again, or nowhere.
//!
//! Its shell starts with a `KUBECONFIG` that names nothing. Once the person's own files are
//! read, which may set another, it is told the new one as a new terminal is. That is all that
//! is typed there: neither the `kubectl` that ran in it, nor on production an agent.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{Receiver, channel};
use futures::channel::oneshot;
use futures::future::select;
use gpui::{App, AsyncApp, Entity, WeakEntity, Window};
use overterm_kubernetes::{Clusters, Lost};
use overterm_layout::SavedPin;
use overterm_tasks_view::Asked;
use overterm_terminal::TerminalPane;

use crate::agents::Before;
use crate::editing::Editing;
use crate::host::{MOMENT, PATIENCE, types, variable};

const KUBECONFIG: &str = "KUBECONFIG";
/// A file with nothing in it: `kubectl` finds no cluster there, and keeps nothing in it.
const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
/// How often a pane that nobody has seen is asked for its shell, if it says nothing itself.
const UNSEEN: Duration = Duration::from_secs(2);
/// For the prompt after a line that prints nothing.
const PROMPT: Duration = Duration::from_secs(2);

pub fn opens(
    editing: &Editing,
    directory: Option<PathBuf>,
    pin: SavedPin,
    window: &mut Window,
    cx: &mut App,
) -> Result<Entity<TerminalPane>, String> {
    let nowhere = (KUBECONFIG.to_owned(), NOWHERE.to_owned());
    let pane = editing.terminal_with(Some(nowhere), directory, window, cx)?;
    let (clusters, agents) = (editing.clusters.clone(), editing.agents.clone());
    clusters.update(cx, |it, cx| it.comes_back(&pane, pin, cx));
    let (over, before) = oneshot::channel();
    agents.update(cx, |it, cx| it.waits_first(&pane, before, cx));
    let (mut tell, looked_at) = channel(1);
    // Its shell is started as it is drawn.
    let drawn = cx.observe(&pane, move |_, _| drop(tell.try_send(())));
    let (terminal, id) = (pane.downgrade(), pane.entity_id());
    let typed = pane.read(cx).typed_into();
    cx.spawn(async move |cx| {
        let Some(shell) = shell_of(&terminal, looked_at, cx).await else { return };
        drop(drawn);
        let goes = clusters.update(cx, |it, cx| it.pins_again(id, cx)).await;
        let value = goes.as_deref().unwrap_or(NOWHERE);
        let told = match variable(&shell, KUBECONFIG, value) {
            Some(line) => match tells(&terminal, &line, typed, cx).await {
                Some(told) => told,
                None => return,
            },
            None => Err(format!("Overterm doesn’t know how {shell} is told")),
        };
        // In one go with the typing: what comes after it is the person's.
        let now = terminal.read_with(cx, |it, _| (it.typed_into(), it.prints()));
        let Ok((now, printed)) = now else { return };
        let typed = if told.is_ok() { now } else { typed };
        let end = match (goes, &told) {
            (Ok(_), Ok(())) => Ok(()),
            (Err(why), told) => Err(Lost { why, is_nowhere: told.is_ok() }),
            (Ok(_), Err(why)) => Err(Lost { why: format!("{why}."), is_nowhere: false }),
        };
        if told.is_ok() {
            is_done(&terminal, printed, cx).await;
        }
        let production = clusters.update(cx, |it, cx| {
            it.settles(id, end, cx);
            it.production_of(id)
        });
        let refused = match (production, told) {
            (Some(context), _) => Some(format!(
                "This terminal goes to {context}, which is production: nothing is started in it \
                 by itself."
            )),
            (None, Err(_)) => Some(
                "This terminal went to a cluster, and its shell couldn’t be told where kubectl \
                 goes now."
                    .into(),
            ),
            (None, Ok(())) => None,
        };
        let _ = over.send(Before { typed, refused });
        agents.update(cx, |it, _| it.waited(id));
        redraw(cx);
    })
    .detach();
    Ok(pane)
}

/// A terminal that is open goes to `context` from now on, in the namespace that `repository`
/// is bound to there: what is typed is the one line. Never to production. An error says why
/// it goes where it went before. None: the pane is gone.
pub async fn pins(
    clusters: &Entity<Clusters>,
    terminal: &WeakEntity<TerminalPane>,
    context: &Asked,
    repository: &Path,
    cx: &mut AsyncApp,
) -> Option<Result<(), String>> {
    let Asked { name, way } = context;
    let pin = clusters.update(cx, |it, cx| it.task_pin(name, way.as_deref(), repository, cx));
    let pin = match pin.await {
        Ok(pin) => pin,
        Err(why) => return Some(Err(why)),
    };
    let shell = shell_of(terminal, channel(1).1, cx).await?;
    let pane = terminal.upgrade()?;
    let (id, typed) = (pane.entity_id(), pane.read_with(cx, |it, _| it.typed_into()));
    clusters.update(cx, |it, cx| it.comes_back(&pane, pin, cx));
    drop(pane);
    let goes = clusters.update(cx, |it, cx| it.pins_again(id, cx)).await;
    let line = goes.and_then(|value| {
        let line = variable(&shell, KUBECONFIG, &value);
        line.ok_or_else(|| format!("Overterm doesn’t know how {shell} is told."))
    });
    let told = match line {
        Ok(line) => {
            let printed = terminal.read_with(cx, |it, _| it.prints()).ok()?;
            let told = tells(terminal, &line, typed, cx).await?;
            is_done(terminal, printed, cx).await;
            told
        }
        Err(why) => Err(why),
    };
    let production = clusters.update(cx, |it, cx| {
        let end = told.clone().map_err(|why| Lost { why, is_nowhere: false });
        it.settles(id, end, cx);
        it.production_of(id)
    });
    redraw(cx);
    Some(match production {
        Some(context) => Err(format!("{context} was marked as production meanwhile.")),
        None => told,
    })
}

/// The name of its shell, however long nobody looks at its tab. None: the pane is gone.
async fn shell_of(
    terminal: &WeakEntity<TerminalPane>,
    mut looked_at: Receiver<()>,
    cx: &mut AsyncApp,
) -> Option<String> {
    loop {
        let shell = terminal.read_with(cx, |it, _| it.root().and(it.program()).map(str::to_owned));
        if let Some(shell) = shell.ok()? {
            return Some(shell);
        }
        select(looked_at.next(), cx.background_executor().timer(UNSEEN)).await;
        cx.background_executor().timer(MOMENT).await;
    }
}

/// Runs `line` there. `typed`: how often it was typed into as it was opened. Where the person
/// is first, it waits for the next empty prompt: their line is never added to. None: the pane
/// is gone.
async fn tells(
    terminal: &WeakEntity<TerminalPane>,
    line: &str,
    mut typed: u64,
    cx: &mut AsyncApp,
) -> Option<Result<(), String>> {
    let begun = Instant::now();
    let mut before = None;
    loop {
        let look = |it: &TerminalPane| (it.typed_into(), it.is_surely_free(), it.prints());
        let look = terminal.read_with(cx, |it, _| look(it)).ok()?;
        // Between two looks a shell says all there is to its prompt.
        let is_quiet = before.replace(look) == Some(look);
        if look.0 == typed || (look.1 && is_quiet) {
            let Err(why) = types(terminal, line, true, cx).await? else { return Some(Ok(())) };
            let now = terminal.read_with(cx, |it, _| it.typed_into()).ok()?;
            if now == look.0 || begun.elapsed() > PATIENCE {
                return Some(Err(why));
            }
            // Only an empty prompt says from now on that nothing stands there.
            typed = look.0;
        } else if begun.elapsed() > PATIENCE {
            return Some(Err("something else was typed there first".into()));
        }
        cx.background_executor().timer(MOMENT).await;
    }
}

/// Waits for the prompt after the line: until it is there the shell still says that it waits.
async fn is_done(terminal: &WeakEntity<TerminalPane>, printed: u64, cx: &mut AsyncApp) {
    let begun = Instant::now();
    while begun.elapsed() < PROMPT {
        cx.background_executor().timer(MOMENT).await;
        let is_there = terminal
            .read_with(cx, |it, _| it.prints() != printed && (!it.marks_prompts() || it.is_free()));
        if is_there.unwrap_or(true) {
            return;
        }
    }
}

/// The bars say something else.
fn redraw(cx: &mut AsyncApp) {
    cx.update(|cx| {
        for window in overterm_window::windows(cx) {
            let _ = window.update(cx, |_, _, cx| cx.notify());
        }
    });
}

#[cfg(test)]
mod tests;
