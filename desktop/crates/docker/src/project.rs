//! A compose project's detail, on the page and in the right slot alike: where
//! it runs from and how much of it runs, then its services' logs merged by
//! time (`Logs`), each service with its verbs and its containers
//! (`Services`), its services as a graph of what waits for what (`Graph`,
//! `graph`), and what the engine said of it (`Events`). Before it runs,
//! its services as its compose files say them.
//!
//! - **Its logs are followed only while that tab shows** on a page on screen
//!   (`DockerPage::follow_logs`), a service that starts later too.
//! - **A service's verbs are the page's**: rebuilt, pulled or run once in a
//!   tab in the project's folder; restarted through the engine, asked as a
//!   restart is; asked first on production, refused on a read-only engine.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, Window, div,
    prelude::*, px,
};
use overterm_docker::compose::{ComposeProject, ComposeService};
use overterm_docker::engine::ContainerAction;
use overterm_docker::engines::Write;
use overterm_resource_list::words;
use overterm_window::{color, status, tip};

use crate::list::dotted;
use crate::page::{DockerPage, Tab};
use crate::panel::Typed;
use crate::rows::{Name, Tone};
use crate::verbs::{Does, Verb, verb};

/// The line under a project's name: where it runs from, and how much of it.
pub fn subtitle(project: &ComposeProject, home: Option<&str>) -> String {
    let folder = project.working_dir.as_deref().map(|it| match home {
        Some(home) if it == home => "~".to_owned(),
        Some(home) if it.starts_with(&format!("{home}/")) => format!("~{}", &it[home.len()..]),
        _ => it.to_owned(),
    });
    let count = project.services.len();
    let state = if project.planned {
        format!("not created: {count} service{}", if count == 1 { "" } else { "s" })
    } else {
        format!("{} of {} running", project.running(), project.expected())
    };
    folder.into_iter().chain([state]).collect::<Vec<_>>().join("  —  ")
}

impl DockerPage {
    /// The detail's body: the line under its name, then its tab.
    pub(crate) fn project_body(
        &self,
        project: &ComposeProject,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let home = self.hub.read(cx).home().map(|it| it.to_string_lossy().into_owned());
        let head = div()
            .flex_none()
            .px(px(12.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(theme.text2)
            .truncate()
            .child(subtitle(project, home.as_deref()));
        let problem = project.planned.then(|| self.plan_problem.clone()).flatten().map(|it| {
            div()
                .id("plan problem")
                .px(px(12.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .text_color(color(status::FAILED))
                .child(it)
                .tooltip(tip(
                    "What docker compose config said; the services are from the last time it could read the file",
                    &theme,
                ))
        });
        let body = if project.planned {
            self.planned_services(project)
        } else {
            match self.tab {
                Tab::Logs => self.logs_tab(cx),
                Tab::Graph => self.graph_tab(project, cx),
                Tab::Events => {
                    let events = self.hub.read(cx).events.of_project(&project.name);
                    self.events_list(events)
                }
                _ => self.services_tab(project, cx),
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .children(problem)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// Before it runs: its services as Compose will make them.
    fn planned_services(&self, project: &ComposeProject) -> AnyElement {
        let theme = self.theme;
        let row = |service: &ComposeService| {
            let spec = service.spec.as_ref();
            let image = spec.and_then(|it| it.image.clone()).unwrap_or_default();
            let summary = spec.map(|it| it.summary(project.working_dir.as_deref(), None));
            div()
                .flex()
                .flex_col()
                .py(px(3.0))
                .child(dotted(service.name.clone(), Tone::Stopped, theme.text, &theme))
                .child(
                    div()
                        .pl(px(13.0))
                        .text_size(px(11.0))
                        .text_color(theme.text3)
                        .child(summary.filter(|it| !it.is_empty()).unwrap_or(image)),
                )
        };
        div()
            .id("planned services")
            .role(Role::List)
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .children(project.services.iter().map(row))
            .into_any_element()
    }

    /// Each service with its verbs — on its header and in its right-click
    /// menu —, what Watch watches, what it starts after, its image older
    /// than its code, its containers under it.
    fn services_tab(&self, project: &ComposeProject, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let facts = self.facts_of(project, cx);
        let mut drawn = Vec::new();
        for (at, service) in project.services.iter().enumerate() {
            let verbs = self.service_verbs(project, service, cx);
            let watched = facts.as_ref().is_some_and(|it| it.watched.contains(&service.name));
            let buttons = ["Rebuild", "Restart", "Show Its Logs"].map(|title| {
                let found = verbs.iter().find(|it| it.title.starts_with(title)).cloned();
                found.map(|found| {
                    let label = match title {
                        "Show Its Logs" => "Logs",
                        other => other,
                    };
                    let help = found.refused.clone().unwrap_or_else(|| found.title.clone());
                    let refused = found.refused.is_some();
                    let does = found.does.clone();
                    words(
                        format!("docker.service.{}.{}", service.name, label.to_lowercase()),
                        label,
                        help,
                        &theme,
                    )
                    .when(refused, |it| it.text_color(theme.text3))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            if !refused {
                                this.run(does.clone(), window, cx);
                            }
                        },
                    ))
                })
            });
            let menu = verbs.clone();
            let header = div()
                .id(("docker service", at))
                .role(Role::Group)
                .aria_label(format!("docker.service.{}", service.name))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(service.name.clone()),
                )
                .when(watched, |it| {
                    it.child(
                        div()
                            .id(("watched", at))
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child("watched")
                            .tooltip(tip(
                                "develop.watch: Watch syncs or rebuilds it as its files change",
                                &theme,
                            )),
                    )
                })
                .when(!service.depends_on.is_empty(), |it| {
                    it.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(format!("after {}", service.depends_on.join(", "))),
                    )
                })
                .child(div().flex_1())
                .children(buttons.into_iter().flatten())
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        let entries = this.menu_of(menu.clone(), cx);
                        let at = event.position;
                        let _ =
                            this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
                    }),
                );
            let lasting = service.containers.iter().find(|it| !it.is_one_off());
            let stale = lasting.and_then(|it| self.stale_line(it, cx)).map(|it| {
                div()
                    .id(("stale", at))
                    .text_size(px(11.0))
                    .text_color(theme.orange_text)
                    .child(it)
                    .tooltip(tip("Built before the newest commits or edits under its build folder; a commit may not touch what the image holds", &theme))
            });
            let containers = service.containers.iter().map(|container| {
                let id = container.id.clone();
                div()
                    .id(format!("docker.project.container.{}", container.id))
                    .role(Role::Button)
                    .flex()
                    .gap(px(8.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|it| it.bg(theme.row_hovered))
                    .child(dotted(container.name(), Tone::of(container), theme.text, &theme))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(container.status.clone()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_detail(Name::Container(id.clone()), cx);
                    }))
            });
            drawn.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .pb(px(8.0))
                    .child(header)
                    .children(stale)
                    .children(containers)
                    .into_any_element(),
            );
        }
        let problem = facts.and_then(|it| it.problem).map(|it| {
            div()
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(format!("Compose couldn't read its files: {it}"))
                .into_any_element()
        });
        div()
            .id("services")
            .role(Role::List)
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .children(drawn)
            .children(problem)
            .into_any_element()
    }

    /// A service of a project Compose has made: rebuilt and started, run
    /// once, pulled, its logs followed — in a tab in the project's folder;
    /// restarted here, through the engine, as the project's Restart is; its
    /// logs shown in the project's Logs tab, narrowed to it.
    pub(crate) fn service_verbs(
        &self,
        project: &ComposeProject,
        service: &ComposeService,
        cx: &gpui::App,
    ) -> Vec<Verb> {
        let lasting: Vec<_> =
            service.containers.iter().filter(|it| !it.is_one_off()).cloned().collect();
        let never = service.containers.is_empty().then_some("Nothing of it has run yet.");
        let not_made = lasting.is_empty().then_some("Compose hasn't made it yet.");
        let name = service.name.clone();
        let compose = |title: &str, verb_word: &'static str| {
            verb(title, None, Does::Service(project.clone(), name.clone(), verb_word))
        };
        let verbs = vec![
            compose("Rebuild and Start in a Tab", "up -d --build"),
            verb("Restart", None, Does::Act(ContainerAction::Restart, lasting)).refused(not_made),
            verb("Show Its Logs", None, Does::ShowLogs(project.name.clone(), name.clone()))
                .refused(never),
            compose("Follow Logs in a Tab", "logs -f --tail 100").refused(never),
            compose("Pull in a Tab", "pull"),
            compose("Run a One-Off in a Tab", "run --rm"),
            verb("Copy Name", None, Does::Copy(name.clone())).apart(),
        ];
        self.read_only(verbs, cx)
    }

    /// A service's compose verb, typed into a tab in the project's folder:
    /// a pull, a one-off and a rebuild asked first on production, as Pull
    /// is; none of them on a read-only engine; its logs always.
    pub(crate) fn service_compose(
        &mut self,
        project: &ComposeProject,
        service: &str,
        verb_word: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let services = [service.to_owned()];
        let line = self.compose_line(project, verb_word, &services, &[], cx);
        let typed = Typed { line, folder: project.working_dir.clone().map(Into::into) };
        if verb_word.starts_with("logs") {
            return self.type_line(typed, window, cx);
        }
        if self.refused_read_only(cx) {
            return;
        }
        let what = match verb_word {
            "pull" => "Pull",
            "run --rm" => "Run",
            _ => "Rebuild",
        };
        let (title, detail) = self.guarded_words(what, &format!("“{service}”"), cx);
        let go = move |it: &mut DockerPage, window: &mut Window, cx: &mut Context<DockerPage>| {
            it.type_line(typed, window, cx);
        };
        self.guarded(Write::Change, (title, detail, what), go, window, cx);
    }

    /// The project's Logs tab, narrowed to the service.
    pub(crate) fn show_service_logs(
        &mut self,
        project: &str,
        service: String,
        cx: &mut Context<Self>,
    ) {
        self.open_detail(Name::Group(format!("project:{project}")), cx);
        self.set_tab(Tab::Logs, cx);
        self.logs.pane.update(cx, |it, cx| it.set_source(Some(service), cx));
    }
}
