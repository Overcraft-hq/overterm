//! A folder's or a collection's requests run one after another (Swift's
//! `APIRunner` and `APIRunnerView`): the core's runner off the interface's
//! thread, each request read from its file, a row each as it goes; Stop, and
//! the run copied as a report.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context, FontWeight, Render, Task, WeakEntity, Window, div, prelude::*, px};
use overterm_api::bru::BruFile;
use overterm_api::collection::Item;
use overterm_api::response::format_duration;
use overterm_api_script::agent;
use overterm_api_script::client::Client;
use overterm_api_script::execution::{RunResult, run_request};
use overterm_api_script::runner::{self, Entry, Runner, State};
use overterm_window::{ChromeTheme, Workspace, color, push, status};

use crate::hub::{Apis, Snapshot};

/// What the run's thread says.
enum Heard {
    Entry(Box<Entry>),
    Done(Box<Runner>, crate::send::Left),
}

pub struct RunView {
    /// "Users", or the collection's name.
    pub title: String,
    pub root: PathBuf,
    pub entries: Vec<Entry>,
    pub end_note: Option<String>,
    pub is_running: bool,
    /// What the last thing done said.
    pub said: Option<String>,
    cancel: Arc<AtomicBool>,
    client: Option<Arc<Client>>,
    hub: gpui::Entity<Apis>,
    pub(crate) window: WeakEntity<Workspace>,
    pub(crate) theme: ChromeTheme,
    _task: Option<Task<()>>,
}

impl RunView {
    /// A run of `item`'s requests, begun at once.
    pub fn new(
        item: &Item,
        snapshot: Snapshot,
        hub: gpui::Entity<Apis>,
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let root = snapshot.collection.root.clone();
        let runner = Runner::new(&[item], &snapshot.collection, runner::Options::default());
        let client = hub.update(cx, |it, _| it.client(&root));
        let mut view = Self {
            title: item.name.clone(),
            root,
            entries: runner.entries.clone(),
            end_note: None,
            is_running: false,
            said: None,
            cancel: Arc::new(AtomicBool::new(false)),
            client: None,
            hub,
            window: workspace,
            theme,
            _task: None,
        };
        match client {
            Ok(client) => view.begin(runner, snapshot, client, cx),
            Err(why) => view.said = Some(why),
        }
        view
    }

    fn begin(
        &mut self,
        mut runner: Runner,
        snapshot: Snapshot,
        client: Arc<Client>,
        cx: &mut Context<Self>,
    ) {
        self.is_running = true;
        self.client = Some(client.clone());
        let cancel = self.cancel.clone();
        let (tell, mut heard) = mpsc::unbounded();
        cx.background_executor()
            .spawn(async move {
                let mut snapshot = snapshot;
                let told = tell.clone();
                let progress = |entry: &Entry| {
                    let _ = told.unbounded_send(Heard::Entry(Box::new(entry.clone())));
                };
                let mut execute = |entry: &Entry| -> RunResult {
                    let text = std::fs::read_to_string(&entry.path).unwrap_or_default();
                    let file = BruFile::parse(&text);
                    let setup = snapshot.setup(&file, &entry.path);
                    let result = run_request(&setup, &*client);
                    snapshot.left.keep(&setup, &result);
                    result
                };
                let stopped = cancel.clone();
                runner.run(
                    &mut |entry| execute(entry),
                    &mut |delay| std::thread::sleep(std::time::Duration::from_millis(delay)),
                    &move || stopped.load(Ordering::Relaxed),
                    &mut |entry| progress(entry),
                );
                let _ = tell.unbounded_send(Heard::Done(Box::new(runner), snapshot.left));
            })
            .detach();
        self._task = Some(cx.spawn(async move |this, cx| {
            while let Some(said) = heard.next().await {
                let gone = this
                    .update(cx, |this, cx| {
                        this.heard(said, cx);
                    })
                    .is_err();
                if gone {
                    return;
                }
            }
        }));
    }

    fn heard(&mut self, said: Heard, cx: &mut Context<Self>) {
        match said {
            Heard::Entry(entry) => {
                // By the request and the time round: a jump visits one again.
                let found = self
                    .entries
                    .iter()
                    .position(|it| it.path == entry.path && it.iteration == entry.iteration);
                if let Some(found) = found {
                    self.entries[found] = *entry;
                }
            }
            Heard::Done(runner, left) => {
                self.is_running = false;
                self.end_note = runner.end_note.clone();
                if self.cancel.load(Ordering::Relaxed) && self.end_note.is_none() {
                    self.end_note = Some("Stopped".into());
                }
                self.entries = runner.entries.clone();
                let results = runner
                    .entries
                    .into_iter()
                    .filter_map(|it| Some((it.path, it.result?)))
                    .collect();
                let root = self.root.clone();
                self.hub.update(cx, |it, cx| it.ran(&root, left, results, cx));
            }
        }
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(client) = &self.client {
            client.stop();
        }
        cx.notify();
    }

    pub fn report(&self) -> String {
        agent::summary(&self.entries, &self.title)
    }

    pub fn copy_report(&mut self, cx: &mut Context<Self>) {
        let report = self.report();
        let _ = self.window.update(cx, |it, cx| it.copy(report, cx));
        self.said = Some("Copied the run as a report.".into());
        cx.notify();
    }

    pub fn passed(&self) -> usize {
        self.entries.iter().filter(|it| it.state == State::Done && it.passed()).count()
    }

    pub fn failed(&self) -> usize {
        self.entries.iter().filter(|it| it.state == State::Done && !it.passed()).count()
    }
}

impl Render for RunView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let done = self.entries.iter().filter(|it| it.state == State::Done).count();
        let head = format!(
            "{} — {done} of {} · {} passed · {} failed",
            self.title,
            self.entries.len(),
            self.passed(),
            self.failed()
        );
        let verb = if self.is_running {
            push("Stop", false, &theme)
                .debug_selector(|| "stop run".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        } else {
            push("Copy Report", false, &theme)
                .debug_selector(|| "copy report".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| this.copy_report(cx)))
        };
        let rows = self.entries.iter().map(|entry| {
            let (mark, tone) = match (&entry.state, entry.passed()) {
                (State::Done, true) => ("✓", Some(status::DONE)),
                (State::Done, false) => ("✗", Some(status::FAILED)),
                (State::Running, _) => ("…", None),
                (State::Skipped, _) => ("–", None),
                (State::Waiting, _) => ("·", None),
            };
            let result = entry.result.as_ref();
            let answer = result.map(|it| match (&it.response, &it.error) {
                (Some(response), _) => {
                    format!("{} · {}", response.status, format_duration(response.duration))
                }
                (None, Some(error)) => error.clone(),
                (None, None) => "no response".into(),
            });
            let tests = result
                .filter(|it| !it.tests.is_empty())
                .map(|it| format!("tests {}/{}", it.passed(), it.tests.len()));
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(14.0))
                        .flex_none()
                        .text_color(tone.map(color).unwrap_or(theme.text3))
                        .child(mark),
                )
                .child(
                    div()
                        .w(px(48.0))
                        .flex_none()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(entry.method.clone()),
                )
                .child(div().flex_none().child(entry.name.clone()))
                .child(div().flex_none().text_color(theme.text3).child(entry.folder.clone()))
                .child(div().flex_1())
                .children(tests.map(|it| div().text_color(theme.text2).child(it)))
                .children(answer.map(|it| div().text_color(theme.text2).child(it)))
        });
        let note = self.end_note.clone().or(self.said.clone());
        div()
            .id("run")
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(head))
                    .child(verb),
            )
            .children(
                note.map(|it| div().px(px(10.0)).py(px(4.0)).text_color(theme.text3).child(it)),
            )
            .child(
                div()
                    .id("run rows")
                    .flex_1()
                    .min_h_0()
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}
