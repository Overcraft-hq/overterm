//! The sections the page reads itself, not the engine's model: Builds
//! (buildx's history, through the person's `docker`), Models (Docker Model
//! Runner's own API, never `docker model`, which installs the runner the
//! first time it runs) and Apple Containers (Apple's `container`, only where
//! its installer puts it). Each is read only while it is the section on a
//! page on screen, every few seconds; a build's steps only while its detail
//! shows.

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{AnyElement, AppContext as _, Context, Div, FontWeight, Task, div, prelude::*, px};
use overterm_docker::apple;
use overterm_docker::builds::{BuildDetail, BuildProgress, BuildRecord, StepState, Time};
use overterm_docker::cli::Cli;
use overterm_docker::model_runner::{self, Contents, Place};
use overterm_platform::process::Cancel;
use overterm_window::{ChromeTheme, color, status};

use crate::page::DockerPage;
use crate::rows::{Name, Section};

/// How often a section the page reads itself is read again while it shows.
const EVERY: Duration = Duration::from_secs(3);

/// Where Apple's installer puts its tool.
const APPLE_TOOL: &str = "/usr/local/bin/container";

#[derive(Default)]
pub struct Extra {
    pub builds: Vec<BuildRecord>,
    /// Why the builds couldn't be read.
    pub builds_said: Option<String>,
    pub place: Option<Place>,
    pub models: Option<Contents>,
    pub models_said: Option<String>,
    pub apple: Vec<apple::Container>,
    pub apple_said: Option<String>,
    /// The section's reading, while it shows.
    reading: Option<(Section, Task<()>)>,
    /// The opened build's steps, followed while its detail shows.
    pub build: Option<(String, BuildProgress, Option<BuildDetail>)>,
    build_task: Option<(Cancel, Task<()>)>,
}

impl DockerPage {
    /// Apple's tool: where its installer puts it; in an isolated run only
    /// `OVERTERM_APPLE_CONTAINER`'s.
    pub fn apple_tool(&self, cx: &gpui::App) -> Option<PathBuf> {
        if let Some((tool, _)) = &self.hub.read(cx).apple_stand_in {
            return Some(tool.clone());
        }
        let place = self.hub.read(cx).place()?.clone();
        let tool = if place.is_isolated {
            let said =
                place.environment.get("OVERTERM_APPLE_CONTAINER")?.to_str()?.trim().to_owned();
            PathBuf::from(said).into()
        } else {
            Some(PathBuf::from(APPLE_TOOL))
        };
        tool.filter(|it| overterm_docker::cli::is_executable(it))
    }

    fn apple_cli(&self, cx: &gpui::App) -> Option<Cli> {
        let tool = self.apple_tool(cx)?;
        if let Some((_, processes)) = &self.hub.read(cx).apple_stand_in {
            let environment = overterm_platform::process::Environment::empty();
            return Some(Cli::new(processes, tool, None, &environment, std::env::temp_dir()));
        }
        let place = self.hub.read(cx).place()?.clone();
        Some(Cli::new(&place.processes, tool, None, &place.environment, place.home.clone()))
    }

    /// The section read again every few seconds while it shows on a page on
    /// screen; nothing otherwise.
    pub(crate) fn read_section(&mut self, cx: &mut Context<Self>) {
        let section = self.section;
        let wanted = self.is_shown && !section.is_engines();
        if !wanted {
            self.extra.reading = None;
            return;
        }
        if self.extra.reading.as_ref().is_some_and(|it| it.0 == section) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                let Ok(read) = this.update(cx, |it, cx| it.read_once(section, cx)) else { return };
                read.await;
                cx.background_executor().timer(EVERY).await;
            }
        });
        self.extra.reading = Some((section, task));
    }

    /// One read of `section`; what it found put on the page.
    fn read_once(&mut self, section: Section, cx: &mut Context<Self>) -> Task<()> {
        match section {
            Section::Builds => {
                let cli = self.hub.read(cx).cli();
                let read = cx.background_spawn(async move {
                    match cli {
                        Ok(cli) => cli.build_records(&Cancel::new()).map_err(|it| it.to_string()),
                        Err(failure) => Err(failure.message().replace("Scout", "buildx")),
                    }
                });
                cx.spawn(async move |this, cx| {
                    let read = read.await;
                    let _ = this.update(cx, |it, cx| {
                        match read {
                            Ok(builds) => (it.extra.builds, it.extra.builds_said) = (builds, None),
                            Err(why) => it.extra.builds_said = Some(why),
                        }
                        it.make(cx);
                    });
                })
            }
            Section::Models => {
                let hub = self.hub.read(cx);
                let snapshot = &hub.snapshot;
                let remote = snapshot.published_host.is_some();
                let place = model_runner::place(snapshot.runtime, remote, &snapshot.containers);
                let engine = hub.engine();
                let read = cx.background_spawn({
                    let place = place.clone();
                    async move {
                        let Some(engine) = engine else {
                            return Err("Docker isn't running.".to_owned());
                        };
                        let net = overterm_net::Net::new().map_err(|it| it.to_string())?;
                        model_runner::read(&place, &engine, &net).await.map_err(|it| it.message)
                    }
                });
                cx.spawn(async move |this, cx| {
                    let read = read.await;
                    let _ = this.update(cx, |it, cx| {
                        it.extra.place = Some(place);
                        match read {
                            Ok(models) => (it.extra.models, it.extra.models_said) = (models, None),
                            Err(why) => it.extra.models_said = Some(why),
                        }
                        it.make(cx);
                    });
                })
            }
            Section::Apple => {
                let cli = self.apple_cli(cx);
                let read = cx.background_spawn(async move {
                    let cli =
                        cli.ok_or_else(|| "Apple's container isn't on this Mac.".to_owned())?;
                    let words = apple::commands::list();
                    cli.run(&words, None, &[0], Duration::from_secs(10), None, &Cancel::new())
                        .map(|it| apple::containers(it.as_bytes()))
                        .map_err(|it| it.to_string())
                });
                cx.spawn(async move |this, cx| {
                    let read = read.await;
                    let _ = this.update(cx, |it, cx| {
                        match read {
                            Ok(found) => (it.extra.apple, it.extra.apple_said) = (found, None),
                            Err(why) => it.extra.apple_said = Some(why),
                        }
                        it.make(cx);
                    });
                })
            }
            _ => Task::ready(()),
        }
    }

    /// The opened build's steps followed — its log ends with it — and its
    /// detail read; let go when another opens or the detail closes.
    pub(crate) fn follow_build(&mut self, cx: &mut Context<Self>) {
        let wanted = match &self.opened {
            Some(Name::Build(reference)) if self.is_shown => Some(reference.clone()),
            _ => None,
        };
        if wanted.as_deref() == self.extra.build.as_ref().map(|it| it.0.as_str()) {
            return;
        }
        if let Some((cancel, _)) = self.extra.build_task.take() {
            cancel.cancel();
        }
        self.extra.build = None;
        let Some(reference) = wanted else { return };
        let Some(record) = self.extra.builds.iter().find(|it| it.r#ref == reference).cloned()
        else {
            return;
        };
        let Ok(cli) = self.hub.read(cx).cli() else { return };
        self.extra.build = Some((reference.clone(), BuildProgress::default(), None));
        let cancel = Cancel::new();
        let (tells, mut told) = mpsc::unbounded();
        let (asking, short) = (cancel.clone(), record.short_ref());
        let detail_cli = cli.clone();
        let followed = cx.background_spawn(async move {
            let detail = detail_cli.build_detail(&short, &asking);
            let _ = tells.unbounded_send(Heard::Detail(detail.map(Box::new)));
            let feeding = tells.clone();
            let _ = cli.build_log(&short, &asking, move |updates| {
                let _ = feeding.unbounded_send(Heard::Updates(updates));
            });
            let _ = tells.unbounded_send(Heard::End);
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(heard) = told.next().await {
                let kept = this.update(cx, |it, cx| {
                    let Some((of, progress, detail)) = &mut it.extra.build else { return false };
                    if *of != reference {
                        return false;
                    }
                    match heard {
                        Heard::Detail(read) => *detail = read.map(|it| *it),
                        Heard::Updates(updates) => {
                            updates.into_iter().for_each(|it| progress.apply(it))
                        }
                        Heard::End => progress.end(),
                    }
                    cx.notify();
                    true
                });
                if !matches!(kept, Ok(true)) {
                    return;
                }
            }
            followed.await;
        });
        self.extra.build_task = Some((cancel, task));
    }

    /// A build's detail: what it is, then its steps.
    pub(crate) fn build_detail_body(&self, record: &BuildRecord) -> AnyElement {
        let theme = self.theme;
        let fact = |label: &str, value: String| {
            div()
                .flex()
                .gap(px(10.0))
                .py(px(2.0))
                .child(
                    div().flex_none().w(px(96.0)).text_color(theme.text3).child(label.to_owned()),
                )
                .child(div().flex_1().min_w_0().text_color(theme.text).child(value))
        };
        let mut body = div()
            .id("build detail")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .child(fact("Status", record.status.clone()))
            .child(fact("Ref", record.short_ref()))
            .child(fact(
                "Steps",
                format!(
                    "{} of {} · {} cached",
                    record.completed_steps, record.total_steps, record.cached_steps
                ),
            ))
            .children(record.duration().map(|it| fact("Duration", BuildRecord::duration_text(it))));
        let Some((_, progress, detail)) = &self.extra.build else { return body.into_any_element() };
        if let Some(detail) = detail {
            body = body
                .children(detail.dockerfile.clone().map(|it| fact("Dockerfile", it)))
                .children(detail.context.clone().map(|it| fact("Context", it)))
                .children(detail.error.clone().map(|it| fact("Error", it)));
        }
        let now = Time::from_unix(jiff::Timestamp::now().as_millisecond() as f64 / 1000.0);
        body = body.child(div().pt(px(10.0)).pb(px(4.0)).text_color(theme.text3).child("Steps"));
        for step in progress.steps.iter().filter(|it| !it.is_internal()) {
            let state = progress.state_of(step);
            body = body.child(step_line(step.name.clone(), state, step.duration(now), &theme));
        }
        if progress.steps.is_empty() {
            let said = if progress.ended { "No steps in its log." } else { "Reading its log…" };
            body = body.child(div().text_color(theme.text3).child(said));
        }
        body.into_any_element()
    }

    /// What stands in an empty list of a section the page reads itself.
    pub(crate) fn extra_empty(&self) -> Option<(String, String)> {
        let said = match self.section {
            Section::Builds => {
                self.extra.builds_said.clone().map(|it| ("Builds couldn't be read".to_owned(), it))
            }
            Section::Models => match (&self.extra.models_said, &self.extra.place) {
                (Some(why), _) => Some(("The model runner doesn't answer".into(), why.clone())),
                (None, Some(Place::Absent { command })) => Some((
                    "No model runner".into(),
                    command.as_ref().map_or_else(
                        || "This engine has no Docker Model Runner.".to_owned(),
                        |it| format!("This engine has no Docker Model Runner: {it} installs one."),
                    ),
                )),
                (None, Some(Place::Stopped { name, .. })) => Some((
                    "The model runner is stopped".into(),
                    format!("Start {name} on Containers."),
                )),
                (None, Some(Place::Remote)) => Some((
                    "Not read from here".into(),
                    "A remote engine's model runner isn't this computer's.".into(),
                )),
                (None, Some(Place::Desktop)) if self.extra.models.is_none() => Some((
                    "Docker Model Runner is off".into(),
                    "Turn it on in Docker Desktop's settings (Beta features).".into(),
                )),
                _ => None,
            },
            Section::Apple => self
                .extra
                .apple_said
                .clone()
                .map(|it| ("Apple's containers couldn't be read".to_owned(), it)),
            _ => None,
        };
        said.or_else(|| match self.section {
            Section::Builds if self.extra.builds.is_empty() => {
                Some(("No builds".into(), "buildx's history has none yet.".into()))
            }
            _ => None,
        })
    }

    /// The model's endpoints, for its detail.
    pub(crate) fn model_endpoints(&self) -> Option<(String, Option<String>)> {
        model_runner::endpoints(self.extra.place.as_ref()?)
    }
}

enum Heard {
    Detail(Option<Box<BuildDetail>>),
    Updates(Vec<overterm_docker::builds::Update>),
    End,
}

fn step_line(name: String, state: StepState, seconds: f64, theme: &ChromeTheme) -> Div {
    let ink = match state {
        StepState::Failed => color(status::FAILED),
        StepState::Running => color(status::WORKING),
        _ => theme.text,
    };
    div()
        .flex()
        .gap(px(10.0))
        .py(px(2.0))
        .child(div().flex_none().w(px(64.0)).text_color(theme.text3).child(state.name()))
        .child(div().flex_1().min_w_0().truncate().text_color(ink).child(name))
        .child(
            div()
                .flex_none()
                .text_color(theme.text3)
                .font_weight(FontWeight::NORMAL)
                .child(BuildRecord::duration_text(seconds)),
        )
}

impl DockerPage {
    /// Apple's `container <word> <id>` run now, the row busy meanwhile;
    /// what it refused said over the list.
    pub(crate) fn apple_act(&mut self, word: &'static str, id: String, cx: &mut Context<Self>) {
        let Some(cli) = self.apple_cli(cx) else { return };
        let arguments = match word {
            "start" => apple::commands::start(&id),
            "stop" => apple::commands::stop(&id),
            "kill" => apple::commands::kill(&id),
            _ => apple::commands::delete(&id),
        };
        let name = Name::Apple(id.clone());
        self.busy.insert(name.clone());
        cx.notify();
        let done = cx.background_spawn(async move {
            cli.run(&arguments, None, &[0], Duration::from_secs(30), None, &Cancel::new())
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |it, cx| {
                it.busy.remove(&name);
                if let Err(error) = done {
                    it.problem = Some(format!("{} {id}: {error}", capital(word)));
                }
                // Read again at once: the list says what it is now.
                it.extra_reread(cx);
            });
        })
        .detach();
    }

    /// Kill and Remove, asked first.
    pub(crate) fn ask_apple(
        &mut self,
        word: &'static str,
        id: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let (title, line, button) = if word == "kill" {
            (format!("Kill “{id}”?"), "It gets SIGKILL: it can't clean up.", "Kill")
        } else {
            (
                format!("Remove “{id}”?"),
                "A running one is stopped first. Its own files go with it.",
                "Remove",
            )
        };
        let asks = overterm_window::Confirmation {
            title: title.into(),
            scope: Some("Apple's container, on this Mac".into()),
            lines: vec![line.into()],
            button: button.into(),
            is_destructive: true,
            ..overterm_window::Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut gpui::Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.apple_act(word, id, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn extra_reread(&mut self, cx: &mut Context<Self>) {
        self.extra.reading = None;
        self.read_section(cx);
    }
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

impl DockerPage {
    /// A model off the runner's disk, asked first; pulled again when next run.
    pub(crate) fn ask_remove_model(
        &mut self,
        id: String,
        reference: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let asks = overterm_window::Confirmation {
            title: format!("Remove the model “{reference}”?").into(),
            scope: self.scope(cx),
            is_grave: true,
            lines: vec![
                "Its files go from Model Runner's disk; docker model run pulls it again.".into(),
            ],
            button: "Remove".into(),
            is_destructive: true,
            ..overterm_window::Confirmation::default()
        };
        let then =
            move |it: &mut DockerPage, _: &mut gpui::Window, cx: &mut Context<DockerPage>| {
                it.remove_model(id, reference, cx);
            };
        self.ask(Some(overterm_docker::engines::Write::Remove), asks, then, window, cx);
    }

    fn remove_model(&mut self, id: String, reference: String, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let (engine, place) = (hub.engine(), self.extra.place.clone());
        let name = crate::rows::Name::Model(id);
        self.busy.insert(name.clone());
        let removed = cx.background_spawn(async move {
            let (Some(engine), Some(place)) = (engine, place) else {
                return Err("Docker isn't running.".to_owned());
            };
            let net = overterm_net::Net::new().map_err(|it| it.to_string())?;
            model_runner::remove(&place, &engine, &net, &reference).await.map_err(|it| it.message)
        });
        cx.spawn(async move |this, cx| {
            let removed = removed.await;
            let _ = this.update(cx, |it, cx| {
                it.busy.remove(&name);
                if let Err(why) = removed {
                    it.problem = Some(format!("Remove the model: {why}"));
                }
                it.read_section(cx);
                it.make(cx);
            });
        })
        .detach();
    }
}
