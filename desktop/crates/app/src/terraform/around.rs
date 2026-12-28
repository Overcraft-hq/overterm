//! What the place of the plans has from the app: a block opened in its editor, and an agent
//! that is asked why a run has failed.
//!
//! The words go by the one way in which an agent is answered from outside its pane
//! (`Workspace::reply_with_lines`): never to one that asks something, whose question they
//! would answer.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Entity, SharedString, Task, WeakEntity, Window};
use overterm_activity::agent::Agent;
use overterm_agents::start::Conversation;
use overterm_editor::Target;
use overterm_kubernetes::show_cluster;
use overterm_layout::Opening;
use overterm_platform::checkout_of;
use overterm_terminal::TerminalPane;
use overterm_terraform::opens::Opens;
use overterm_terraform_view::{Around, Tells, Whom};
use overterm_window::Workspace;

use crate::agents::Agents;
use crate::host::go_to;
use crate::tasks::send;

pub struct Beside {
    agents: Entity<Agents>,
    home: PathBuf,
}

impl Beside {
    pub fn new(agents: &Entity<Agents>, home: PathBuf) -> Self {
        Self { agents: agents.clone(), home }
    }
}

impl Around for Beside {
    fn open_at(
        &self,
        _: &mut Workspace,
        file: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let target = Target::Line { file: file.to_owned(), line, column: None };
        let here = window.window_handle().downcast::<Workspace>();
        // Which window has it is looked for in all of them, this one too.
        cx.defer(move |cx| go_to(&target, here, cx));
    }

    /// An address goes to the browser of the system until the app has its own.
    fn go_to(
        &self,
        workspace: &mut Workspace,
        opens: &Opens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match opens {
            Opens::Web(address) => cx.open_url(address),
            Opens::Cluster(cluster) => {
                let (missing, cluster) = (cluster.missing(), cluster.clone());
                let finds = move |all: &[overterm_kubernetes::Known]| {
                    let all = all.iter().map(|it| (&*it.name, &*it.cluster, it.server.as_deref()));
                    cluster.context(all).map(str::to_owned)
                };
                show_cluster(workspace, Box::new(finds), missing, window, cx);
            }
        }
    }

    fn whom(
        &self,
        workspace: &Workspace,
        checkout: &Path,
        cx: &mut Context<Workspace>,
    ) -> Task<Vec<Whom>> {
        let is_one = |pane: &&Entity<TerminalPane>| {
            workspace.pane_of(pane).is_some_and(|it| workspace.has_agent(it))
        };
        let at_work = workspace.terminals().filter(|(_, pane)| is_one(pane));
        let at_work = at_work.filter_map(|(tab, pane)| {
            let folder = workspace.folder_of(pane)?.to_owned();
            let called = workspace.called(tab, cx).into_iter().find(|it| it.0 == *pane)?.1;
            Some((pane.downgrade(), folder, called))
        });
        let at_work: Vec<_> = at_work.collect();
        let mut missing = Vec::new();
        self.agents.update(cx, |it, cx| {
            // One that nobody can say of is offered: its shell says it then.
            missing.extend(Agent::ALL.map(|agent| (agent, it.is_missing(agent, cx))));
        });
        let (home, asked) = (self.home.clone(), checkout.to_owned());
        let folders: Vec<_> = at_work.iter().map(|it| it.1.clone()).collect();
        // A worktree may lie inside the checkout, and an agent there is of that one.
        let theirs = cx.background_executor().spawn(async move {
            let top = |folder: &PathBuf| {
                let folder = folder.canonicalize().unwrap_or_else(|_| folder.clone());
                checkout_of(&folder, Some(&home)) == asked
            };
            folders.iter().map(top).collect::<Vec<_>>()
        });
        let (agents, checkout) = (self.agents.clone(), checkout.to_owned());
        cx.spawn(async move |this, _| {
            let mut whom = Vec::new();
            for ((pane, _, called), is_here) in at_work.into_iter().zip(theirs.await) {
                if is_here {
                    let name = format!("Ask in “{called}”").into();
                    whom.push(Whom { name, tells: to(this.clone(), pane) });
                }
            }
            for (agent, is_missing) in missing {
                let is_missing = match is_missing {
                    Some(it) => it.await,
                    None => false,
                };
                if !is_missing {
                    let name = format!("Ask a New {}", agent.product()).into();
                    let tells = to_a_new(this.clone(), agents.clone(), agent, checkout.clone());
                    whom.push(Whom { name, tells });
                }
            }
            whom
        })
    }
}

const GONE: &str = "Its tab is gone.";

fn to(workspace: WeakEntity<Workspace>, pane: WeakEntity<TerminalPane>) -> Tells {
    Rc::new(move |words: String, _: &mut Window, cx: &mut App| {
        let told = pane.upgrade().and_then(|pane| {
            let told = workspace.update(cx, |it, cx| {
                let pane = it.pane_of(&pane)?;
                Some(it.reply_with_lines(pane, &words, cx))
            });
            told.ok()?
        });
        let Some(told) = told else { return Task::ready(Some(GONE.into())) };
        cx.spawn(async move |_| told.await.says().map(SharedString::from))
    })
}

/// In a tab of its own, which is in front then.
fn to_a_new(
    workspace: WeakEntity<Workspace>,
    agents: Entity<Agents>,
    agent: Agent,
    folder: PathBuf,
) -> Tells {
    Rc::new(move |words: String, window: &mut Window, cx: &mut App| {
        let pane = workspace.update(cx, |it, cx| {
            let after = it.tabs().selected_id();
            it.open_terminal(Some(folder.clone()), Opening::Here, after, window, cx);
            it.front_terminal().cloned()
        });
        let Ok(Some(pane)) = pane else {
            return Task::ready(Some("No terminal could be opened.".into()));
        };
        agents.update(cx, |it, cx| it.start(&pane, agent, Conversation::New, false, cx));
        let (agents, pane) = (agents.clone(), pane.downgrade());
        cx.spawn(async move |cx| {
            let why = send(&agents, &pane, &words, cx).await;
            why.map(|it| it.says().into())
        })
    })
}
