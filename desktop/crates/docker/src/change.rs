//! A container changed in place through the engine, as `docker update` and
//! `docker rename` do — nothing goes to a terminal tab: Settings… (`,`, its
//! memory, CPUs and restart policy; `overterm_docker::settings`) and
//! Rename…. Each asks in a sheet that says what the engine would refuse as it
//! is typed; a compose service's container is asked about before a rename.

use gpui::{AppContext as _, Context, Entity, Subscription, Window};
use overterm_docker::commit;
use overterm_docker::models::ContainerSummary;
use overterm_docker::settings::{self, ContainerSettings, HostConfig, RESTARTS};
use overterm_window::Confirmation;

use crate::ask::{Ask, AskEvent};
use crate::page::DockerPage;

/// What the sheet asks for.
pub enum Asking {
    Settings(Box<ContainerSettings>),
    Rename(Box<ContainerSummary>),
    SaveAsImage(Box<ContainerSummary>, Box<commit::Plan>),
    /// New Volume… or New Network…: its kind.
    New(&'static str),
}

pub struct Asked {
    pub sheet: Entity<Ask>,
    pub asking: Asking,
    _hears: Subscription,
}

/// The settings as typed into the sheet.
fn typed(base: &ContainerSettings, sheet: &Ask, cx: &gpui::App) -> ContainerSettings {
    let mut settings = base.clone();
    settings.memory = sheet.text(0, cx);
    settings.cpus = sheet.text(1, cx);
    settings.restart = sheet.chosen().unwrap_or("no").to_owned();
    settings.retries = sheet.text(2, cx).trim().parse().unwrap_or(-1);
    settings
}

impl DockerPage {
    fn open_sheet(&mut self, sheet: Entity<Ask>, asking: Asking, cx: &mut Context<Self>) {
        let _hears = cx.subscribe(&sheet, |this, sheet, event: &AskEvent, cx| match event {
            AskEvent::Changed => this.sheet_changed(&sheet, cx),
            AskEvent::Done => this.sheet_done(cx),
            AskEvent::Cancelled => this.close_sheet(cx),
            AskEvent::Said(field, event) => {
                let _ = this.window.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        });
        self.asked = Some(Asked { sheet, asking, _hears });
        self.sheet_changed_now(cx);
        cx.notify();
    }

    pub fn close_sheet(&mut self, cx: &mut Context<Self>) {
        if self.asked.take().is_some() {
            self.wants_focus = true;
            cx.notify();
        }
    }

    pub(crate) fn sheet_changed(&mut self, _: &Entity<Ask>, cx: &mut Context<Self>) {
        self.sheet_changed_now(cx);
    }

    /// What is wrong with what is typed, said in the sheet.
    fn sheet_changed_now(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else { return };
        let sheet = asked.sheet.clone();
        let prefix = self.command_prefix(cx);
        match &asked.asking {
            Asking::Settings(base) => {
                let settings = typed(base, sheet.read(cx), cx);
                let problem = settings.problem();
                let mut notes: Vec<String> = settings.caution().into_iter().collect();
                if problem.is_none() && settings.changed() {
                    notes.push(settings.line(&prefix));
                }
                sheet.update(cx, |it, cx| {
                    (it.problem, it.notes) = (problem, notes);
                    cx.notify();
                });
            }
            Asking::Rename(container) => {
                let name = sheet.read(cx).text(0, cx);
                let name = name.trim();
                let problem = (name != container.name())
                    .then(|| settings::name_problem(name).map(str::to_owned))
                    .flatten();
                sheet.update(cx, |it, cx| {
                    it.problem = problem;
                    cx.notify();
                });
            }
            Asking::New(kind) => {
                let name = sheet.read(cx).text(0, cx);
                let taken = self.taken_names(kind, cx);
                let problem = (!name.trim().is_empty())
                    .then(|| overterm_docker::prune::refusal(&name, kind, &taken))
                    .flatten();
                sheet.update(cx, |it, cx| {
                    it.problem = problem;
                    cx.notify();
                });
            }
            Asking::SaveAsImage(..) => {
                let reference = sheet.read(cx).text(0, cx);
                let problem = commit::problem(reference.trim()).map(str::to_owned);
                sheet.update(cx, |it, cx| {
                    it.problem = problem;
                    cx.notify();
                });
            }
        }
    }

    fn command_prefix(&self, cx: &gpui::App) -> String {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        overterm_docker::commands::prefix(endpoint.as_ref())
    }

    pub(crate) fn sheet_done(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else { return };
        if asked.sheet.read(cx).problem.is_some() {
            return;
        }
        let sheet = asked.sheet.clone();
        match &asked.asking {
            Asking::Settings(base) => {
                let settings = typed(base, sheet.read(cx), cx);
                self.apply_settings(settings, cx);
            }
            Asking::Rename(container) => {
                let name = sheet.read(cx).text(0, cx).trim().to_owned();
                if name == container.name() {
                    return self.close_sheet(cx);
                }
                let container = (**container).clone();
                self.rename(container, name, cx);
            }
            Asking::New(kind) => {
                let kind = *kind;
                let name = sheet.read(cx).text(0, cx).trim().to_owned();
                let taken = self.taken_names(kind, cx);
                if let Some(why) = overterm_docker::prune::refusal(&name, kind, &taken) {
                    sheet.update(cx, |it, cx| {
                        it.problem = Some(why);
                        cx.notify();
                    });
                    return;
                }
                self.make_new(kind, name, cx);
            }
            Asking::SaveAsImage(container, plan) => {
                let reference = sheet.read(cx).text(0, cx).trim().to_owned();
                let (container, plan) = ((**container).clone(), (**plan).clone());
                self.close_sheet(cx);
                self.save_as_image(container, reference, plan, cx);
            }
        }
    }

    /// Save as Image…: its inspect and its image's env read first, so the
    /// question says what is left out of the image and what can't be.
    pub fn ask_save_as_image(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.hub.read(cx).engine() else { return };
        let (id, image) = (container.id.clone(), container.image_id.clone());
        let image = image.unwrap_or_else(|| container.image.clone());
        let read = cx.background_spawn(async move {
            let detail = futures::executor::block_on(engine.container_detail(&id))?;
            let image_env =
                futures::executor::block_on(engine.image_env(&image)).unwrap_or_default();
            Ok::<_, overterm_docker::engine::DockerError>((detail, image_env))
        });
        let handle = window.window_handle();
        cx.spawn(async move |page, cx| {
            let read = read.await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = page.update(cx, |it, cx| match read {
                    Err(error) => {
                        let name = container.name();
                        it.problem = Some(format!("Save {name} as an image: {}", error.message));
                        cx.notify();
                    }
                    Ok((detail, image_env)) => {
                        let plan = commit::plan(&container, &detail, &image_env);
                        it.save_sheet(container, plan, window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn save_sheet(
        &mut self,
        container: ContainerSummary,
        plan: commit::Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme;
        let title = format!("Save “{}” as an Image", container.name());
        let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system()).datetime();
        let fields = [("Image", commit::suggested_name(&container.name(), now))];
        let about = commit::explanation(&plan);
        let sheet = cx.new(|cx| {
            let mut sheet = Ask::new(title, &fields, "Save", &theme, window, cx);
            sheet.about = Some(about.into());
            sheet
        });
        self.open_sheet(sheet, Asking::SaveAsImage(Box::new(container), Box::new(plan)), cx);
    }

    /// The commit, said on the page as it goes: its secrets blanked and
    /// Compose's and Testcontainers' labels emptied, committed twice on the
    /// classic image store (`commit_anew`), which keeps the container's own
    /// config in the image too; the new image in Images after.
    fn save_as_image(
        &mut self,
        container: ContainerSummary,
        reference: String,
        plan: commit::Plan,
        cx: &mut Context<Self>,
    ) {
        let hub = self.hub.read(cx);
        let (Some(engine), Some(model)) = (hub.engine(), hub.model().cloned()) else { return };
        let containerd = hub.snapshot.info.as_ref().map(|it| it.containerd_store());
        let (repository, tag) = overterm_docker::image_reference::split(&reference);
        let name = container.name();
        self.refuse(format!("Saving {name} as {repository}:{tag}…"), cx);
        let id = container.id.clone();
        let comment = format!("Saved from {name} by Overterm");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |it| it.subsec_nanos());
        let helper = format!("{name}-saving-{:06x}", stamp & 0x00ff_ffff);
        let (asked, changes) = ((repository.clone(), tag.clone()), plan.changes.clone());
        let saved = cx.background_spawn(async move {
            let name = (asked.0.as_str(), asked.1.as_str());
            // Unknown, it is done twice: right on either store.
            let saved = if changes.is_empty() || containerd == Some(true) {
                futures::executor::block_on(engine.commit(&id, Some(name), &comment, &changes))
            } else {
                futures::executor::block_on(
                    engine.commit_anew(&id, &helper, name, &comment, &changes),
                )
            };
            model.load(overterm_docker::model::Resource::Images);
            saved
        });
        cx.spawn(async move |page, cx| {
            let saved = saved.await;
            let _ = page.update(cx, |it, cx| match saved {
                Ok(id) => {
                    let note = commit::note(&name, &repository, &tag, &id, &plan);
                    it.refuse(note, cx);
                }
                Err(error) => {
                    it.said = None;
                    it.problem = Some(format!("Save {name} as an image: {}", error.message));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Settings… (`,`): the sheet, once its inspect is read.
    pub fn edit_settings(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.hub.read(cx).engine() else { return };
        let info = self.hub.read(cx).snapshot.info.clone();
        let in_use = self.hub.read(cx).usages.get(&container.id).map(|it| it.memory_bytes);
        let id = container.id.clone();
        let read = cx.background_spawn(async move {
            futures::executor::block_on(engine.container(&id)).map_err(|it| it.message)
        });
        let handle = window.window_handle();
        cx.spawn(async move |page, cx| {
            let read = read.await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = page.update(cx, |it, cx| match read {
                    Err(why) => {
                        it.problem = Some(format!("Settings of {}: {why}", container.name()))
                    }
                    Ok(detail) => {
                        let host: Option<HostConfig> =
                            serde_json::from_value(detail["HostConfig"].clone()).ok();
                        let mut settings =
                            ContainerSettings::new(&container, host.as_ref(), info.as_ref());
                        settings.in_use = in_use;
                        it.ask_settings(settings, window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn ask_settings(
        &mut self,
        settings: ContainerSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = [
            ("Memory", settings.memory.clone()),
            ("CPUs", settings.cpus.clone()),
            ("Retries", settings.retries.to_string()),
        ];
        let title = format!("Settings of “{}”", settings.name);
        let theme = self.theme;
        let chosen = RESTARTS.iter().position(|it| *it == settings.restart).unwrap_or(0);
        let sheet = cx.new(|cx| {
            let mut sheet = Ask::new(title, &fields, "Apply", &theme, window, cx);
            sheet.about = Some(
                "Changed in place, as docker update does: an empty limit is none; 512m, 2g; \
                 0.5 of a CPU. Retries count on failure."
                    .into(),
            );
            sheet.choice = Some(("Restart".into(), RESTARTS.to_vec(), chosen));
            sheet
        });
        self.open_sheet(sheet, Asking::Settings(Box::new(settings)), cx);
    }

    /// The sheet's Apply: what the engine refuses said back in the sheet,
    /// which stays open; done, the change said on the page.
    fn apply_settings(&mut self, settings: ContainerSettings, cx: &mut Context<Self>) {
        let Some(change) = settings.update() else { return self.close_sheet(cx) };
        let Some(engine) = self.hub.read(cx).engine() else { return };
        let id = settings.id.clone();
        let sent = cx.background_spawn(async move {
            futures::executor::block_on(engine.update_container(&id, &change))
        });
        cx.spawn(async move |page, cx| {
            let sent = sent.await;
            let _ = page.update(cx, |it, cx| match sent {
                Ok(warnings) => {
                    it.close_sheet(cx);
                    let mut said = format!("{}: {}.", settings.name, settings.summary());
                    if !warnings.is_empty() {
                        said += &format!(" Docker says: {}", warnings.join(" "));
                    }
                    it.refuse(said, cx);
                    if let Some(model) = it.hub.read(cx).model() {
                        model.reload();
                    }
                }
                Err(error) => {
                    if let Some(asked) = &it.asked {
                        asked.sheet.update(cx, |it, cx| {
                            it.problem = Some(error.message);
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }

    /// Rename…: a compose service's container asked about first — Compose
    /// finds it by its labels, and gives the old name back when it makes it
    /// again.
    pub fn ask_rename(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(project), Some(service)) = (
            container.compose_project().map(str::to_owned),
            container.compose_service().map(str::to_owned),
        ) else {
            return self.rename_sheet(container, window, cx);
        };
        let name = container.name();
        let asks = Confirmation {
            title: "Rename a Compose service's container?".into(),
            lines: vec![
                format!(
                    "Compose finds “{name}” by its labels, so {project} still runs it as {service} — \
                     but the next up that makes it again names it as before. For a name that lasts, \
                     set container_name in the compose file."
                )
                .into(),
            ],
            button: "Rename Anyway".into(),
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.rename_sheet(container.clone(), window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// New Volume… or New Network…: its name asked.
    pub(crate) fn new_sheet(
        &mut self,
        kind: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme;
        let (title, about) = if kind == "volume" {
            ("New Volume", "An empty volume called:")
        } else {
            ("New Network", "A bridge network called:")
        };
        let fields = [("Name", String::new())];
        let sheet = cx.new(|cx| {
            let mut sheet = Ask::new(title, &fields, "Make", &theme, window, cx);
            sheet.about = Some(about.into());
            sheet
        });
        self.open_sheet(sheet, Asking::New(kind), cx);
    }

    pub(crate) fn rename_sheet(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme;
        let title = format!("Rename “{}”", container.name());
        let fields = [("Name", container.name())];
        let sheet = cx.new(|cx| {
            let mut sheet = Ask::new(title, &fields, "Rename", &theme, window, cx);
            sheet.about = Some("A new name: letters, digits, “_”, “.” and “-”.".into());
            sheet
        });
        self.open_sheet(sheet, Asking::Rename(Box::new(container)), cx);
    }

    fn rename(&mut self, container: ContainerSummary, name: String, cx: &mut Context<Self>) {
        let Some(model) = self.hub.read(cx).model().cloned() else { return };
        let id = container.id.clone();
        let asked = name.clone();
        let done = cx.background_spawn(async move { model.rename(&id, &asked) });
        cx.spawn(async move |page, cx| {
            let done = done.await;
            let _ = page.update(cx, |it, cx| match done {
                Ok(()) => {
                    it.close_sheet(cx);
                    it.refuse(format!("{} is now {name}.", container.name()), cx);
                }
                Err(error) => {
                    let why = if error.status == 409 && error.message.contains("in use") {
                        format!("Another container is called “{name}”.")
                    } else {
                        error.message
                    };
                    if let Some(asked) = &it.asked {
                        asked.sheet.update(cx, |it, cx| {
                            it.problem = Some(why);
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }
}
