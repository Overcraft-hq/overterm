//! Saved layouts (issue-tracker#189; Swift's `SavedLayout`, `SavedLayouts`,
//! `TerminalWindowController+Layouts`): the island the front tab is in — or the front tab
//! alone — kept by name in `layouts.json` (`overterm-saved-layouts`), its tabs as they were
//! split, each pane's folder relative to its checkout and its agent; opened again from ⌘K
//! as an island of its own in a window of its own, its folders under the checkout in front,
//! each agent started anew. A pane's running command is kept as its startup command, and its
//! Kubernetes pin by name: opened, the pin is made again by that name — or said lost — and
//! the command typed once the shell waits, run, but left for the person's Return where the
//! pane goes to production or its pin was lost.
//!
//! - **The window's own words for itself**: what is saved is read from
//!   `Workspace::session`, and what is opened goes through `Workspace::restore` — nothing of
//!   the window's is reached past them.
//! - **Never a repository's file**: `layouts.json` is in the support folder, written whole.

use std::path::{Path, PathBuf};

use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, Render, Subscription, Window, deferred, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::{SavedAgent, SavedGroup, SavedPanes, SavedPin, SavedTab, Session, TabId};
use overterm_palette_view::{Entry, Group};
use overterm_saved_layouts::{
    self as saved, Agent as SavedAgentName, Leaf, Pane, SavedLayout, Tab,
};
use overterm_window::Node;
use overterm_window::{ChromeTheme, Corner, Where, Workspace, over_card, over_field, over_ground};

use crate::editing::Editing;
use crate::host::First;

const NAME: &str = "Layouts";

fn file(editing: &Editing) -> PathBuf {
    saved::file(editing.launch.platform.folders())
}

/// ⌘K's rows: Save Layout…, and each saved one to open or delete.
pub fn rows(editing: &Editing, workspace: &Workspace) -> Vec<Entry> {
    let mut rows = Vec::new();
    if workspace.tabs().selected_id().is_some() {
        let editing = editing.clone();
        let run = move |window: &mut Window, cx: &mut App| {
            let editing = editing.clone();
            window.defer(cx, move |window, cx| ask_name(&editing, window, cx));
        };
        let says = "The island the tab is in, its splits, folders and agents, kept by name";
        let mut entry =
            Entry::new(Group::Action, "layouts.save", "Save Layout…", run).subtitle(says);
        entry.verb = Some("name it");
        rows.push(entry);
    }
    for layout in saved::load(&file(editing)) {
        let (opened, deleted) = (editing.clone(), editing.clone());
        let name = layout.name.clone();
        let summary = layout.summary();
        let open = move |window: &mut Window, cx: &mut App| {
            let (editing, layout) = (opened.clone(), layout.clone());
            window.defer(cx, move |window, cx| open(&editing, &layout, window, cx));
        };
        let title = format!("Open Layout: {name}");
        let mut entry = Entry::new(Group::Action, format!("layouts.open.{name}"), title, open)
            .subtitle(&summary);
        entry.verb = Some("open it");
        rows.push(entry);
        let gone = name.clone();
        let delete = move |window: &mut Window, cx: &mut App| {
            let (editing, gone) = (deleted.clone(), gone.clone());
            window.defer(cx, move |window, cx| ask_delete(&editing, &gone, window, cx));
        };
        let title = format!("Delete Layout: {name}");
        let mut entry = Entry::new(Group::Action, format!("layouts.delete.{name}"), title, delete);
        entry.verb = Some("delete it");
        rows.push(entry);
    }
    rows
}

// Saving.

/// Where the front tab's checkout is, else its folder: what saved folders are relative to.
fn root_of(workspace: &Workspace) -> Option<PathBuf> {
    let tab = workspace.tabs().selected()?;
    let checkout = workspace.checkout(tab).map(|it| it.top.clone());
    checkout.or_else(|| tab.directory.clone())
}

/// The front tab's island, or the front tab alone, as a layout called `name`.
pub fn layout_of(
    name: &str,
    workspace: &Workspace,
    agents: &Entity<crate::agents::Agents>,
    cx: &App,
) -> Option<SavedLayout> {
    let tabs = workspace.tabs();
    let front = tabs.selected()?;
    let root = root_of(workspace)?;
    let root = root.to_string_lossy().into_owned();
    let mine: Vec<TabId> = match front.group() {
        Some(group) => tabs.iter().filter(|it| it.group() == Some(group)).map(|it| it.id).collect(),
        None => vec![front.id],
    };
    let color =
        front.group().and_then(|it| tabs.group(it)).map(|it| it.color.name().to_lowercase());
    let agents = agents.read(cx);
    let session = workspace.session(|_| None, |it| agents.saved(it), |_| None, cx);
    let order: Vec<TabId> = tabs.iter().map(|it| it.id).collect();
    // What each pane runs now, in its tab's order: its startup command.
    let running = |tab: TabId| -> Vec<Option<String>> {
        let terminals = workspace.terminals().filter(|(it, _)| *it == tab);
        terminals
            .map(|(_, terminal)| {
                let record = overterm_blocks_view::record_of(terminal, cx);
                record.running().map(|it| it.command.clone())
            })
            .collect()
    };
    let saved: Vec<Tab> = session
        .tabs
        .iter()
        .zip(order)
        .filter(|(_, id)| mine.contains(id))
        .map(|(tab, id)| tab_of(tab, &root, &running(id)))
        .collect();
    let name = SavedLayout::clean_name(name)?.to_owned();
    (!saved.is_empty()).then_some(SavedLayout { name, color, tabs: saved })
}

/// `running`: what each of its panes runs now, kept for one without an agent.
fn tab_of(tab: &SavedTab, root: &str, running: &[Option<String>]) -> Tab {
    let mut at = 0;
    let agents = tab.pane_agents.clone().unwrap_or_default();
    let pins = tab.pane_kube_contexts.clone().unwrap_or_default();
    let mut leaf = |directory: Option<&Path>| {
        let folder = SavedLayout::folder(directory.and_then(Path::to_str), root);
        let agent = agents.get(at).cloned().flatten();
        let pin = pins
            .get(at)
            .cloned()
            .flatten()
            .or_else(|| (at == 0).then(|| tab.kube_context.clone()).flatten());
        at += 1;
        let isolation = agent
            .as_ref()
            .and_then(|it| it.isolation.as_deref())
            .and_then(saved::Isolation::from_name);
        let agent = agent.and_then(|it| SavedAgentName::from_name(&it.agent));
        let (context, namespace) = pin.map(|it| (it.context, it.namespace)).unzip();
        let command = running.get(at - 1).cloned().flatten().filter(|_| agent.is_none());
        Leaf::new(folder, agent, command, context, namespace.flatten(), isolation)
    };
    fn walk(panes: &SavedPanes, leaf: &mut impl FnMut(Option<&Path>) -> Leaf) -> Pane {
        match panes {
            SavedPanes::Pane { directory, .. } => Pane::Pane(leaf(directory.as_deref())),
            SavedPanes::Split { axis, ratio, first, second } => Pane::Split {
                axis: axis.clone(),
                ratio: f64::from(*ratio),
                first: Box::new(walk(first, leaf)),
                second: Box::new(walk(second, leaf)),
            },
        }
    }
    let panes = match &tab.panes {
        Some(panes) => walk(panes, &mut leaf),
        None => Pane::Pane(leaf(tab.working_directory.as_deref())),
    };
    let focused = tab.focused_pane.and_then(|it| i64::try_from(it).ok());
    Tab { title: tab.custom_title.clone(), color: tab.color.clone(), panes, focused_pane: focused }
}

fn save(editing: &Editing, name: &str, workspace: &Workspace, cx: &App) -> Result<String, String> {
    let layout =
        layout_of(name, workspace, &editing.agents, cx).ok_or("There is no tab to save.")?;
    let file = file(editing);
    let saved = layout.name.clone();
    // A small file: written before the sheet goes, so a failure is said.
    saved::save(&layout, &file).map_err(|it| format!("layouts.json couldn’t be written: {it}"))?;
    Ok(saved)
}

fn tell(words: String, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    workspace.update(cx, |it, cx| {
        let corner = Corner { title: NAME.into(), words: words.into(), open: None };
        it.show_corner(corner, |_, _, _| (), window, cx);
    });
}

// Opening.

/// The layout as a session of one island, its folders under `root`; `pin` makes a pane's
/// Kubernetes pin again from its context's name.
pub fn session_of(
    layout: &SavedLayout,
    root: &str,
    exists: impl Fn(&str) -> bool,
    pin: impl Fn(&str, Option<&str>) -> SavedPin,
) -> Session {
    let tabs = layout
        .tabs
        .iter()
        .map(|tab| {
            let leaves = tab.panes.leaves();
            let folder =
                |leaf: &Leaf| PathBuf::from(SavedLayout::resolve(&leaf.folder, root, &exists));
            let agent = |leaf: &Leaf| {
                leaf.agent.map(|it| SavedAgent {
                    agent: it.name().to_owned(),
                    isolation: leaf
                        .isolation
                        .filter(|it| *it != saved::Isolation::None)
                        .map(|it| it.name().to_owned()),
                    is_new: true,
                    ..SavedAgent::default()
                })
            };
            fn walk(pane: &Pane, folder: &dyn Fn(&Leaf) -> PathBuf) -> SavedPanes {
                match pane {
                    Pane::Pane(leaf) => SavedPanes::Pane {
                        directory: Some(folder(leaf)),
                        file: None,
                        place: None,
                        scrollback: None,
                    },
                    Pane::Split { axis, ratio, first, second } => SavedPanes::Split {
                        axis: axis.clone(),
                        ratio: Pane::opened_ratio(*ratio) as f32,
                        first: Box::new(walk(first, folder)),
                        second: Box::new(walk(second, folder)),
                    },
                }
            }
            let split = leaves.len() > 1;
            let pins: Vec<Option<SavedPin>> = leaves
                .iter()
                .map(|it| Some(pin(it.kube_context.as_deref()?, it.kube_namespace.as_deref())))
                .collect();
            SavedTab {
                working_directory: leaves.first().map(|it| folder(it)),
                custom_title: tab.title.clone(),
                color: tab.color.clone(),
                panes: split.then(|| walk(&tab.panes, &folder)),
                focused_pane: tab.focused_pane.and_then(|it| usize::try_from(it).ok()),
                pane_agents: Some(leaves.iter().map(|it| agent(it)).collect()),
                pane_kube_contexts: pins.iter().any(Option::is_some).then_some(pins),
                group: Some(0),
                ..SavedTab::default()
            }
        })
        .collect();
    let group = SavedGroup {
        name: layout.name.clone(),
        color: layout.color.clone().unwrap_or_else(|| "blue".into()),
        is_collapsed: false,
        is_stashed: false,
        bound_folder: None,
        restores_on_launch: true,
        takes_new_tabs: None,
    };
    Session { tabs, selected_index: Some(0), groups: vec![group], ..Session::default() }
}

fn open(editing: &Editing, layout: &SavedLayout, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let here = workspace.read(cx);
    let root = root_of(here).or_else(|| {
        Some(editing.launch.platform.folders().path(overterm_platform::Folder::Home).to_owned())
    });
    let root = root.map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let clusters = editing.clusters.read(cx);
    let pin = |context: &str, namespace: Option<&str>| match clusters.contexts.get(context) {
        Some(found) => overterm_kubernetes::pin_to(found, namespace),
        // Made again as lost: no kubeconfig names it by now.
        None => SavedPin {
            context: context.to_owned(),
            namespace: namespace.map(str::to_owned),
            display_name: context.to_owned(),
            ..SavedPin::default()
        },
    };
    let session = session_of(layout, &root, |it| Path::new(it).is_dir(), pin);
    let commands = layout
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.leaves())
        .map(|it| it.command.clone().filter(|_| it.agent.is_none()))
        .collect();
    let opened = Opened { session, commands };
    let place = here.place().cloned().map(Where::Beside).unwrap_or_default();
    crate::host::open_window(editing.clone(), First::Layout(Box::new(opened)), &place, cx).detach();
}

/// A layout's window as it is opened: its island, and each pane's startup command in the
/// order of its panes.
pub struct Opened {
    pub session: Session,
    pub commands: Vec<Option<String>>,
}

/// Each pane's startup command, typed once its shell waits — after its pin was made again,
/// where it has one — run, or left for the person's Return.
pub fn start_commands(
    editing: &Editing,
    commands: Vec<Option<String>>,
    workspace: &Workspace,
    cx: &mut Context<Workspace>,
) {
    let terminals: Vec<_> = workspace.terminals().map(|(_, it)| it.downgrade()).collect();
    for (terminal, command) in terminals.into_iter().zip(commands) {
        let Some(command) = command else { continue };
        let clusters = editing.clusters.clone();
        cx.spawn(async move |_, cx| {
            let id = terminal.entity_id();
            let begun = std::time::Instant::now();
            let hold = loop {
                if let Some(hold) = clusters.read_with(cx, |it, _| it.holds_return(id)) {
                    break hold;
                }
                // A pin that is never told is as good as lost.
                if begun.elapsed() > crate::host::PATIENCE {
                    break true;
                }
                cx.background_executor().timer(crate::host::MOMENT).await;
            };
            let Some(line) = saved::SavedLayout::start_input(None, Some(&command), hold) else {
                return;
            };
            let line = line.trim_end_matches('\n').to_owned();
            let _ = crate::host::types(&terminal, &line, !hold, cx).await;
        })
        .detach();
    }
}

fn ask_delete(editing: &Editing, name: &str, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let (file, name) = (file(editing), name.to_owned());
    let question = overterm_window::Question {
        title: format!("Delete the layout “{name}”?").into(),
        words: "Its tabs, splits, folders and agents are forgotten. Tabs open now stay.".into(),
        answers: vec!["Delete".into(), "Cancel".into()],
    };
    workspace.update(cx, |it, cx| {
        it.ask_corner(
            question,
            move |_, answer, _, _| {
                if answer == Some(0)
                    && let Err(error) = saved::remove(&name, &file)
                {
                    eprintln!("overterm: layouts.json couldn’t be written: {error}");
                }
            },
            window,
            cx,
        );
    });
}

// The name.

/// Save Layout…'s one question: its name, over the window.
pub struct NameSheet {
    editing: Editing,
    field: Entity<Field>,
    theme: ChromeTheme,
    said: Option<String>,
    _hearing: Subscription,
}

impl EventEmitter<DismissEvent> for NameSheet {}

impl Focusable for NameSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

fn ask_name(editing: &Editing, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let editing = editing.clone();
    workspace.update(cx, |it, cx| {
        let theme = *it.theme();
        let suggested = it.tabs().selected().map(|tab| {
            tab.group()
                .and_then(|g| it.tabs().group(g))
                .map_or_else(|| tab.title().to_owned(), |g| g.name.clone())
        });
        let view = cx.new(|cx| {
            let field = cx.new(|cx| Field::new("The layout’s name", cx));
            let colors = FieldColors {
                text: theme.text,
                dim: theme.text3,
                selection: theme.accent.opacity(0.4),
            };
            field.update(cx, |it, cx| {
                it.colors = colors;
                if let Some(name) = suggested {
                    it.set_text(&name, cx);
                }
            });
            let hearing = here::subscribe(
                &field,
                window,
                cx,
                |this: &mut NameSheet, _, event, window, cx| match event {
                    FieldEvent::Entered(_) => this.done(window, cx),
                    FieldEvent::Escaped => cx.emit(DismissEvent),
                    _ => {}
                },
            );
            NameSheet { editing, field, theme, said: None, _hearing: hearing }
        });
        it.lay_over(&view, window, cx);
        let described = view.downgrade();
        it.describe_over(move |_, cx| {
            described.upgrade().map_or_else(
                || Node::new("layout").id("layout.save"),
                |it| it.read(cx).describe(cx),
            )
        });
    });
}

impl NameSheet {
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.field.read(cx).text().to_owned();
        if SavedLayout::clean_name(&name).is_none() {
            self.said = Some("A layout needs a name.".into());
            return cx.notify();
        }
        let editing = self.editing.clone();
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| {
            let Some(workspace) = window.root::<Workspace>().flatten() else { return };
            let saved = save(&editing, &name, workspace.read(cx), cx);
            let words = match saved {
                Ok(name) => format!("“{name}” is kept. ⌘K’s Open Layout opens it in any checkout."),
                Err(why) => why,
            };
            tell(words, window, cx);
        });
    }

    fn describe(&self, cx: &App) -> Node {
        let field = Node::new("field").id("layout.name").text(self.field.read(cx).text());
        let mut node = Node::new("layout").id("layout.save").text("Save Layout").child(field);
        if let Some(said) = &self.said {
            node = node.child(Node::new("note").id("layout.note").text(said));
        }
        node
    }
}

impl Render for NameSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let note =
            self.said.clone().map(|it| div().px(px(14.0)).text_color(theme.orange_text).child(it));
        let card = over_card("Save Layout", (px(460.0), px(130.0)), window, &theme)
            .text_size(px(12.5))
            .child(div().px(px(14.0)).pt(px(10.0)).child("Save the island as a layout"))
            .child(over_field(&self.field, &theme))
            .children(note);
        let ground =
            over_ground(card).on_any_mouse_down(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)));
        deferred(ground).with_priority(1)
    }
}

/// What a layout's window is opened with: no text from before, each agent anew.
pub struct Fresh(pub Entity<crate::agents::Agents>);

impl overterm_window::Left for Fresh {
    fn recalled(
        &mut self,
        _: overterm_layout::PaneId,
        _: &str,
        _: &mut App,
    ) -> Option<overterm_window::Recalled> {
        None
    }

    fn goes_on(
        &mut self,
        pane: &Entity<overterm_terminal::TerminalPane>,
        saved: &SavedAgent,
        cx: &mut App,
    ) {
        let agent =
            overterm_activity::agent::Agent::ALL.into_iter().find(|it| it.command() == saved.agent);
        let Some(agent) = agent else { return };
        let isolated = saved.isolation.is_some();
        let conversation = overterm_agents::start::Conversation::New;
        self.0.update(cx, |it, cx| it.start(pane, agent, conversation, isolated, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> SavedLayout {
        let shell = Leaf::new("api", None, None, None, None, None);
        let agent = Leaf::new(
            "",
            Some(SavedAgentName::Claude),
            None,
            None,
            None,
            Some(saved::Isolation::Sandbox),
        );
        let split = Pane::Split {
            axis: "horizontal".into(),
            ratio: 0.99,
            first: Box::new(Pane::Pane(agent)),
            second: Box::new(Pane::Pane(shell.clone())),
        };
        SavedLayout {
            name: "Morning".into(),
            color: Some("green".into()),
            tabs: vec![
                Tab {
                    title: Some("work".into()),
                    color: None,
                    panes: split,
                    focused_pane: Some(1),
                },
                Tab {
                    title: None,
                    color: None,
                    panes: Pane::Pane(Leaf::new("gone", None, None, None, None, None)),
                    focused_pane: None,
                },
            ],
        }
    }

    #[test]
    fn a_layout_opens_as_one_island_under_the_checkout() {
        let session = session_of(&layout(), "/work/repo", |it| it != "/work/repo/gone", pin);
        assert_eq!(session.groups.len(), 1);
        assert_eq!(session.groups[0].name, "Morning");
        assert_eq!(session.groups[0].color, "green");
        let first = &session.tabs[0];
        assert_eq!(first.group, Some(0));
        assert_eq!(first.custom_title.as_deref(), Some("work"));
        let Some(SavedPanes::Split { ratio, first: one, second: two, .. }) = &first.panes else {
            panic!("split: {first:?}")
        };
        assert!((*ratio - 0.95).abs() < 1e-6, "kept within reach: {ratio}");
        let folder = |it: &SavedPanes| match it {
            SavedPanes::Pane { directory, .. } => directory.clone(),
            SavedPanes::Split { .. } => None,
        };
        assert_eq!(folder(one), Some(PathBuf::from("/work/repo")));
        assert_eq!(folder(two), Some(PathBuf::from("/work/repo/api")));
        let agents = first.pane_agents.clone().unwrap();
        let claude = agents[0].clone().unwrap();
        assert_eq!(
            (claude.agent.as_str(), claude.isolation.as_deref(), claude.is_new),
            ("claude", Some("sandbox"), true)
        );
        assert_eq!(agents[1], None);
        // A folder that isn't there is the checkout's root.
        assert_eq!(session.tabs[1].working_directory, Some(PathBuf::from("/work/repo")));
        assert_eq!(session.tabs[1].panes, None);
    }

    #[test]
    fn a_tab_is_saved_relative_to_its_checkout() {
        let tab = SavedTab {
            working_directory: Some("/work/repo/web".into()),
            pane_agents: Some(vec![Some(SavedAgent {
                agent: "codex".into(),
                ..SavedAgent::default()
            })]),
            ..SavedTab::default()
        };
        let saved = tab_of(&tab, "/work/repo", &[Some("cargo watch".into())]);
        let leaves = saved.panes.leaves();
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves[0].folder, "web");
        assert_eq!(leaves[0].agent, Some(SavedAgentName::Codex));
        assert_eq!(leaves[0].command, None, "an agent's pane keeps its agent, not its line");
        let outside = tab_of(
            &SavedTab { working_directory: Some("/elsewhere".into()), ..SavedTab::default() },
            "/work/repo",
            &[Some("make serve".into())],
        );
        assert_eq!(outside.panes.leaves()[0].folder, "/elsewhere");
        assert_eq!(outside.panes.leaves()[0].command.as_deref(), Some("make serve"));
    }

    fn pin(context: &str, namespace: Option<&str>) -> SavedPin {
        SavedPin {
            context: context.into(),
            cluster: format!("{context}-cluster"),
            namespace: namespace.map(str::to_owned),
            ..SavedPin::default()
        }
    }

    #[test]
    fn a_pinned_pane_is_pinned_again_by_its_name() {
        let pinned = Leaf::new("", None, None, Some("acme".into()), Some("shop".into()), None);
        let mut layout = layout();
        layout.tabs[1].panes = Pane::Pane(pinned);
        let session = session_of(&layout, "/work/repo", |_| true, pin);
        assert_eq!(session.tabs[0].pane_kube_contexts, None, "no pin: none kept");
        let pins = session.tabs[1].pane_kube_contexts.clone().unwrap();
        let made = pins[0].clone().unwrap();
        assert_eq!(
            (made.context.as_str(), made.cluster.as_str(), made.namespace.as_deref()),
            ("acme", "acme-cluster", Some("shop"))
        );
    }
}
