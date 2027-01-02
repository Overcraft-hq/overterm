//! The detail's Logs tab: one container's log, or a compose project's
//! services' merged by time, followed while the tab shows on a page on screen
//! and given up as soon as it doesn't. Its last 500 lines,
//! then what comes; followed again after a restart from where it stopped,
//! nothing twice (`overterm_logs::follow`). At most what the feed keeps. The
//! tab itself is the shared log pane's (`overterm-log-pane`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context, Entity, Subscription, Task, WeakEntity, Window, prelude::*};
use overterm_docker::commands;
use overterm_docker::compose::ComposeProject;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::logs::ContainerLog;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_log_pane::{Following, LogPane, LogPaneEvent};
use overterm_logs::{FollowEvent, FollowState};
use overterm_net::Cancel;
use overterm_window::Workspace;

use crate::page::DockerPage;
use crate::panel::Typed;

/// The lines asked for first.
const TAIL: usize = 500;
/// Lines that come at once are drawn at once: no more often than this.
const APART: Duration = Duration::from_millis(80);
/// What the dot says of a log that ended.
pub const ENDED: &str = "The log ended: the container isn't running";

/// What a log is followed from and saved as.
pub struct Of<'a> {
    pub engine: Engine,
    pub endpoint: Option<&'a Endpoint>,
    pub container: &'a ContainerSummary,
    /// Where Save As… offers to write it first; `None`, it isn't offered.
    pub downloads: Option<PathBuf>,
}

/// What a project's merged log is followed from: each of its services'
/// running containers, the line's source its service.
pub struct ProjectOf<'a> {
    pub engine: Engine,
    pub endpoint: Option<&'a Endpoint>,
    pub project: &'a ComposeProject,
    pub downloads: Option<PathBuf>,
}

/// The lines a project's services each give first.
const PROJECT_TAIL: usize = 200;
/// What the dot says of a project none of whose services runs.
pub const NOTHING_RUNS: &str =
    "Nothing of it runs: its services' logs are followed when they start";

/// What a follower's thread says.
enum Heard {
    Event(FollowEvent),
    /// Its log ended: the container stopped.
    Ended,
}

pub struct Logs {
    pub pane: Entity<LogPane>,
    /// Whose log it is: a container's id, or `project:<name>`.
    pub of: Option<String>,
    cancel: Option<Cancel>,
    task: Option<Task<()>>,
    /// Each container followed, and whether its stream is open.
    sources: HashMap<String, bool>,
    /// A project's: kept to follow its services that start later.
    tells: Option<mpsc::UnboundedSender<(String, Heard)>>,
    /// Bumped at each start: an older follower's lines go nowhere.
    generation: u64,
    /// Where each container's log was read to, kept while it is the same
    /// log's: one followed again gives nothing twice.
    states: HashMap<String, Arc<Mutex<FollowState>>>,
    _hears: Subscription,
}

impl Logs {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<DockerPage>,
    ) -> Self {
        let pane = cx.new(|cx| LogPane::new("docker", workspace, window, cx));
        let _hears = cx.subscribe_in(&pane, window, Self::pane_said);
        Self {
            pane,
            of: None,
            cancel: None,
            task: None,
            sources: HashMap::new(),
            tells: None,
            generation: 0,
            states: HashMap::new(),
            _hears,
        }
    }

    fn pane_said(
        page: &mut DockerPage,
        _: &Entity<LogPane>,
        event: &LogPaneEvent,
        window: &mut Window,
        cx: &mut Context<DockerPage>,
    ) {
        match event {
            LogPaneEvent::Said(words) => page.refuse(words.clone(), cx),
            LogPaneEvent::Leave => window.focus(&page.focus, cx),
            LogPaneEvent::Run(line) => {
                let folder = match page.opened_project(cx) {
                    Some(project) => project.working_dir.map(PathBuf::from),
                    None => page
                        .opened_container(cx)
                        .and_then(|it| it.compose_working_dir().map(PathBuf::from)),
                };
                page.type_line(Typed { line: line.clone(), folder }, window, cx);
            }
        }
    }

    pub fn is_following(&self) -> bool {
        self.cancel.is_some()
    }

    /// The container's log followed, unless it is already.
    pub fn follow(&mut self, of: Of, cx: &mut Context<DockerPage>) {
        let container = of.container;
        if self.is_following() && self.of.as_deref() == Some(container.id.as_str()) {
            return;
        }
        let command = commands::follow_logs(container, of.endpoint);
        let name = format!("{}.log", container.name());
        let saves = of.downloads.map(|it| (it, name));
        self.start(container.id.clone(), command, saves, false, cx);
        let (engine, id) = (of.engine, container.id.clone());
        self.add(engine, id, None, TAIL);
        // Nothing more comes of it: the stream's end ends the follow.
        self.tells = None;
    }

    /// A project's services' logs merged by time, each line with its
    /// service: every running container followed, one that starts later
    /// too; the picker narrows to one.
    pub fn follow_project(&mut self, of: ProjectOf, cx: &mut Context<DockerPage>) {
        let project = of.project;
        let key = format!("project:{}", project.name);
        let services: Vec<String> = project.services.iter().map(|it| it.name.clone()).collect();
        if !(self.is_following() && self.of.as_deref() == Some(key.as_str())) {
            let command =
                commands::compose(project, "logs -f --tail 100", &[], &[], of.endpoint, None);
            let name = format!("{}.log", project.name);
            let saves = of.downloads.map(|it| (it, name));
            self.start(key, command, saves, true, cx);
        }
        self.pane.update(cx, |it, cx| it.set_sources(services, "service", cx));
        let running = project.services.iter().flat_map(|service| {
            let lasting = service.containers.iter().filter(|it| !it.is_one_off());
            lasting
                .filter(|it| it.container_state() == ContainerState::Running)
                .map(move |it| (it.id.clone(), service.name.clone()))
        });
        let new: Vec<(String, String)> =
            running.filter(|(id, _)| !self.sources.contains_key(id)).collect();
        for (id, service) in new {
            self.add(of.engine.clone(), id, Some(service), PROJECT_TAIL);
        }
        if self.sources.is_empty() {
            let stopped = Following::Stopped(NOTHING_RUNS.into());
            self.pane.update(cx, |it, cx| it.set_following(stopped, cx));
        }
    }

    /// Following begins for `key`: what was another's cleared, the pane told
    /// what to offer.
    fn start(
        &mut self,
        key: String,
        command: String,
        saves: Option<(PathBuf, String)>,
        merging: bool,
        cx: &mut Context<DockerPage>,
    ) {
        let is_another = self.of.as_deref() != Some(key.as_str());
        self.stop(cx);
        if is_another {
            self.states.clear();
        }
        self.pane.update(cx, |it, cx| {
            if is_another {
                it.begin(cx);
                if !merging {
                    it.set_sources(Vec::new(), "service", cx);
                }
            }
            it.set_terminal_command(Some(command));
            if let Some((folder, name)) = saves {
                it.offer_save(folder, name);
            }
            it.set_following(Following::Opening, cx);
        });
        self.of = Some(key);
        self.cancel = Some(Cancel::new());
        self.generation += 1;
        let generation = self.generation;
        let (tells, mut told) = mpsc::unbounded::<(String, Heard)>();
        self.tells = Some(tells);
        self.task = Some(cx.spawn(async move |page, cx| {
            while let Some(first) = told.next().await {
                let mut heard = vec![first];
                cx.background_executor().timer(APART).await;
                while let Ok(more) = told.try_recv() {
                    heard.push(more);
                }
                let took = page.update(cx, |page, cx| {
                    if page.logs.generation == generation {
                        page.logs.took(heard, merging, cx);
                    }
                });
                if took.is_err() {
                    return;
                }
            }
        }));
    }

    /// One container followed, on its own thread: the stream blocks, and ends
    /// when the cancel closes it or the container stops.
    fn add(&mut self, engine: Engine, id: String, service: Option<String>, tail: usize) {
        let (Some(cancel), Some(tells)) = (self.cancel.clone(), self.tells.clone()) else {
            return;
        };
        self.sources.insert(id.clone(), false);
        let state = self.states.entry(id.clone()).or_default().clone();
        let source = ContainerLog { engine, id: id.clone(), tty: None, service, cancel };
        std::thread::spawn(move || {
            let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            futures::executor::block_on(overterm_logs::follow(&source, tail, &mut state, |it| {
                let _ = tells.unbounded_send((id.clone(), Heard::Event(it)));
            }));
            let _ = tells.unbounded_send((id, Heard::Ended));
        });
    }

    fn took(&mut self, heard: Vec<(String, Heard)>, merging: bool, cx: &mut Context<DockerPage>) {
        let mut lines = Vec::new();
        for (id, heard) in heard {
            match heard {
                Heard::Event(FollowEvent::Following(open)) => {
                    if let Some(it) = self.sources.get_mut(&id) {
                        *it = open;
                    }
                }
                Heard::Event(FollowEvent::Lines(more)) => lines.extend(more),
                Heard::Ended => {
                    self.sources.remove(&id);
                }
            }
        }
        let following = if self.sources.is_empty() {
            // Nothing follows any more: the next look starts again.
            self.cancel = None;
            self.tells = None;
            Following::Stopped(if merging { NOTHING_RUNS } else { ENDED }.into())
        } else if self.sources.values().any(|it| *it) {
            Following::Following
        } else {
            Following::Opening
        };
        self.pane.update(cx, |it, cx| {
            if !lines.is_empty() {
                if merging { it.merge(lines, cx) } else { it.append(lines, cx) }
            }
            it.set_following(following, cx);
        });
    }

    /// Given up: its streams closed. What it read stays, for the same
    /// container's or project's tab coming back.
    pub fn stop(&mut self, cx: &mut gpui::App) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.task = None;
        self.tells = None;
        self.sources.clear();
        self.generation += 1;
        self.pane.update(cx, |it, cx| {
            if !matches!(it.following(), Following::Stopped(_)) {
                it.set_following(Following::Idle, cx);
            }
        });
    }
}

impl DockerPage {
    /// The tab as drawn: the shared pane.
    pub fn logs_tab(&self, _: &mut Context<Self>) -> gpui::AnyElement {
        self.logs.pane.clone().into_any_element()
    }
}
