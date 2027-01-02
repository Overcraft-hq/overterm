//! One task given to two or three agents: which, and what is made for each. A branch and a
//! worktree of its own, all from the same commit, one after the other.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui::{AnyElement, App, Context, div, prelude::*, px};
use overterm_activity::agent::Agent;
use overterm_tasks::compare::{branches, problem};
use overterm_tasks::fields::Note;
use overterm_tasks::making::{self, Made, Step, Wanted};
use overterm_window::{tick, tip};

use crate::{NewTask, Request, TaskEvent};

/// Which agents, while somebody tries several.
#[derive(Default)]
pub(crate) struct Trying {
    pub is_on: bool,
    pub agents: Vec<Agent>,
}

impl NewTask {
    /// What the agents that begin are called: `Claude`, `each agent`.
    pub(crate) fn whom(&self) -> Option<&'static str> {
        if self.trying.is_on { Some("each agent") } else { self.agent.map(|it| it.name()) }
    }

    /// Those that are started, one or several; none for a shell.
    pub(crate) fn starts(&self) -> &[Agent] {
        if self.trying.is_on { &self.trying.agents } else { self.agent.as_slice() }
    }

    fn try_note(&self, cx: &App) -> Note {
        let agents = &self.trying.agents;
        if let Some(why) = problem(agents) {
            return Note { text: why.to_owned(), is_problem: true };
        }
        let branch = self.typed(&self.branch, cx);
        let branch = if branch.is_empty() { "<branch>" } else { &branch };
        let names: Vec<String> = branches(branch, agents).into_iter().map(|it| it.1).collect();
        let is_there = names.iter().find(|it| self.is_there(it));
        if let Some(name) = is_there {
            let text = format!("A branch {name} already exists. Pick another name.");
            return Note { text, is_problem: true };
        }
        let text = format!("Each in its own worktree: {}.", names.join(", "));
        Note { text, is_problem: false }
    }

    /// Why several can't be tried as it is.
    pub(crate) fn try_problem(&self, cx: &App) -> Option<String> {
        let note = self.trying.is_on.then(|| self.try_note(cx))?;
        note.is_problem.then_some(note.text)
    }

    pub(crate) fn try_rows(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let more = "Two or three agents get the same task, each in a worktree of its own on a \
                    sibling branch from the same base; then compare them and keep one";
        let on = tick("try several", "Try with several agents", None, self.trying.is_on, theme)
            .debug_selector(|| "try several".into())
            .tooltip(tip(more, theme))
            .on_click(cx.listener(|this, _, _, cx| {
                this.trying.is_on = !this.trying.is_on;
                if this.trying.agents.is_empty() {
                    this.trying.agents.extend(this.agent);
                }
                cx.notify();
            }));
        let mut content = vec![div().pt(px(4.0)).child(on).into_any_element()];
        if self.trying.is_on {
            let all = self.offer.agents.iter().map(|it| it.0).map(|agent| {
                let name = agent.name();
                let is_missing = self.missing.contains(&agent);
                let words =
                    if is_missing { format!("{name} (not found)") } else { name.to_owned() };
                let is_on = self.trying.agents.contains(&agent);
                tick(name, words, None, is_on, theme)
                    .debug_selector(move || format!("try {name}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(agent, cx)))
            });
            let all = div().flex().flex_wrap().gap(px(12.0)).children(all);
            let note = self.try_note(cx);
            content.push(all.into_any_element());
            content.push(self.line(note.text, note.is_problem).into_any_element());
        }
        self.row("", content).into_any_element()
    }

    /// One choice for all of them. One that can't be held here is named.
    pub(crate) fn isolates_several(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let refused =
            |agent: &&Agent| self.offer.agents.iter().any(|it| it.0 == **agent && it.1.is_some());
        let agents = &self.trying.agents;
        let without: Vec<&str> = agents.iter().filter(refused).map(|it| it.name()).collect();
        if agents.is_empty() || without.len() == agents.len() {
            return None;
        }
        let words = "Run each in its own sandbox".to_owned();
        let on = tick("isolation", words, None, self.is_isolated, &self.theme)
            .debug_selector(|| "isolation".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_isolated = !this.is_isolated;
                this.contained.is_on &= !this.is_isolated;
                cx.notify();
            }));
        let note = (self.is_isolated && !without.is_empty()).then(|| {
            let words = format!(
                "{} can’t be held here: you are asked before it starts without.",
                without.join(", ")
            );
            self.line(words, true).into_any_element()
        });
        let on = div().pt(px(4.0)).child(on).into_any_element();
        let content = [on].into_iter().chain(note).collect();
        Some(self.row("Isolation", content).into_any_element())
    }

    fn toggle(&mut self, agent: Agent, cx: &mut Context<Self>) {
        let on = !self.trying.agents.contains(&agent);
        self.trying.agents.retain(|it| *it != agent);
        if on {
            self.trying.agents.push(agent);
        }
        let place = |it: &Agent| Agent::ALL.iter().position(|other| other == it);
        self.trying.agents.sort_by_key(place);
        cx.notify();
    }

    /// Makes them one after the other. One that fails ends it: those before it stay, and
    /// begin.
    pub(crate) fn create_several(
        &mut self,
        request: Request,
        wanted: Wanted,
        cx: &mut Context<Self>,
    ) {
        let all = branches(&wanted.branch, &self.trying.agents);
        let comparison = name();
        let (git, disk) = (self.offer.git.clone(), self.offer.disk.clone());
        let (tell, mut steps) = unbounded();
        let reserves = self.offer.reserves.clone();
        let make = cx.background_executor().spawn(async move {
            // Where HEAD is may be another place by the second one.
            let base = making::settled(&git, &wanted.repository, &wanted.base);
            let one = |(agent, branch): (Agent, String)| {
                let wanted = Wanted { branch, base: base.clone(), ..wanted.clone() };
                let comparison = Some(comparison.clone());
                (wanted, Request { agent: Some(agent), comparison, ..request.clone() })
            };
            let all: Vec<(Wanted, Request)> = all.into_iter().map(one).collect();
            let wanted: Vec<Wanted> = all.iter().map(|it| it.0.clone()).collect();
            let mut made: Vec<(Made, Request)> = Vec::new();
            if let Err(why) = making::have_room(&git, &wanted) {
                return (made, Some(why.words()));
            }
            for (wanted, request) in all {
                let tells = |step| drop(tell.unbounded_send(step));
                match making::make(&git, disk.as_ref(), &wanted, tells) {
                    Ok(it) => {
                        let unported = reserves(&it, &request);
                        made.push((it, Request { unported, ..request }));
                    }
                    Err(why) => {
                        let why = format!("{} wasn’t begun: {}", wanted.branch, why.words());
                        return (made, Some(why));
                    }
                }
            }
            (made, None)
        });
        (self.error, self.step, self.lists_branches) = (None, Some(Step::Worktree), false);
        cx.spawn(async move |this, cx| {
            while let Some(step) = steps.next().await {
                let begins = |this: &mut Self, cx: &mut Context<Self>| {
                    this.step = Some(step);
                    cx.notify();
                };
                if this.update(cx, begins).is_err() {
                    break;
                }
            }
            let (made, why) = make.await;
            let _ = this.update(cx, |this, cx| {
                this.step = None;
                match (made.is_empty(), why) {
                    (true, why) => this.error = why,
                    (false, why) => {
                        this.is_made = true;
                        cx.emit(TaskEvent::Tried(made, why));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// Of a comparison: no other has it, in this run or before it.
fn name() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    format!("{:x}-{:x}", now.unwrap_or_default().as_nanos(), std::process::id())
}
