//! The detail's Logs tab: one container's log, followed while the tab shows on
//! a page on screen and given up as soon as it doesn't. Its last 500 lines,
//! then what comes; followed again after a restart from where it stopped,
//! nothing twice (`overterm_logs::follow`). At most what the feed keeps. The
//! tab itself is the shared log pane's (`overterm-log-pane`).

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context, Entity, Subscription, Task, WeakEntity, Window, prelude::*};
use overterm_docker::commands;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::logs::ContainerLog;
use overterm_docker::models::ContainerSummary;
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

pub struct Logs {
    pub pane: Entity<LogPane>,
    /// Whose log it is.
    pub of: Option<String>,
    cancel: Option<Cancel>,
    task: Option<Task<()>>,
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
        Self { pane, of: None, cancel: None, task: None, _hears }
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
                let opened = page.opened_container(cx);
                let folder = opened.and_then(|it| it.compose_working_dir().map(PathBuf::from));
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
        let is_another = self.of.as_deref() != Some(container.id.as_str());
        self.stop(cx);
        let command = commands::follow_logs(container, of.endpoint);
        let name = format!("{}.log", container.name());
        self.pane.update(cx, |it, cx| {
            if is_another {
                it.begin(cx);
            }
            it.set_terminal_command(Some(command));
            if let Some(folder) = of.downloads {
                it.offer_save(folder, name);
            }
            it.set_following(Following::Opening, cx);
        });
        self.of = Some(container.id.clone());
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        let (tells, mut told) = mpsc::unbounded::<FollowEvent>();
        let source = ContainerLog {
            engine: of.engine,
            id: container.id.clone(),
            tty: None,
            service: None,
            cancel: cancel.clone(),
        };
        // Its own thread: the stream blocks, and ends when `cancel` closes it.
        std::thread::spawn(move || {
            let mut state = FollowState::new();
            futures::executor::block_on(overterm_logs::follow(&source, TAIL, &mut state, |it| {
                let _ = tells.unbounded_send(it);
            }));
        });
        let id = container.id.clone();
        self.task = Some(cx.spawn(async move |page, cx| {
            while let Some(first) = told.next().await {
                let mut heard = vec![first];
                cx.background_executor().timer(APART).await;
                while let Ok(more) = told.try_recv() {
                    heard.push(more);
                }
                let took = page.update(cx, |page, cx| {
                    if page.logs.of.as_deref() == Some(id.as_str()) {
                        let pane = page.logs.pane.clone();
                        pane.update(cx, |it, cx| took(it, heard, cx));
                    }
                });
                if took.is_err() {
                    return;
                }
            }
            let _ = page.update(cx, |page, cx| {
                if page.logs.of.as_deref() == Some(id.as_str()) && page.logs.cancel.is_some() {
                    page.logs.cancel = None;
                    let ended = Following::Stopped(ENDED.into());
                    page.logs.pane.update(cx, |it, cx| it.set_following(ended, cx));
                }
            });
        }));
    }

    /// Given up: its stream closed. What it read stays, for the same
    /// container's tab coming back.
    pub fn stop(&mut self, cx: &mut gpui::App) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.task = None;
        self.pane.update(cx, |it, cx| {
            if !matches!(it.following(), Following::Stopped(_)) {
                it.set_following(Following::Idle, cx);
            }
        });
    }
}

fn took(pane: &mut LogPane, heard: Vec<FollowEvent>, cx: &mut Context<LogPane>) {
    for event in heard {
        match event {
            FollowEvent::Following(true) => pane.set_following(Following::Following, cx),
            FollowEvent::Following(false) => pane.set_following(Following::Opening, cx),
            FollowEvent::Lines(lines) => pane.append(lines, cx),
        }
    }
}

impl DockerPage {
    /// The tab as drawn: the shared pane.
    pub fn logs_tab(&self, _: &mut Context<Self>) -> gpui::AnyElement {
        self.logs.pane.clone().into_any_element()
    }
}
