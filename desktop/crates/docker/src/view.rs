//! The page drawn: the sections at the side with the engine under them, the
//! head over the list, what stands in the list's place while the engine
//! doesn't answer, and the detail beside it.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Render, SharedString, Window, div,
    prelude::*, px,
};
use overterm_docker::bytes;
use overterm_docker::database::address::EngineConnection;
use overterm_docker::events::Entry as Event;
use overterm_docker::models::{ContainerSummary, ImageSummary};
use overterm_resource_list::{
    self as resource_list, at_side, beside_side, caption, filter_box, head, side_number, side_row,
    with_detail, words,
};
use overterm_window::{Icon, color, icon, status, tip};

use crate::list::{dotted, tone_color};
use crate::page::{DockerPage, Tab};
use crate::rows::{self, Name, Row, Section, Tone};

const SIDE: f32 = 210.0;

fn picture(section: Section) -> Icon {
    match section {
        Section::Containers => Icon::SHELF,
        Section::Images => Icon::LIST,
        Section::Volumes => Icon::DISK,
        Section::Networks => Icon::BRANCH,
        Section::Builds => Icon::PLAN,
        Section::Models => Icon::DISC,
        Section::Apple => Icon::RING,
    }
}

/// In the middle of a page that has nothing to list.
fn note(
    title: impl Into<SharedString>,
    words: impl Into<SharedString>,
    theme: &overterm_window::ChromeTheme,
) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .p(px(24.0))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title.into()),
        )
        .child(div().max_w(px(520.0)).text_center().text_color(theme.text2).child(words.into()))
}

/// A line of the detail: what, and its value.
fn fact(label: &str, value: impl Into<SharedString>, theme: &overterm_window::ChromeTheme) -> Div {
    div()
        .flex()
        .gap(px(10.0))
        .py(px(2.0))
        .child(div().flex_none().w(px(96.0)).text_color(theme.text3).child(label.to_owned()))
        .child(div().flex_1().min_w_0().text_color(theme.text).child(value.into()))
}

impl DockerPage {
    /// What the side says of the engine, and in what tone.
    pub fn engine_words(&self, cx: &gpui::App) -> (String, Tone) {
        let snapshot = &self.hub.read(cx).snapshot;
        match &snapshot.connection {
            EngineConnection::Off => (
                "Off — Docker is off in Settings, or this run reaches no engine".into(),
                Tone::Stopped,
            ),
            EngineConnection::Connecting => ("Connecting…".into(), Tone::Waiting),
            EngineConnection::Running(version) => {
                let name = snapshot.info.as_ref().and_then(|it| it.operating_system.clone());
                let name = name.unwrap_or_else(|| snapshot.runtime.name().to_owned());
                // Production and read-only are said where the engine is.
                let label = self.guard(cx).and_then(|it| it.label());
                let label = label.map(|it| format!(" · {it}")).unwrap_or_default();
                (format!("{name} · API {version}{label}"), Tone::Running)
            }
            EngineConnection::Down(why) => (why.clone(), Tone::Failed),
        }
    }

    fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let has_apple = self.apple_tool(cx).is_some() || self.section == Section::Apple;
        let shown = Section::ALL.into_iter().filter(|it| *it != Section::Apple || has_apple);
        let sections: Vec<_> = shown.map(|section| self.section_row(section, cx)).collect();
        let (said, tone) = self.engine_words(cx);
        let source = self.hub.read(cx).snapshot.endpoint.as_ref().map(|it| it.source.clone());
        let engine = div()
            .id("engine")
            .role(Role::Group)
            .aria_label(format!("The engine: {said}"))
            .px(px(12.0))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .text_size(px(11.0))
            .child(div().text_color(theme.text3).child("Engine"))
            .child(dotted(said.clone(), tone, theme.text2, &theme))
            .children(source.map(|it| div().text_color(theme.text3).child(it)))
            .tooltip(tip(said, &theme));
        at_side(div(), SIDE)
            .id("sections")
            .h_full()
            .bg(theme.card)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .child(caption("Docker", &theme))
            .children(sections)
            .child(div().flex_1().min_h(px(16.0)))
            .child(engine)
    }

    fn section_row(&self, section: Section, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let is_shown = self.section == section;
        let shade = if is_shown { theme.text } else { theme.text2 };
        let (title, sign) = (section.title(), (section as usize + 1).to_string());
        side_row(title, title, 28.0, theme)
            .when(is_shown, |it| it.bg(theme.row_selected))
            .aria_selected(is_shown)
            .text_color(shade)
            .child(icon(picture(section), px(15.0), shade))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(side_number(sign.clone(), theme))
            .tooltip(tip(format!("{title}  {sign}"), theme))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.go(section, window, cx)),
            )
    }

    /// What the list says of itself, over it.
    pub fn counted(&self, cx: &gpui::App) -> String {
        let snapshot = &self.hub.read(cx).snapshot;
        let filtered = !self.part().filter.trim().is_empty();
        match self.section {
            Section::Containers => {
                let all = snapshot.containers.len();
                let running = snapshot
                    .containers
                    .iter()
                    .filter(|it| it.container_state().has_stats())
                    .count();
                let shown =
                    self.rows().iter().filter(|it| matches!(it, Row::Container { .. })).count();
                let mut said = format!("{} · {running} running", Section::Containers.counted(all));
                if filtered {
                    said = format!("{shown} of {said}");
                }
                said
            }
            section => {
                let shown = self.rows().len();
                let all = match section {
                    Section::Images => snapshot.images.len(),
                    Section::Volumes => snapshot.volumes.len(),
                    Section::Builds => self.extra.builds.len(),
                    Section::Models => self.extra.models.as_ref().map_or(0, |it| it.models.len()),
                    Section::Apple => self.extra.apple.len(),
                    _ => snapshot.networks.len(),
                };
                if filtered {
                    format!("{shown} of {}", section.counted(all))
                } else {
                    section.counted(all)
                }
            }
        }
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let said = div()
            .flex()
            .items_baseline()
            .gap(px(10.0))
            .min_w_0()
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.section.title()),
            )
            .child(div().min_w_0().truncate().text_color(theme.text3).child(self.counted(cx)));
        let filter = filter_box(&self.filter, Icon::SEARCH, &theme).w(px(260.0)).into_any_element();
        let clean = resource_list::choice(
            "clean up",
            "Clean Up",
            "What is unused, listed before it goes  c",
            &theme,
        )
        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            let page = cx.weak_entity();
            let item = |label: &'static str, everything: bool| -> overterm_window::Entry {
                let page = page.clone();
                overterm_window::MenuItem::new(label, move |window, cx| {
                    let _ = page.update(cx, |it, cx| it.clean_up(everything, window, cx));
                })
                .into()
            };
            let entries = vec![item("Clean Up…", false), item("Clean Up Everything Unused…", true)];
            let at = event.position();
            let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        }))
        .into_any_element();
        let keys = words("keys", "?", "The page's keys  ?", &theme).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.shows_keys = true;
                cx.notify();
            },
        ));
        head(said, [clean, filter], keys)
    }

    /// What a key said, or what the engine refused: over the list until the
    /// next.
    fn banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = self.theme;
        let checked = self.hub.read(cx).checked.clone();
        let (words, is_problem) = match (&self.problem, &self.said, checked) {
            (Some(problem), _, _) => (problem.clone(), true),
            (None, Some(said), _) => (said.clone(), false),
            (None, None, Some(checked)) => {
                let is_problem = !checked.starts_with("Nothing to ask");
                (checked, is_problem)
            }
            (None, None, None) => return None,
        };
        let ink = if is_problem { color(status::FAILED) } else { theme.text2 };
        let shut =
            overterm_window::button("put away", Icon::CLOSE, px(18.0), "Put away  Esc", &theme)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    (this.problem, this.said) = (None, None);
                    this.hub.update(cx, |it, _| it.checked = None);
                    cx.notify();
                }));
        Some(
            div()
                .id("banner")
                .role(if is_problem { Role::Alert } else { Role::Status })
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .px(px(20.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(theme.border)
                .child(div().flex_1().min_w_0().text_color(ink).child(words))
                .child(shut),
        )
    }

    fn empty(&self, cx: &gpui::App) -> AnyElement {
        let theme = &self.theme;
        let snapshot = &self.hub.read(cx).snapshot;
        let filtered = !self.part().filter.trim().is_empty();
        let cannot = self.hub.read(cx).cannot.clone();
        let extra = if self.section.is_engines() || filtered { None } else { self.extra_empty() };
        let (title, words): (String, String) = match &snapshot.connection {
            _ if let Some(said) = extra => said,
            _ if self.section == Section::Apple => (
                "No Apple containers".into(),
                "Apple's container has none: container run makes one.".into(),
            ),
            _ if let Some(cannot) = cannot => ("Docker isn't reached".into(), cannot),
            EngineConnection::Off => (
                "Docker isn't reached".into(),
                "Docker is off in Settings ▸ Docker, or this run reaches no engine.".into(),
            ),
            EngineConnection::Connecting => {
                ("Connecting…".into(), "The engine is asked for its containers.".into())
            }
            EngineConnection::Down(why) => ("The engine doesn't answer".into(), why.clone()),
            EngineConnection::Running(_) if filtered => (
                "Nothing has that".into(),
                "The filter leaves out every row: Esc in it empties it.".into(),
            ),
            EngineConnection::Running(_) => (
                format!("No {}", self.section.title().to_lowercase()),
                "The engine has none.".into(),
            ),
        };
        note(title, words, theme).into_any_element()
    }

    pub(crate) fn detail(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let opened = self.opened.clone()?;
        let theme = self.theme;
        let snapshot = &self.hub.read(cx).snapshot;
        let (title, body): (String, AnyElement) = match &opened {
            Name::Container(id) => {
                let container = snapshot.containers.iter().find(|it| it.id == *id)?.clone();
                let body = match self.tab {
                    Tab::Overview | Tab::Vulnerabilities | Tab::Services | Tab::Graph => {
                        let stale = self.stale_line(&container, cx);
                        self.container_overview(&container, stale, cx)
                    }
                    Tab::Logs => self.logs_tab(cx),
                    Tab::Terminal => self.terminal_tab(&container, cx),
                    Tab::Inspect => self.inspect_tab(cx),
                    Tab::Files => self.files_tab(cx),
                    Tab::Events => self.events_tab(&container, cx),
                };
                (container.name(), body)
            }
            Name::Image(id) => {
                let image = snapshot.images.iter().find(|it| it.id == *id)?.clone();
                let body = match self.tab {
                    Tab::Vulnerabilities => self.scout_tab(&image, cx),
                    _ => self.image_overview(&image, cx),
                };
                (rows::image_name(&image), body)
            }
            Name::Volume(name) => {
                let volume = snapshot.volumes.iter().find(|it| it.name == *name)?;
                let body = div()
                    .p(px(12.0))
                    .child(fact("Driver", volume.driver.clone(), &theme))
                    .child(fact("Mountpoint", volume.mountpoint.clone(), &theme))
                    .children(
                        volume.compose_project().map(|it| fact("Project", it.to_owned(), &theme)),
                    )
                    .children(volume.created_at.clone().map(|it| fact("Created", it, &theme)))
                    .into_any_element();
                (volume.name.clone(), body)
            }
            Name::Network(id) => {
                let network = snapshot.networks.iter().find(|it| it.id == *id)?;
                let body = div()
                    .p(px(12.0))
                    .child(fact("Driver", network.driver.clone().unwrap_or_default(), &theme))
                    .child(fact("Scope", network.scope.clone().unwrap_or_default(), &theme))
                    .children(network.subnet().map(|it| fact("Subnet", it.to_owned(), &theme)))
                    .child(fact(
                        "Internal",
                        if network.internal == Some(true) { "yes" } else { "no" },
                        &theme,
                    ))
                    .into_any_element();
                (network.name.clone(), body)
            }
            Name::Build(reference) => {
                let record = self.extra.builds.iter().find(|it| it.r#ref == *reference)?.clone();
                (record.name.clone(), self.build_detail_body(&record))
            }
            Name::Model(id) => {
                let contents = self.extra.models.as_ref()?;
                let model = contents.models.iter().find(|it| it.id == *id)?;
                let loaded = contents.running.iter().any(|it| it.runs(model));
                let endpoints = self.model_endpoints();
                let body = div()
                    .p(px(12.0))
                    .child(fact("Reference", model.reference(), &theme))
                    .child(fact("ID", model.short_id(), &theme))
                    .child(fact("Model", model.summary(), &theme))
                    .child(fact("State", if loaded { "loaded" } else { "on disk" }, &theme))
                    .child(fact("Created", rows::date(model.created), &theme))
                    .children(endpoints.clone().map(|it| fact("From a container", it.0, &theme)))
                    .children(endpoints.and_then(|it| it.1).map(|it| fact("From here", it, &theme)))
                    .into_any_element();
                (model.name(), body)
            }
            Name::Apple(id) => {
                let container = self.extra.apple.iter().find(|it| it.id == *id)?;
                let ports: Vec<String> =
                    container.ports.iter().map(overterm_docker::apple::Port::label).collect();
                let body = div()
                    .p(px(12.0))
                    .child(fact("State", container.state.word(), &theme))
                    .child(fact("Image", container.image.clone(), &theme))
                    .children(container.address().map(|it| fact("Address", it.to_owned(), &theme)))
                    .children((!ports.is_empty()).then(|| fact("Ports", ports.join(", "), &theme)))
                    .children(
                        (!container.command.is_empty())
                            .then(|| fact("Command", container.command.join(" "), &theme)),
                    )
                    .children(container.platform.clone().map(|it| fact("Platform", it, &theme)))
                    .into_any_element();
                (container.id.clone(), body)
            }
            Name::Group(_) => {
                let project = self.opened_project(cx)?;
                let body = self.project_body(&project, cx);
                (project.name.clone(), body)
            }
        };
        let is_container = matches!(opened, Name::Container(_));
        let project = crate::page::project_of(&opened);
        let is_image = matches!(opened, Name::Image(_));
        let tab = |id: &'static str, tab: Tab, sign: &str, cx: &mut Context<Self>| {
            let is_on = self.tab == tab;
            let help = if sign.is_empty() { id.to_owned() } else { format!("{id}  {sign}") };
            words(id, id, help, &theme)
                .aria_selected(is_on)
                .when(is_on, |it| it.bg(theme.row_selected).text_color(theme.text))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tab(tab, cx)))
        };
        let tabs = is_container.then(|| {
            div()
                .flex()
                .gap(px(4.0))
                .child(tab("Overview", Tab::Overview, "i", cx))
                .child(tab("Logs", Tab::Logs, "l", cx))
                .child(tab("Terminal", Tab::Terminal, "e", cx))
                .child(tab("Files", Tab::Files, "f", cx))
                .child(tab("Inspect", Tab::Inspect, "y", cx))
                .child(tab("Events", Tab::Events, "", cx))
        });
        let tabs = tabs.or_else(|| {
            project.filter(|(_, planned)| !planned).map(|_| {
                div()
                    .flex()
                    .gap(px(4.0))
                    .child(tab("Logs", Tab::Logs, "l", cx))
                    .child(tab("Services", Tab::Services, "", cx))
                    .child(tab("Graph", Tab::Graph, "", cx))
                    .child(tab("Events", Tab::Events, "", cx))
            })
        });
        let tabs = tabs.or_else(|| {
            is_image.then(|| {
                div().flex().gap(px(4.0)).child(tab("Overview", Tab::Overview, "i", cx)).child(tab(
                    "Vulnerabilities",
                    Tab::Vulnerabilities,
                    "v",
                    cx,
                ))
            })
        });
        let shut =
            overterm_window::button("close detail", Icon::CLOSE, px(20.0), "Close  Esc", &theme)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    if this.alone {
                        this.shut_slot(window, cx);
                    } else {
                        this.close_detail(cx);
                    }
                }));
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title),
            )
            .children(tabs)
            .child(shut);
        Some(
            div()
                .id("detail")
                .role(Role::Group)
                .aria_label("The detail")
                .size_full()
                .flex()
                .flex_col()
                .child(top)
                .child(div().flex_1().min_h_0().child(body))
                .into_any_element(),
        )
    }

    /// An image: what it is, who uses it, and where its tags stand with their
    /// registries.
    fn image_overview(&self, image: &ImageSummary, cx: &gpui::App) -> AnyElement {
        let theme = self.theme;
        let snapshot = &self.hub.read(cx).snapshot;
        let users = snapshot
            .containers
            .iter()
            .filter(|it| it.image_id.as_deref() == Some(image.id.as_str()));
        let users: Vec<String> = users.map(ContainerSummary::name).collect();
        let mut body = div()
            .id("image overview")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .child(fact("Tags", image.tags().join(", "), &theme))
            .child(fact("ID", rows::short(&image.id), &theme))
            .child(fact("Size", bytes::string(image.size, false), &theme))
            .child(fact("Created", rows::date(image.created), &theme))
            .child(fact(
                "Used by",
                if users.is_empty() { "—".into() } else { users.join(", ") },
                &theme,
            ));
        let tags = image.tags();
        if !tags.is_empty() {
            body = body
                .child(div().pt(px(10.0)).pb(px(4.0)).text_color(theme.text3).child("Registry"));
        }
        for tag in tags {
            let (said, digests) = crate::updates::registry_line(&tag, self, cx);
            body = body.child(
                div()
                    .debug_selector({
                        let tag = tag.clone();
                        move || format!("docker.image.registry.{tag}")
                    })
                    .py(px(2.0))
                    .child(div().text_color(theme.text).child(tag.clone()))
                    .child(div().text_color(theme.text2).child(said))
                    .children(digests.filter(|it| !it.is_empty()).map(|it| {
                        div()
                            .font_family(overterm_fonts::TEXT)
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(it)
                    })),
            );
        }
        body.into_any_element()
    }

    fn container_overview(
        &self,
        container: &ContainerSummary,
        stale: Option<String>,
        cx: &gpui::App,
    ) -> AnyElement {
        let theme = self.theme;
        let made = self.made(cx);
        let tone = Tone::of(container);
        let ink = if tone == Tone::Failed { tone_color(tone, &theme) } else { theme.text };
        let usage = made.usage(&container.id).cloned();
        let ports = rows::ports(container, made.remote_host.as_deref());
        div()
            .id("overview")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .child(div().pb(px(6.0)).child(dotted(container.status.clone(), tone, ink, &theme)))
            .children(stale.map(|it| {
                div()
                    .id("stale")
                    .pb(px(6.0))
                    .text_color(theme.orange_text)
                    .child(it)
                    .tooltip(tip("Built before the newest commits or edits under its build folder; a commit may not touch what the image holds", &theme))
            }))
            .child(fact("Image", container.image.clone(), &theme))
            .child(fact("ID", container.short_id(), &theme))
            .children(container.command.clone().map(|it| fact("Command", it, &theme)))
            .child(fact("Created", rows::date(container.created), &theme))
            .children((!ports.is_empty()).then(|| fact("Ports", ports, &theme)))
            .children(container.compose_project().map(|it| fact("Project", it.to_owned(), &theme)))
            .children(container.compose_service().map(|it| fact("Service", it.to_owned(), &theme)))
            .children(
                container.compose_working_dir().map(|it| fact("Folder", it.to_owned(), &theme)),
            )
            .children(container.health_status().map(|it| fact("Health", it, &theme)))
            .children(usage.map(|it| {
                let memory = if it.memory_limit > 0 {
                    format!("{} of {}", it.memory_label(), bytes::string(it.memory_limit, true))
                } else {
                    it.memory_label()
                };
                div()
                    .child(fact("CPU", it.cpu_label(), &theme))
                    .child(fact("Memory", memory, &theme))
            }))
            .into_any_element()
    }

    fn events_tab(&self, container: &ContainerSummary, cx: &gpui::App) -> AnyElement {
        let events = self.hub.read(cx).events.of_container(&container.id);
        self.events_list(events)
    }

    /// What the engine said, newest last: a container's, or a project's.
    pub(crate) fn events_list(&self, events: Vec<Event>) -> AnyElement {
        let theme = self.theme;
        if events.is_empty() {
            let words = "Nothing yet: what the engine says of it from now on — started, died, \
                         health changed — is kept here while Overterm runs.";
            return div().p(px(12.0)).text_color(theme.text3).child(words).into_any_element();
        }
        let line = |event: &Event| {
            let ink = if event.failed() { color(status::FAILED) } else { theme.text };
            let time = event.time.strftime("%H:%M:%S").to_string();
            div()
                .flex()
                .gap(px(10.0))
                .py(px(2.0))
                .child(div().flex_none().w(px(64.0)).text_color(theme.text3).child(time))
                .child(div().flex_1().min_w_0().text_color(ink).child(event.summary.clone()))
        };
        div()
            .id("events")
            .role(Role::List)
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .children(events.iter().map(line))
            .into_any_element()
    }
}

impl Render for DockerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.alone {
            return self.render_alone(window, cx);
        }
        let theme = self.theme;
        if std::mem::take(&mut self.wants_focus) {
            window.focus(&self.focus, cx);
        }
        let line = || div().flex_none().bg(theme.border);
        let empty = self.empty(cx);
        let list = resource_list::list(self, "docker", Some(empty), window, cx);
        let shown = self.detail(cx);
        let list =
            with_detail(self, |it| &mut it.pane, div().size_full().child(list), shown, &theme, cx);
        let banner = self.banner(cx);
        let body = beside_side(div())
            .flex()
            .flex_col()
            .h_full()
            .child(self.head(cx))
            .child(line().h(px(1.0)).w_full())
            .children(banner)
            .child(div().flex_1().min_h_0().child(list));
        div()
            .id("docker page")
            .track_focus(&self.focus)
            .key_context("Docker")
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(Self::copy))
            .relative()
            .size_full()
            .flex()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0))
            .child(self.side(cx))
            .child(line().w(px(1.0)).h_full())
            .child(body)
            .children(self.shows_keys.then(|| self.sheet(cx)))
            .children(self.bar.as_ref().map(|(bar, _)| bar.clone()))
            .children(self.asked.as_ref().map(|it| it.sheet.clone()))
            .into_any_element()
    }
}
