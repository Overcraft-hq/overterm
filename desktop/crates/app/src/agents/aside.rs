//! An agent that was stopped at its terminal (Control-Z) and may come back to it. Its shell
//! says that a command is over, as it does of one that has ended: what was said of the
//! agent has to come back with it, and what it was to be isolated by isn't forgotten.

use std::time::Duration;

use gpui::{Context, Entity, Task};
use overterm_activity::process::Id;
use overterm_activity::system;
use overterm_platform::process::ProcessId;
use overterm_terminal::TerminalPane;

use super::Agents;
use super::starts::redraw;

/// How often it is looked at, as long as it is stopped.
const LOOKS: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Gone,
    Aside,
    /// It has the terminal again.
    Back,
}

/// The job that was stopped at the terminal of `root`. There may be others from before the
/// agent: it is the one that began last.
fn stopped(root: ProcessId) -> Option<Id> {
    let system = system::here();
    let terminal = system.process(root.pid())?.terminal?;
    let all = system.processes()?.into_iter().map(|it| it.process);
    let jobs = all.filter(|it| it.terminal == Some(terminal) && it.group == it.id.pid);
    jobs.filter(|it| it.is_stopped()).map(|it| it.id).max()
}

fn stands(job: Id) -> Is {
    match system::here().process(job.pid).filter(|it| it.id == job) {
        None => Is::Gone,
        Some(it) if it.in_foreground() && !it.is_stopped() => Is::Back,
        Some(_) => Is::Aside,
    }
}

impl Agents {
    /// The shell of a pane has its terminal again. Follows the agent that ran there until it
    /// is back or gone. The task ends with what is known of that start.
    pub(super) fn follows_aside(
        &self,
        pane: &Entity<TerminalPane>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let (id, root) = (pane.entity_id(), pane.read(cx).root());
        cx.spawn(async move |this, cx| {
            let find = cx.background_executor().spawn(async move { root.and_then(stopped) });
            let mut is = Is::Gone;
            if let Some(job) = find.await {
                loop {
                    is = cx.background_executor().spawn(async move { stands(job) }).await;
                    if is != Is::Aside {
                        break;
                    }
                    cx.background_executor().timer(LOOKS).await;
                }
            }
            let _ = this.update(cx, |this, cx| {
                match is {
                    Is::Back => this.is_back(id),
                    _ => _ = this.started.remove(&id),
                }
                redraw(cx);
            });
        })
    }
}
