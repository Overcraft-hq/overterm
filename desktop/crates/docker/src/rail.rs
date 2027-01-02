//! The rail's Docker panel: the tab in front's checkout's stack first — its
//! compose projects and their containers, or the stack before it runs, with
//! Up — then what else runs, and what went wrong elsewhere while watched. A
//! container or a project pressed opens in the right slot ([`crate::slot`]);
//! a project's chevron, or ← →, folds it.
//!
//! - **It reads only while it is on screen**, through the slot's page: the
//!   engine's list and the checkout's compose files, nothing of its own.
//! - **Its verbs are the page's**, from the same list, asked first where the
//!   page asks.

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, ScrollHandle, SharedString, Subscription, Task, WeakEntity,
    Window, div, prelude::*, px,
};
use overterm_docker::attention;
use overterm_docker::compose::{self, ComposeProject};
use overterm_docker::database::address::EngineConnection;
use overterm_docker::elsewhere::{self, Failures};
use overterm_docker::models::ContainerSummary;
use overterm_docker::worktree_stacks::{self, Kind};
use overterm_window::{
    About, ChromeTheme, Front, Icon, Panel, Stands, Workspace, button, color, panel_header, status,
    tip,
};

use crate::hub::Docker;
use crate::list::{dotted, tone_color};
use crate::page::DockerPage;
use crate::panel::DOCKER;
use crate::rows::{Name, Tone};
use crate::slot::SLOT;

pub static RAIL: About = About {
    id: "docker-panel",
    // The page is "Docker" in the menus.
    name: "Docker Panel",
    icon: Icon::DOCKER,
    key: None,
    stands: Stands::Beside,
    commands: &[],
};

/// The test runs' one row.
const TEST_RUNS: &str = "tests";

/// The panel as a window has it.
#[derive(Clone)]
pub struct DockerRail(pub(crate) Entity<Rail>);

impl DockerRail {
    /// The checkout in front and its stack, while the panel shows it: the project that
    /// runs, else the one its files say. Nothing is read for it.
    pub fn stack(&self, cx: &App) -> Option<(PathBuf, ComposeProject)> {
        let rail = self.0.read(cx);
        let page = rail.page.read(cx);
        let checkout = page.checkout.clone().filter(|_| rail.is_shown)?;
        let projects = &rail.hub.read(cx).snapshot.projects;
        let runs = compose::projects_in(projects, &checkout.to_string_lossy()).into_iter().next();
        let project = runs.or(page.planned.as_ref())?.clone();
        Some((checkout, project))
    }
}

impl Panel for DockerRail {
    fn about(&self) -> &'static About {
        &RAIL
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        let (page, directory) = (self.0.read(cx).page.clone(), front.directory.clone());
        page.update(cx, |it, cx| it.look_at_folder(directory, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }

    /// Its lines as a scenario reads them: a heading, a row the keyboard
    /// stands on as `docker.panel.<id>` (filled while the slot shows it), a
    /// worktree's stack as `docker.worktree.<name>`.
    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        use overterm_e2e::Node;
        let rail = self.0.read(cx);
        let page = rail.page.read(cx);
        let picked = page.is_shown.then(|| page.picked()).flatten();
        let mut nodes = Vec::new();
        for item in rail.items(cx) {
            let node = match &item {
                Item::Heading(title) => Node::new("heading").text(title),
                Item::Stack(row) => Node::new("row")
                    .id(&format!("docker.worktree.{}", row.worktree.name))
                    .text(&format!("{}, {}", row.worktree.name, row.state)),
                Item::Nothing => Node::new("note").text("No compose project runs here."),
                _ => {
                    let Some(id) = item.id() else { continue };
                    let text = match &item {
                        Item::Project { project, .. } | Item::Planned { project, .. } => {
                            project.name.clone()
                        }
                        Item::Container { container, failed, .. } => match failed {
                            Some(why) => format!("{}, {why}", container.name()),
                            None => container.name(),
                        },
                        _ => "Testcontainers".to_owned(),
                    };
                    let mut node = Node::new("row").id(&format!("docker.panel.{id}")).text(&text);
                    if picked == Some(id.as_str()) {
                        node = node.state("selected");
                    }
                    node
                }
            };
            nodes.push(node);
        }
        nodes
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        let wanted = id.strip_prefix("docker.panel.")?;
        self.0.update(cx, |it, cx| {
            let items = it.items(cx);
            let item = items.iter().find(|item| item.id().as_deref() == Some(wanted))?;
            it.press(item, window, cx);
            Some(Ok(()))
        })
    }
}

/// One line of the panel, in the order drawn.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Heading(&'static str),
    Project {
        project: ComposeProject,
        is_folded: bool,
    },
    /// The checkout's stack before it runs.
    Planned {
        project: ComposeProject,
        is_folded: bool,
    },
    /// What Compose would make of the plan.
    Service {
        name: String,
        image: String,
    },
    Container {
        container: Box<ContainerSummary>,
        in_project: bool,
        failed: Option<String>,
    },
    /// No project here, before it runs or since.
    Nothing,
    /// A worktree of the checkout's repository, with its stack (DOCK-N1).
    Stack(Box<worktree_stacks::Row>),
    TestRuns {
        running: usize,
        runs: usize,
    },
}

impl Item {
    /// What the keyboard can stand on, by the id it stands on it by.
    pub(crate) fn id(&self) -> Option<String> {
        match self {
            Item::Project { project, .. } => Some(format!("project:{}", project.name)),
            Item::Planned { project, .. } => Some(format!("planned:{}", project.name)),
            Item::Container { container, .. } => Some(container.id.clone()),
            Item::TestRuns { .. } => Some(TEST_RUNS.to_owned()),
            Item::Heading(_) | Item::Service { .. } | Item::Nothing | Item::Stack(_) => None,
        }
    }

    /// The page's name for it, for its verbs.
    fn name(&self) -> Option<Name> {
        match self {
            Item::Container { container, .. } => Some(Name::Container(container.id.clone())),
            Item::Project { .. } | Item::Planned { .. } => self.id().map(Name::Group),
            _ => None,
        }
    }
}

/// What the panel lists, from what the engine and the checkout's files say.
pub(crate) struct Seen<'a> {
    pub containers: &'a [ContainerSummary],
    pub projects: &'a [ComposeProject],
    pub runs: &'a [overterm_docker::testcontainers::Session],
    pub checkout: Option<&'a str>,
    pub planned: Option<&'a ComposeProject>,
    pub folded: &'a HashSet<String>,
    pub failures: &'a Failures,
    pub show_all: bool,
    /// The repository's worktrees' stacks, when it has two or more.
    pub stacks: &'a [worktree_stacks::Row],
}

/// The panel's lines. Pure.
pub(crate) fn items(seen: &Seen) -> Vec<Item> {
    let mut items = vec![Item::Heading("This checkout")];
    let here = seen.checkout.map(|it| compose::projects_in(seen.projects, it)).unwrap_or_default();
    let mut mine = BTreeSet::new();
    for project in &here {
        let id = format!("project:{}", project.name);
        let is_folded = seen.folded.contains(&id);
        items.push(Item::Project { project: (*project).clone(), is_folded });
        for container in project.containers() {
            mine.insert(container.id.as_str());
            if !is_folded {
                let container = container.clone();
                items.push(Item::Container {
                    container: Box::new(container),
                    in_project: true,
                    failed: None,
                });
            }
        }
    }
    let planned =
        seen.planned.filter(|plan| !seen.projects.iter().any(|it| compose::replaces(it, plan)));
    if let Some(plan) = planned {
        let is_folded = seen.folded.contains(&format!("planned:{}", plan.name));
        items.push(Item::Planned { project: plan.clone(), is_folded });
        if !is_folded {
            items.extend(plan.services.iter().map(|it| Item::Service {
                name: it.name.clone(),
                image: it.spec.as_ref().and_then(|it| it.image.clone()).unwrap_or_default(),
            }));
        }
    }
    if here.is_empty() && planned.is_none() {
        items.push(Item::Nothing);
    }
    if seen.stacks.len() > 1 {
        items.push(Item::Heading("Worktrees"));
        items.extend(seen.stacks.iter().cloned().map(Box::new).map(Item::Stack));
    }
    let others = elsewhere::elsewhere(seen.containers, &mine, seen.failures, seen.show_all);
    let runs = if seen.show_all { seen.runs } else { &[] };
    if !others.is_empty() || !runs.is_empty() {
        let failing = others.iter().any(|it| seen.failures.shows(&it.id));
        items.push(Item::Heading(elsewhere::title(seen.show_all, failing)));
        for container in others {
            let failed = seen.failures.shows(&container.id).then(|| {
                attention::trouble(container, None)
                    .map_or_else(|| "failed".to_owned(), |it| it.detail())
            });
            items.push(Item::Container {
                container: Box::new(container.clone()),
                in_project: false,
                failed,
            });
        }
        if !runs.is_empty() {
            let running = runs.iter().map(|it| it.running()).sum();
            items.push(Item::TestRuns { running, runs: runs.len() });
        }
    }
    items
}

/// A worktree's stack before anything of it runs, as an Up takes it: its
/// folder, the files there read when it goes up.
fn checkout_stack(folder: &str) -> ComposeProject {
    let name = folder.rsplit(['/', '\\']).find(|it| !it.is_empty()).unwrap_or(folder);
    ComposeProject {
        name: name.to_owned(),
        working_dir: Some(folder.to_owned()),
        config_files: Vec::new(),
        services: Vec::new(),
        planned: true,
    }
}

/// ↑↓ from `from` in `rows`: the first or last when it stands on none.
pub(crate) fn moved(from: Option<&str>, by: isize, rows: &[String]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let at = from.and_then(|it| rows.iter().position(|row| row == it));
    let last = rows.len() as isize - 1;
    let to = match at {
        Some(at) => (at as isize + by).clamp(0, last),
        None if by < 0 => last,
        None => 0,
    };
    rows.get(to as usize).cloned()
}

pub struct Rail {
    /// The slot's: what the panel reads, and where a container opens.
    pub(crate) page: Entity<DockerPage>,
    hub: Entity<Docker>,
    workspace: WeakEntity<Workspace>,
    pub(crate) theme: ChromeTheme,
    pub(crate) focus: FocusHandle,
    scroll: ScrollHandle,
    pub(crate) is_shown: bool,
    pub(crate) folded: HashSet<String>,
    /// The row the keyboard stands on, by its id.
    pub(crate) key_row: Option<String>,
    pub(crate) failures: Failures,
    /// Looked at again once the oldest failure is due to go.
    recheck: Option<Task<()>>,
    _hears: [Subscription; 2],
}

impl Rail {
    pub(crate) fn new(
        page: Entity<DockerPage>,
        hub: Entity<Docker>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _hears = [
            cx.observe(&hub, |this, _, cx| this.heard(cx)),
            cx.observe(&page, |_, _, cx| cx.notify()),
        ];
        Self {
            page,
            hub,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            is_shown: false,
            folded: HashSet::new(),
            key_row: None,
            failures: Failures::default(),
            recheck: None,
            _hears,
        }
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == shown {
            return;
        }
        self.is_shown = shown;
        self.page.update(cx, |it, cx| it.set_rail_shown(shown, cx));
        if !shown {
            self.recheck = None;
        }
        self.heard(cx);
    }

    /// The engine's list read again: what went wrong noted while watched.
    fn heard(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        self.note_failures(cx);
        cx.notify();
    }

    fn note_failures(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let now = SystemTime::now();
        let before = self.failures.clone();
        self.failures.note(&hub.snapshot.containers, now, &hub.stops);
        if self.failures == before {
            return;
        }
        let Some(due) = self.failures.next_due() else { return };
        let wait = due.duration_since(now).unwrap_or_default() + Duration::from_secs(1);
        self.recheck = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |it, cx| it.heard(cx));
        }));
    }

    pub(crate) fn items(&self, cx: &App) -> Vec<Item> {
        let (hub, page) = (self.hub.read(cx), self.page.read(cx));
        let checkout = page.checkout.as_ref().map(|it| it.to_string_lossy().into_owned());
        let stacks = worktree_stacks::rows(
            &page.worktrees,
            &hub.snapshot.projects,
            checkout.as_deref(),
            hub.snapshot.published_host.as_deref(),
            |it| page.has_own_ports(it, cx),
        );
        items(&Seen {
            containers: &hub.snapshot.containers,
            projects: &hub.snapshot.projects,
            runs: &hub.snapshot.testcontainers,
            checkout: checkout.as_deref(),
            planned: page.planned.as_ref(),
            folded: &self.folded,
            failures: &self.failures,
            show_all: hub.wishes().show_all,
            stacks: &stacks,
        })
    }

    /// The rows the keyboard walks, in the order drawn.
    fn key_rows(&self, cx: &App) -> Vec<String> {
        self.items(cx).iter().filter_map(Item::id).collect()
    }

    /// A row pressed, or ↩ on it: a container or a project to the slot, the
    /// test runs on the page.
    pub(crate) fn press(&mut self, item: &Item, window: &mut Window, cx: &mut Context<Self>) {
        self.key_row = item.id();
        match item {
            Item::Container { .. } | Item::Project { .. } | Item::Planned { .. } => {
                let Some(name) = item.name() else { return };
                self.page.update(cx, |it, cx| it.pick(name, cx));
                let workspace = self.workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace
                        .update(cx, |it, cx| it.show_aside_from(RAIL.id, SLOT.id, window, cx));
                });
            }
            Item::TestRuns { .. } => self.open_page(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Folded or opened; `open` None turns it.
    fn fold(&mut self, id: &str, open: Option<bool>) {
        let open = open.unwrap_or_else(|| self.folded.contains(id));
        if open {
            self.folded.remove(id);
        } else {
            self.folded.insert(id.to_owned());
        }
    }

    fn open_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.show_page(DOCKER.id, window, cx));
        });
    }

    /// What can be done to the row: the page's verbs, at the pointer.
    fn open_menu(
        &mut self,
        item: &Item,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = item.name() else { return };
        self.key_row = item.id();
        let entries = self.page.update(cx, |it, cx| it.verbs_menu(&[name], cx));
        if entries.is_empty() {
            return;
        }
        let _ = self.workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "up" | "down" => {
                let by = if keystroke.key == "up" { -1 } else { 1 };
                let rows = self.key_rows(cx);
                self.key_row = moved(self.key_row.as_deref(), by, &rows);
            }
            "left" | "right" => {
                let Some(id) = self.key_row.clone().filter(|it| it.contains(':')) else { return };
                self.fold(&id, Some(keystroke.key == "right"));
            }
            "enter" => {
                let items = self.items(cx);
                let item = items.iter().find(|it| it.id() == self.key_row && it.id().is_some());
                let Some(item) = item.cloned() else { return };
                self.press(&item, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

// Drawing.

const ROW: f32 = 30.0;

impl Rail {
    fn said(&self, words: impl Into<SharedString>) -> gpui::Div {
        div().px(px(12.0)).py(px(6.0)).text_color(self.theme.text2).child(words.into())
    }

    /// While the engine doesn't answer: why, and what to do.
    fn down(&self, why: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let snapshot = &self.hub.read(cx).snapshot;
        let runtime = snapshot.runtime;
        let starting = snapshot.runtime_status == overterm_docker::runtime::Status::Starting;
        let title = if starting {
            format!("{} is starting…", runtime.name())
        } else {
            format!("{} isn't running", runtime.name())
        };
        let again = overterm_window::push("Try Again", false, &theme).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                if let Some(model) = this.hub.read(cx).model() {
                    model.reconnect();
                }
            },
        ));
        div()
            .id("docker down")
            .role(Role::Alert)
            .px(px(12.0))
            .pt(px(8.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(why))
            .child(div().flex().child(again))
            .into_any_element()
    }

    fn heading(&self, title: &'static str) -> AnyElement {
        div()
            .px(px(12.0))
            .pt(px(12.0))
            .pb(px(4.0))
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text3)
            .child(title.to_uppercase())
            .into_any_element()
    }

    /// A row the keyboard can stand on: filled while the slot shows it,
    /// outlined where the keyboard is; a press opens it, the right button its
    /// verbs.
    fn row(&self, at: usize, item: &Item, body: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let id = item.id().unwrap_or_default();
        let is_keyed = self.key_row.as_deref() == Some(id.as_str());
        let page = self.page.read(cx);
        let is_picked = page.is_shown && page.picked() == Some(id.as_str());
        let (pressed, menu) = (item.clone(), item.clone());
        div()
            .id(("docker row", at))
            .role(Role::ListItem)
            .aria_selected(is_keyed)
            .mx(px(4.0))
            .px(px(8.0))
            .min_h(px(ROW))
            .flex()
            .items_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(if is_keyed {
                theme.accent.opacity(0.8)
            } else {
                gpui::transparent_black()
            })
            .when(is_picked, |it| it.bg(theme.row_selected))
            .hover(|it| it.bg(theme.row_hovered))
            .child(body.flex_1().min_w_0())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.press(&pressed, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_menu(&menu, event.position, window, cx);
                }),
            )
            .into_any_element()
    }

    fn container_body(
        &self,
        container: &ContainerSummary,
        in_project: bool,
        failed: Option<&String>,
        cx: &App,
    ) -> gpui::Div {
        let theme = self.theme;
        let tone = Tone::of(container);
        let name = match (in_project, container.compose_service()) {
            (true, Some(service)) => service.to_owned(),
            _ => container.name(),
        };
        let busy = self.page.read(cx).busy.contains(&Name::Container(container.id.clone()));
        let remote = self.hub.read(cx).snapshot.published_host.clone();
        let ports = crate::rows::ports(container, remote.as_deref());
        let below = if busy {
            "…".to_owned()
        } else if ports.is_empty() {
            container.status.clone()
        } else {
            format!("{} · {ports}", container.status)
        };
        div()
            .flex()
            .flex_col()
            .py(px(3.0))
            .when(in_project, |it| it.pl(px(12.0)))
            .child(dotted(name, tone, theme.text, &theme))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .pl(px(13.0))
                    .text_size(px(11.0))
                    .text_color(theme.text3)
                    .child(div().min_w_0().truncate().child(below))
                    .children(failed.map(|it| {
                        div().flex_none().text_color(color(status::FAILED)).child(it.clone())
                    })),
            )
    }

    fn project_body(
        &self,
        project: &ComposeProject,
        is_folded: bool,
        planned: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = self.theme;
        let tone = match project.status() {
            _ if planned => Tone::Stopped,
            _ if !project.failing().is_empty() => Tone::Failed,
            compose::ProjectStatus::Running => Tone::Running,
            compose::ProjectStatus::Partial => Tone::Waiting,
            compose::ProjectStatus::Stopped => Tone::Stopped,
        };
        let said = if planned {
            "not created yet".to_owned()
        } else {
            format!("{} of {}", project.running(), project.expected())
        };
        let chevron = if is_folded { "▸" } else { "▾" };
        let id = format!("{}:{}", if planned { "planned" } else { "project" }, project.name);
        let chevron = div()
            .id(SharedString::from(format!("fold {id}")))
            .flex_none()
            .w(px(10.0))
            .text_color(theme.text3)
            .child(chevron)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.fold(&id, None);
                cx.stop_propagation();
                cx.notify();
            }));
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(chevron)
            .child(
                dotted(project.name.clone(), tone, theme.text, &theme)
                    .font_weight(FontWeight::MEDIUM)
                    .flex_1(),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(tone_color(tone, &theme))
                    .child(said),
            )
    }

    /// The stack before it runs: Up, and what Compose couldn't read.
    fn up_row(&self, project: &ComposeProject, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let target = project.clone();
        let up = div()
            .id("docker up")
            .role(Role::Button)
            .text_color(theme.accent_text)
            .cursor_pointer()
            .child("▶ Up — not created yet")
            .tooltip(tip(
                "docker compose up -d, in a terminal tab in the checkout — another worktree's ports or name taken, asked first",
                &theme,
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let does = crate::verbs::Does::Up(target.clone(), crate::compose::FreePorts::Ask, Vec::new());
                this.page.update(cx, |it, cx| it.run(does, window, cx));
            }));
        let problem = self.page.read(cx).plan_problem.clone();
        div()
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .text_size(px(11.0))
            .child(up)
            .children(problem.map(|it| div().text_color(color(status::FAILED)).child(it)))
            .into_any_element()
    }

    /// A worktree and its stack: Up, Down and Open on it.
    fn stack_row(
        &self,
        at: usize,
        row: &worktree_stacks::Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let tone = match row.kind {
            Kind::Good => Tone::Running,
            Kind::Pending => Tone::Waiting,
            Kind::Failed => Tone::Failed,
            Kind::Idle => Tone::Stopped,
        };
        let here = if row.current { " (here)" } else { "" };
        let others = if row.others > 0 { format!(" · +{}", row.others) } else { String::new() };
        let small = |id: &'static str, sign: &'static str, help: String| {
            div()
                .id((id, at))
                .role(Role::Button)
                .aria_label(help.clone())
                .flex_none()
                .px(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_color(theme.text2)
                .hover(|it| it.bg(theme.row_hovered))
                .child(sign)
                .tooltip(tip(help, &theme))
        };
        let mut buttons = Vec::new();
        match &row.project {
            Some(project) if project.status() == compose::ProjectStatus::Stopped => {
                let target = project.clone();
                buttons.push(
                    small("stack up", "▶", "Up — docker compose up -d in its worktree".into())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let does = crate::verbs::Does::Up(
                                target.clone(),
                                crate::compose::FreePorts::Ask,
                                Vec::new(),
                            );
                            this.page.update(cx, |it, cx| it.run(does, window, cx));
                        })),
                );
            }
            Some(project) => {
                let target = project.clone();
                buttons.push(small("stack down", "■", "Down — asked first".into()).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let does = crate::verbs::Does::Compose(target.clone(), "down");
                        this.page.update(cx, |it, cx| it.run(does, window, cx));
                    }),
                ));
            }
            None if self.page.read(cx).with_compose.contains(&row.worktree.path) => {
                let folder = row.worktree.path.clone();
                buttons.push(
                    small(
                        "stack up",
                        "▶",
                        "Up — docker compose up -d in its worktree, another worktree's ports or name taken, asked first".into(),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let does = crate::verbs::Does::Up(
                            checkout_stack(&folder),
                            crate::compose::FreePorts::Ask,
                            Vec::new(),
                        );
                        this.page.update(cx, |it, cx| it.run(does, window, cx));
                    })),
                );
            }
            None => {}
        }
        if let Some(project) = &row.project {
            let name = crate::rows::Name::Group(format!("project:{}", project.name));
            buttons.push(small("stack open", "↗", "Open its project".into()).on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let name = name.clone();
                    this.page.update(cx, |it, cx| it.pick(name, cx));
                    let workspace = this.workspace.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = workspace
                            .update(cx, |it, cx| it.show_aside_from(RAIL.id, SLOT.id, window, cx));
                    });
                }),
            ));
        }
        let ports = (!row.ports.is_empty()).then(|| {
            let said = if row.moved { "own ports " } else { "ports " };
            div()
                .truncate()
                .text_color(if row.moved { theme.accent_text } else { theme.text2 })
                .child(format!("{said}{}", row.ports.join(", ")))
        });
        let images = (!row.images.is_empty()).then(|| {
            div()
                .id(("stack images", at))
                .truncate()
                .text_color(theme.text3)
                .child(row.images.join("  "))
                .tooltip(tip(row.images.join("\n"), &theme))
        });
        div()
            .id(("docker worktree", at))
            .role(Role::Group)
            .aria_label(format!("docker.worktree.{}", row.worktree.name))
            .px(px(12.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        dotted(format!("{}{here}", row.worktree.name), tone, theme.text, &theme)
                            .font_weight(FontWeight::MEDIUM)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(format!("{}{others}", row.state)),
                    )
                    .child(div().flex_1())
                    .children(buttons),
            )
            .child(div().text_size(px(11.0)).flex().flex_col().children(ports).children(images))
            .into_any_element()
    }

    fn list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let items = self.items(cx);
        let mut drawn = Vec::new();
        for (at, item) in items.iter().enumerate() {
            match item {
                Item::Heading(title) => drawn.push(self.heading(title)),
                Item::Project { project, is_folded } => {
                    let body = self.project_body(project, *is_folded, false, cx);
                    drawn.push(self.row(at, item, body, cx));
                }
                Item::Planned { project, is_folded } => {
                    let body = self.project_body(project, *is_folded, true, cx);
                    drawn.push(self.row(at, item, body, cx));
                    drawn.push(self.up_row(project, cx));
                }
                Item::Service { name, image } => drawn.push(
                    div()
                        .px(px(12.0))
                        .pl(px(36.0))
                        .py(px(2.0))
                        .flex()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .child(div().text_color(theme.text2).child(name.clone()))
                        .child(
                            div().min_w_0().truncate().text_color(theme.text3).child(image.clone()),
                        )
                        .into_any_element(),
                ),
                Item::Container { container, in_project, failed } => {
                    let body = self.container_body(container, *in_project, failed.as_ref(), cx);
                    let row = self.row(at, item, body, cx);
                    if failed.is_some() {
                        let id = container.id.clone();
                        let words = format!(
                            "Dismiss {}: off the list until it runs again",
                            container.name()
                        );
                        let shut = button(("dismiss", at), Icon::CLOSE, px(18.0), words, &theme)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.failures.dismiss(&id);
                                cx.notify();
                            }));
                        drawn.push(
                            div()
                                .flex()
                                .items_center()
                                .pr(px(8.0))
                                .child(div().flex_1().min_w_0().child(row))
                                .child(shut)
                                .into_any_element(),
                        );
                    } else {
                        drawn.push(row);
                    }
                }
                Item::Nothing => {
                    let reading = self.page.read(cx).plan_task.is_some()
                        && self.page.read(cx).checkout.is_none();
                    let words = if reading {
                        "Looking for a compose project…"
                    } else {
                        "No compose project runs here."
                    };
                    drawn.push(self.said(words).into_any_element());
                    if let Some(problem) = self.page.read(cx).plan_problem.clone() {
                        drawn.push(
                            self.said(problem)
                                .text_size(px(11.0))
                                .text_color(color(status::FAILED))
                                .into_any_element(),
                        );
                    }
                }
                Item::Stack(row) => drawn.push(self.stack_row(at, row, cx)),
                Item::TestRuns { running, runs } => {
                    let plural = if *runs == 1 { "" } else { "s" };
                    let body = div().flex().flex_col().py(px(3.0)).child("Testcontainers").child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(format!("{running} running in {runs} run{plural}")),
                    );
                    drawn.push(self.row(at, item, body, cx));
                }
            }
        }
        drawn
    }
}

impl Render for Rail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let open = button("open page", Icon::DOCKER, px(22.0), "The Docker page", &theme)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_page(window, cx)));
        let says = self
            .page
            .read(cx)
            .checkout
            .as_ref()
            .map(|it| it.display().to_string())
            .unwrap_or_default();
        let snapshot = &self.hub.read(cx).snapshot;
        let body: Vec<AnyElement> = match snapshot.connection.clone() {
            EngineConnection::Running(_) => self.list(cx),
            EngineConnection::Connecting => vec![self.said("Connecting…").into_any_element()],
            EngineConnection::Down(why) => vec![self.down(why, cx)],
            EngineConnection::Off => {
                vec![self.said("Docker is off in Settings.").into_any_element()]
            }
        };
        let problem = self.page.read(cx).problem.clone().map(|it| {
            let shut = button("dismiss problem", Icon::CLOSE, px(18.0), "Dismiss", &theme)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.page.update(cx, |it, cx| {
                        it.problem = None;
                        cx.notify();
                    });
                }));
            div()
                .id("docker panel problem")
                .role(Role::Alert)
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .pb(px(6.0))
                .text_size(px(11.0))
                .child(div().flex_1().min_w_0().text_color(color(status::FAILED)).child(it))
                .child(shut)
        });
        let press = cx.listener(|this, _: &MouseDownEvent, window: &mut Window, cx| {
            window.focus(&this.focus, cx);
        });
        div()
            .id("docker panel")
            .role(Role::Group)
            .aria_label("Docker")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("DockerPanel")
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, press)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(panel_header("Docker", says, &theme).child(open))
            .children(problem)
            .child(
                div()
                    .id("docker panel rows")
                    .role(Role::List)
                    .flex_1()
                    .min_h_0()
                    .pb(px(8.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(body),
            )
    }
}
