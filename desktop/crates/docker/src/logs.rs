//! The detail's Logs tab: one container's log, followed while the tab shows on
//! a page on screen and given up as soon as it doesn't. Its last 500 lines,
//! then what comes; followed again after a restart from where it stopped,
//! nothing twice (`overterm_logs::follow`). At most what the feed keeps.

use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    Context, Entity, FontWeight, ListSizingBehavior, SharedString, Task, UniformListScrollHandle,
    Window, div, font, prelude::*, px, uniform_list,
};
use overterm_docker::engine::Engine;
use overterm_docker::logs::ContainerLog;
use overterm_docker::models::ContainerSummary;
use overterm_field::Field;
use overterm_logs::{FollowEvent, FollowState, Level, LogFeed, LogLine, Stream};
use overterm_net::Cancel;
use overterm_window::ChromeTheme;

use crate::page::DockerPage;

/// The lines asked for first.
const TAIL: usize = 500;
/// Lines that come at once are drawn at once: no more often than this.
const APART: Duration = Duration::from_millis(80);

/// Where the follower is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Opening,
    Following,
    /// It ended, and the container isn't running to say more.
    Ended,
}

pub struct Logs {
    pub feed: LogFeed,
    pub state: State,
    /// Whose log it is.
    pub of: Option<String>,
    pub filter: Entity<Field>,
    cancel: Option<Cancel>,
    task: Option<Task<()>>,
    pub scroll: UniformListScrollHandle,
}

impl Logs {
    pub fn new(_: &mut Window, cx: &mut Context<DockerPage>) -> Self {
        Self {
            feed: LogFeed::new(),
            state: State::Idle,
            of: None,
            filter: cx.new(|cx| Field::new("Filter the log", cx)),
            cancel: None,
            task: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<DockerPage>) {
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
    }

    pub fn is_following(&self) -> bool {
        self.cancel.is_some()
    }

    /// `container`'s log followed, unless it is already.
    pub fn follow(
        &mut self,
        engine: Engine,
        container: &ContainerSummary,
        cx: &mut Context<DockerPage>,
    ) {
        if self.is_following() && self.of.as_deref() == Some(container.id.as_str()) {
            return;
        }
        let is_another = self.of.as_deref() != Some(container.id.as_str());
        self.stop();
        if is_another {
            self.feed.clear();
        }
        self.of = Some(container.id.clone());
        self.state = State::Opening;
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        let (tells, mut told) = mpsc::unbounded::<FollowEvent>();
        let source = ContainerLog {
            engine,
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
                        page.logs.took(heard);
                        cx.notify();
                    }
                });
                if took.is_err() {
                    return;
                }
            }
            let _ = page.update(cx, |page, cx| {
                if page.logs.of.as_deref() == Some(id.as_str()) && page.logs.cancel.is_some() {
                    page.logs.state = State::Ended;
                    page.logs.cancel = None;
                    cx.notify();
                }
            });
        }));
    }

    fn took(&mut self, heard: Vec<FollowEvent>) {
        for event in heard {
            match event {
                FollowEvent::Following(true) => self.state = State::Following,
                FollowEvent::Following(false) => self.state = State::Opening,
                FollowEvent::Lines(lines) => self.feed.append(lines),
            }
        }
        let count = self.feed.lines().len();
        if count > 0 {
            self.scroll.scroll_to_item(count - 1, gpui::ScrollStrategy::Bottom);
        }
    }

    /// Given up: its stream closed. What it read stays, for the same
    /// container's tab coming back.
    pub fn stop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.task = None;
        if self.state != State::Ended {
            self.state = State::Idle;
        }
    }

    /// The lines the filter lets through, by their place in the feed.
    pub fn shown(&self, filter: &str) -> Vec<usize> {
        let filter = filter.trim().to_lowercase();
        let lines = self.feed.lines().iter().enumerate();
        let kept = lines
            .filter(|(_, line)| filter.is_empty() || line.plain().to_lowercase().contains(&filter));
        kept.map(|(at, _)| at).collect()
    }
}

fn ink(line: &LogLine, theme: &ChromeTheme) -> gpui::Hsla {
    match line.level {
        Some(Level::Error | Level::Fatal) => {
            overterm_window::color(overterm_window::status::FAILED)
        }
        Some(Level::Warning) => theme.orange_text,
        _ if line.stream == Stream::Stderr => theme.orange_text,
        _ => theme.text,
    }
}

impl DockerPage {
    /// The tab as drawn: a line about the follower, the filter, the lines.
    pub fn logs_tab(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme;
        let filter = self.logs.filter.read(cx).text().to_owned();
        let shown = self.logs.shown(&filter);
        let said: SharedString = match self.logs.state {
            State::Idle => "Not followed".into(),
            State::Opening => "Opening the log…".into(),
            State::Following => {
                format!("Following · {} lines", self.logs.feed.lines().len()).into()
            }
            State::Ended => "The log ended: the container isn't running".into(),
        };
        let lines: Vec<LogLine> =
            shown.iter().map(|at| self.logs.feed.lines()[*at].clone()).collect();
        let count = lines.len();
        let list = uniform_list("docker log", count, move |range, _, _| {
            range
                .map(|at| {
                    let line = &lines[at];
                    let stamp =
                        line.timestamp.as_deref().map(|it| it.get(11..19).unwrap_or(it).to_owned());
                    div()
                        .id(at)
                        .flex()
                        .gap(px(8.0))
                        .h(px(18.0))
                        .px(px(10.0))
                        .text_size(px(11.0))
                        .font(font(overterm_fonts::TEXT))
                        .children(
                            stamp.map(|it| div().flex_none().text_color(theme.text3).child(it)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(ink(line, &theme))
                                .child(line.message.clone()),
                        )
                })
                .collect()
        })
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.logs.scroll)
        .flex_1()
        .min_h_0();
        let empty = (count == 0).then(|| {
            let words = if filter.is_empty() { "No lines yet." } else { "No line has that." };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        div()
            .id("logs tab")
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text2)
                            .child(said),
                    )
                    .child(
                        overterm_resource_list::filter_box(
                            &self.logs.filter,
                            overterm_window::Icon::SEARCH,
                            &theme,
                        )
                        .flex_1(),
                    ),
            )
            .children(empty)
            .child(list)
            .into_any_element()
    }
}
