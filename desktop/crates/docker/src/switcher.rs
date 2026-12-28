//! The compose projects and the containers over any tab (⌃⌘P), to go to one by
//! a few letters of its name: ↩ shows it on the page; ⌥↩ opens a shell in a
//! container that runs (or starts one that doesn't), and brings a project up,
//! its ports looked at first as the page's Up does.
//!
//! While it lies there the engine's list is read as for a page on screen;
//! nothing once it is gone.

use gpui::accesskit::Role;
use gpui::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, WeakEntity,
    Window, deferred, div, prelude::*, px,
};
use overterm_docker::briefing::status_word;
use overterm_docker::compose;
use overterm_docker::model::Snapshot;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_search::fuzzy_score;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::hub::Docker;
use crate::page::DockerPage;
use crate::rows::{Name, Section, Tone};

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(420.0);
const ROW: Pixels = px(30.0);
/// Whoever wants what is further down types a letter more.
const MOST: usize = 200;

const MAC: bool = cfg!(target_os = "macos");

/// Where an entry leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum To {
    Project(String),
    Container(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub to: To,
    pub title: String,
    pub about: String,
    pub tone: Tone,
}

/// The entries, from what the engine said last: the projects, then every
/// container. Pure.
pub(crate) fn entries(snapshot: &Snapshot, home: Option<&str>) -> Vec<Entry> {
    let projects = snapshot.projects.iter().map(|project| {
        let containers = project.containers();
        let made = containers.iter().filter(|it| !it.is_one_off()).count();
        let mut about = format!("{}/{made} running", project.running());
        if let Some(folder) = &project.working_dir {
            about.push_str(&format!(" — {}", compose::relative(folder, None, home)));
        }
        let tone = match project.status() {
            _ if !project.failing().is_empty() => Tone::Failed,
            compose::ProjectStatus::Running => Tone::Running,
            compose::ProjectStatus::Partial => Tone::Waiting,
            compose::ProjectStatus::Stopped => Tone::Stopped,
        };
        Entry { to: To::Project(project.name.clone()), title: project.name.clone(), about, tone }
    });
    let containers = snapshot.containers.iter().map(|container| Entry {
        to: To::Container(container.id.clone()),
        title: container.name(),
        about: format!("{} — {}", status_word(container), container.image),
        tone: Tone::of(container),
    });
    projects.chain(containers).collect()
}

/// Those `typed` finds, the best first; all of them, in order, for nothing typed.
pub(crate) fn found<'a>(entries: &'a [Entry], typed: &str) -> Vec<&'a Entry> {
    let typed = typed.trim();
    if typed.is_empty() {
        return entries.iter().take(MOST).collect();
    }
    let mut scored: Vec<(i64, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(at, it)| Some((fuzzy_score(typed, &it.title)?, at, it)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(MOST).map(|it| it.2).collect()
}

pub(crate) struct Switcher {
    hub: Entity<Docker>,
    page: WeakEntity<DockerPage>,
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    field: Entity<Field>,
    at: usize,
    scroll: ScrollHandle,
    /// Why the last key did nothing.
    said: Option<String>,
    _hearing: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Switcher {
    fn new(
        hub: Entity<Docker>,
        page: WeakEntity<DockerPage>,
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new("A container or a compose project", cx));
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |it, _| it.colors = colors);
        let own = cx.entity_id();
        hub.update(cx, |it, cx| it.show(own, true, cx));
        cx.on_release(move |this, cx| this.hub.update(cx, |it, cx| it.show(own, false, cx)))
            .detach();
        let hearing = [
            cx.observe(&hub, |this, _, cx| {
                let last = this.count(cx).saturating_sub(1);
                this.at = this.at.min(last);
                cx.notify();
            }),
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    (this.at, this.said) = (0, None);
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            }),
        ];
        Self {
            hub,
            page,
            workspace,
            theme,
            field,
            at: 0,
            scroll: ScrollHandle::new(),
            said: None,
            _hearing: hearing,
        }
    }

    fn entries(&self, cx: &gpui::App) -> Vec<Entry> {
        let hub = self.hub.read(cx);
        let home = hub.home().map(|it| it.to_string_lossy().into_owned());
        entries(&hub.snapshot, home.as_deref())
    }

    fn count(&self, cx: &gpui::App) -> usize {
        let entries = self.entries(cx);
        found(&entries, self.field.read(cx).text()).len()
    }

    fn marked(&self, cx: &gpui::App) -> Option<Entry> {
        let entries = self.entries(cx);
        found(&entries, self.field.read(cx).text()).get(self.at).map(|it| (*it).clone())
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.count(cx).saturating_sub(1);
        self.at = self.at.saturating_add_signed(by).min(last);
        self.scroll.scroll_to_item(self.at);
        self.said = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "enter" if held.alt => self.second(window, cx),
            "enter" => self.show(window, cx),
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                (self.at, self.said) = (0, None);
                cx.notify();
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// On the page, its row chosen.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx) else { return };
        let name = match entry.to {
            To::Project(name) => Name::Group(format!("project:{name}")),
            To::Container(id) => Name::Container(id),
        };
        cx.emit(DismissEvent);
        crate::panel::on_page(window, cx, move |page, window, cx| page.reveal(name, window, cx));
    }

    /// A shell in a container that runs, a start for one that doesn't; Up for a
    /// project.
    fn second(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx) else { return };
        let snapshot = &self.hub.read(cx).snapshot;
        let does = match &entry.to {
            To::Project(name) => {
                let Some(project) = snapshot.projects.iter().find(|it| it.name == *name) else {
                    return;
                };
                crate::verbs::Does::Up(project.clone(), crate::compose::FreePorts::Ask, Vec::new())
            }
            To::Container(id) => {
                let Some(container) = snapshot.containers.iter().find(|it| it.id == *id) else {
                    return;
                };
                if container.container_state() == ContainerState::Running {
                    let endpoint = snapshot.endpoint.clone();
                    let line = overterm_docker::commands::shell(container, endpoint.as_ref());
                    let folder = container.compose_working_dir().map(std::path::PathBuf::from);
                    crate::verbs::Does::TypedIn(crate::Typed { line, folder })
                } else {
                    let action = overterm_docker::engine::ContainerAction::Start;
                    crate::verbs::Does::Act(action, vec![container.clone()])
                }
            }
        };
        cx.emit(DismissEvent);
        let page = self.page.clone();
        window.defer(cx, move |window, cx| {
            let _ = page.update(cx, |it, cx| it.run(does, window, cx));
        });
    }

    #[cfg(test)]
    pub fn lines(&self, cx: &gpui::App) -> Vec<String> {
        let entries = self.entries(cx);
        let all = found(&entries, self.field.read(cx).text()).into_iter().enumerate();
        let sign = |at| if at == self.at { "> " } else { "" };
        all.map(|(at, it)| format!("{}{}", sign(at), it.title)).collect()
    }

    // Drawing.

    fn row(&self, at: usize, entry: &Entry, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let (theme, is_it) = (self.theme, at == self.at);
        let kind = match entry.to {
            To::Project(_) => "project",
            To::Container(_) => "container",
        };
        let about = div().flex_1().min_w_0().truncate().text_size(px(11.0));
        let dot = div()
            .flex_none()
            .size(px(7.0))
            .rounded_full()
            .bg(crate::list::tone_color(entry.tone, &theme));
        div()
            .id(("entry", at))
            .role(Role::ListBoxOption)
            .aria_label(format!("{} {kind}, {}", entry.title, entry.about))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(dot)
            .child(div().flex_none().max_w(px(260.0)).truncate().child(entry.title.clone()))
            .child(about.text_color(theme.text3).child(entry.about.clone()))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.at = at;
                this.show(window, cx);
            }))
    }

    fn keys(&self, cx: &Context<Self>) -> Vec<(&'static str, SharedString)> {
        let [enter, alt, escape] = match MAC {
            true => ["↩", "⌥↩", "esc"],
            false => ["Enter", "Alt+Enter", "Esc"],
        };
        let snapshot = &self.hub.read(cx).snapshot;
        let second = |entry: &Entry| -> SharedString {
            match &entry.to {
                To::Project(_) => "Up".into(),
                To::Container(id) => {
                    let runs = snapshot
                        .containers
                        .iter()
                        .any(|it| it.id == *id && it.container_state() == ContainerState::Running);
                    if runs { "Shell in a Tab".into() } else { "Start".into() }
                }
            }
        };
        let marked = self
            .marked(cx)
            .map(|it| [(enter, SharedString::from("Show on the Docker Page")), (alt, second(&it))]);
        marked.into_iter().flatten().chain([(escape, "Close".into())]).collect()
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let entries = self.entries(cx);
        let typed = self.field.read(cx).text().trim().to_owned();
        let shown = found(&entries, &typed);
        let connection = &self.hub.read(cx).snapshot.connection;
        let nothing = shown.is_empty().then(|| {
            use overterm_docker::database::address::EngineConnection;
            let words = match (connection, typed.is_empty()) {
                (EngineConnection::Off, _) => "Docker is off in Settings".to_owned(),
                (EngineConnection::Connecting, _) => "Connecting…".to_owned(),
                (EngineConnection::Down(why), _) => why.clone(),
                (_, true) => "The engine has no container".to_owned(),
                (_, false) => format!("No container or project matches “{typed}”"),
            };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let cx: &Context<Self> = cx;
        let rows: Vec<_> =
            shown.into_iter().enumerate().map(|(at, it)| self.row(at, it, cx)).collect();
        let list = div()
            .id("entries")
            .role(Role::ListBox)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let said = self.said.clone().map(|it| {
            let said = div().flex_none().px(px(12.0)).py(px(5.0)).text_size(px(11.5));
            said.text_color(theme.orange_text).child(it)
        });
        let card = over_card("Docker Switcher", (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(list)
            .children(said)
            .child(over_keys(self.keys(cx), &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}

impl DockerPage {
    /// Lays the switcher over the window, whatever is in front there; its key
    /// again puts it away.
    pub(crate) fn switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (hub, page, theme) = (self.hub.clone(), cx.weak_entity(), self.theme);
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.clone().update(cx, |it, cx| {
                let before = it.laid_over().and_then(|it| it.clone().downcast::<Switcher>().ok());
                if before.is_some() {
                    return it.end_over(window, cx);
                }
                let view = cx.new(|cx| Switcher::new(hub, page, workspace, theme, window, cx));
                it.lay_over(&view, window, cx);
            });
        });
    }

    /// On Containers, `name` chosen and in view: the filter emptied, its
    /// project unfolded.
    pub(crate) fn reveal(&mut self, name: Name, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Section::Containers, window, cx);
        self.set_filter("", cx);
        if let Name::Container(id) = &name {
            let snapshot = &self.hub.read(cx).snapshot;
            let container: Option<&ContainerSummary> =
                snapshot.containers.iter().find(|it| it.id == *id);
            if let Some(project) = container.and_then(|it| it.compose_project()) {
                self.folded.remove(&format!("project:{project}"));
            }
            if let Some(run) = container.and_then(overterm_docker::testcontainers::group_id) {
                self.folded.remove(&format!("tests:{run}"));
            }
        }
        self.make(cx);
        self.part_mut().listing.chosen.one(name);
        window.focus(&self.focus, cx);
        cx.notify();
    }
}
