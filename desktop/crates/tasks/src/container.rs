//! The agent in a container of its worktree, where Docker can make one: whether it is to be,
//! which network it has, and what stands in the way.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement, Task, div, prelude::*, px};
use overterm_activity::agent::Agent;
use overterm_agent_container::Network;
use overterm_agent_container::offer::{self, Docker};
use overterm_agents::isolation::System;
use overterm_window::{push, tick};

use crate::{NewTask, TaskEvent};

/// How often Docker is asked again while something of it is waited for.
const AGAIN: Duration = Duration::from_secs(3);

/// What the sheet goes by.
#[derive(Clone)]
pub struct Containers {
    pub system: System,
    /// What the repository holds is built on a Mac alone.
    pub is_mac_project: bool,
    /// The settings' own, which it begins with.
    pub network: Network,
    /// Asks the engine, on a thread that may wait.
    pub looks: Arc<dyn Fn() -> Docker + Send + Sync>,
}

/// What was chosen of it, and what Docker said.
pub(crate) struct Contained {
    pub is_on: bool,
    pub network: Network,
    /// None while nobody has answered yet.
    docker: Option<Docker>,
    _looking: Task<()>,
}

impl Contained {
    pub fn new(of: &Containers) -> Self {
        Self { is_on: false, network: of.network, docker: None, _looking: Task::ready(()) }
    }
}

const LOOKING: &str = "Looking for Docker…";

impl NewTask {
    #[cfg(test)]
    pub(crate) fn docker(&self) -> Option<&Docker> {
        self.contained.docker.as_ref()
    }

    /// Asks the engine, and again for as long as the person waits for an answer that lets a
    /// container be made.
    pub(crate) fn looks_for_docker(&mut self, cx: &mut Context<Self>) {
        // Where there can be none nobody is asked.
        if offer::refusal(self.offer.containers.system).is_some() {
            return;
        }
        let looks = self.offer.containers.looks.clone();
        self.contained._looking = cx.spawn(async move |this, cx| {
            loop {
                let looks = looks.clone();
                let docker = cx.background_executor().spawn(async move { looks() }).await;
                let takes = |this: &mut Self, cx: &mut Context<Self>| {
                    let is_there = docker == Docker::Ready { has_image: true };
                    this.contained.docker = Some(docker);
                    cx.notify();
                    this.contained.is_on && !is_there
                };
                if this.update(cx, takes).ok() != Some(true) {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        });
    }

    /// Whether `agent` can have one here, and whether its image is there.
    fn contains(&self, agent: Agent) -> Result<bool, String> {
        let Containers { system, is_mac_project, .. } = self.offer.containers;
        // What no engine changes is said at once.
        let ready = Docker::Ready { has_image: false };
        offer::of(system, agent, is_mac_project, &ready)?;
        let docker = self.contained.docker.as_ref().ok_or(LOOKING)?;
        offer::of(system, agent, is_mac_project, docker)
    }

    /// The network of the container that it begins in, if it is to.
    pub(crate) fn container(&self) -> Option<String> {
        let is_on = self.contained.is_on && self.agent.is_some() && !self.trying.is_on;
        is_on.then(|| self.contained.network.key().to_owned())
    }

    /// Why nothing is made while a container is chosen: nobody starts outside one unasked.
    pub(crate) fn container_problem(&self) -> Option<String> {
        if !self.contained.is_on {
            return None;
        }
        if self.trying.is_on {
            return Some("Several agents can’t be tried in containers yet.".into());
        }
        match self.contains(self.agent?) {
            Ok(true) => None,
            Ok(false) => Some("The container’s image isn’t built yet.".into()),
            Err(why) => Some(why),
        }
    }

    pub(crate) fn set_contained(&mut self, is_on: bool, cx: &mut Context<Self>) {
        self.contained.is_on = is_on;
        if is_on {
            // One holds it, and its own sandbox can't start in there.
            self.is_isolated = false;
            self.looks_for_docker(cx);
        }
        cx.notify();
    }

    /// The choice where there is one, and why not where there isn't.
    pub(crate) fn container_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let is_on = self.contained.is_on;
        let agent = self.agent.filter(|_| !self.trying.is_on);
        let Some(agent) = agent else {
            // Ticked for one agent before several were wanted: it can be taken back.
            let why = self.container_problem()?;
            return Some(
                self.row(
                    "Container",
                    vec![
                        self.contained_tick("each agent", cx),
                        self.line(why, true).into_any_element(),
                    ],
                )
                .into_any_element(),
            );
        };
        let can_be = self.contains(agent);
        let content = match (&can_be, is_on) {
            (Err(why), false) => {
                let why = if why == LOOKING { why.clone() } else { format!("Not here: {why}") };
                let why = self.line(why, false).debug_selector(|| "no container".into());
                vec![why.pt(px(6.0)).into_any_element()]
            }
            (Err(why), true) => vec![
                self.contained_tick(agent.product(), cx),
                self.line(why.clone(), true).into_any_element(),
            ],
            (Ok(_), false) => vec![self.contained_tick(agent.product(), cx)],
            (Ok(has_image), true) => {
                let has_text = !self.text.read(cx).text().trim().is_empty();
                let notes = offer::notes(agent, self.contained.network, *has_image, has_text);
                let notes = notes.into_iter().map(|it| self.line(it, false).into_any_element());
                let build = (!has_image).then(|| {
                    push("Build Image in a Terminal", false, &self.theme)
                        .debug_selector(|| "build image".into())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskEvent::Builds)))
                });
                let build = build.map(|it| div().flex().child(it).into_any_element());
                [self.contained_tick(agent.product(), cx), self.networks(cx)]
                    .into_iter()
                    .chain(notes)
                    .chain(build)
                    .collect()
            }
        };
        Some(self.row("Container", content).into_any_element())
    }

    fn contained_tick(&self, whom: &str, cx: &Context<Self>) -> AnyElement {
        let words = format!("Run {whom} in a Docker container of the worktree");
        let on = tick("container", words, None, self.contained.is_on, &self.theme)
            .debug_selector(|| "container".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.set_contained(!this.contained.is_on, cx);
            }));
        div().pt(px(4.0)).child(on).into_any_element()
    }

    fn networks(&self, cx: &Context<Self>) -> AnyElement {
        let choices = Network::ALL.map(|network| {
            let is_it = self.contained.network == network;
            push(network.label(), is_it, &self.theme)
                .debug_selector(move || format!("network {}", network.key()))
                .aria_selected(is_it)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.contained.network = network;
                    cx.notify();
                }))
        });
        let line = div().flex().flex_wrap().items_center().gap(px(6.0));
        line.child(self.line("Network", false)).children(choices).into_any_element()
    }
}
