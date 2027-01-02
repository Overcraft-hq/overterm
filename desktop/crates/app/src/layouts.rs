//! Saved layouts (issue-tracker#189; Swift's `SavedLayout`, `SavedLayouts`,
//! `TerminalWindowController+Layouts`): the island the front tab is in — or the front tab
//! alone — kept by name in `layouts.json` (`overterm-saved-layouts`), its tabs as they were
//! split, each pane's folder relative to its checkout and its agent; opened again from ⌘K
//! as an island of its own in a window of its own, its folders under the checkout in front,
//! each agent started anew. A pane's running command is its startup command — listed on the
//! save sheet beside its folder, the person's to change before it is kept —, and its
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
    App, AppContext as _, AsyncApp, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, Render, Subscription, WeakEntity, Window, deferred, div, prelude::*,
    px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::{SavedAgent, SavedGroup, SavedPanes, SavedPin, SavedTab, Session, TabId};
use overterm_palette_view::{Entry, Group};
use overterm_saved_layouts::{
    self as saved, Agent as SavedAgentName, Leaf, Pane, SavedLayout, Tab,
};
use overterm_terminal::TerminalPane;
use overterm_window::Node;
use overterm_window::{ChromeTheme, Corner, Where, Workspace, over_card, over_field, over_ground};

use crate::editing::Editing;
use crate::host::First;

const NAME: &str = "Layouts";

pub fn file(editing: &Editing) -> PathBuf {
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
            // Of a container not which network: that is the next one's own.
            .and_then(|it| saved::Isolation::from_name(it.split(':').next().unwrap_or(it)));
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

/// Kept under its name in `layouts.json`: the name it was kept by, or why it wasn't.
fn keep(editing: &Editing, layout: &SavedLayout) -> Result<String, String> {
    let name = SavedLayout::clean_name(&layout.name).ok_or("A layout needs a name.")?.to_owned();
    let layout = SavedLayout { name: name.clone(), ..layout.clone() };
    // A small file: written before the sheet goes, so a failure is said.
    saved::save(&layout, &file(editing))
        .map_err(|it| format!("layouts.json couldn’t be written: {it}"))?;
    Ok(name)
}

/// The draft with the sheet's name and, for each pane without an agent, its command as
/// edited (`commands` by tab, then by pane in its tab's order); an emptied one is none.
pub fn edited(draft: &SavedLayout, name: &str, commands: &[Vec<String>]) -> SavedLayout {
    let tabs = draft
        .tabs
        .iter()
        .enumerate()
        .map(|(t, tab)| {
            let panes = tab.panes.map_leaves(&mut |p, leaf| {
                let typed = commands.get(t).and_then(|it| it.get(p));
                match (leaf.agent, typed) {
                    (None, Some(typed)) => Leaf::new(
                        leaf.folder.clone(),
                        None,
                        Some(typed.trim().to_owned()),
                        leaf.kube_context.clone(),
                        leaf.kube_namespace.clone(),
                        None,
                    ),
                    _ => leaf.clone(),
                }
            });
            Tab { panes, ..tab.clone() }
        })
        .collect();
    SavedLayout { name: name.to_owned(), color: draft.color.clone(), tabs }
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

/// Opens it in a window of its own. One with pins waits for the kubeconfigs to be read: until
/// somebody looks at a cluster nobody has, and no context would be known by its name.
pub fn open(editing: &Editing, layout: &SavedLayout, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let here = workspace.read(cx);
    let root = root_of(here).or_else(|| {
        Some(editing.launch.platform.folders().path(overterm_platform::Folder::Home).to_owned())
    });
    let root = root.map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let place = here.place().cloned().map(Where::Beside).unwrap_or_default();
    let (editing, layout) = (editing.clone(), layout.clone());
    cx.spawn(async move |cx| {
        let opened = opened(&editing, &layout, &root, cx).await;
        cx.update(|cx| {
            let first = First::Layout(Box::new(opened));
            crate::host::open_window(editing, first, &place, cx).detach();
        });
    })
    .detach();
}

/// The layout under `root`, once what its pins need is read.
async fn opened(editing: &Editing, layout: &SavedLayout, root: &str, cx: &mut AsyncApp) -> Opened {
    let mut leaves = layout.tabs.iter().flat_map(|it| it.panes.leaves());
    if leaves.any(|it| it.kube_context.is_some()) {
        let read = editing.clusters.update(cx, |it, cx| it.read_through(cx));
        // Unread, each pin says itself why it is lost.
        read.await;
    }
    cx.update(|cx| opened_at(editing, layout, root, cx))
}

pub(crate) fn opened_at(editing: &Editing, layout: &SavedLayout, root: &str, cx: &App) -> Opened {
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
    let mut session = session_of(layout, root, |it| Path::new(it).is_dir(), pin);
    // In the worktree of a task that was begun isolated each of them is held too, as one more
    // agent there is.
    for (folder, agent) in session.agents_mut() {
        let task = folder.and_then(|it| crate::earlier::way(&editing.began, &it));
        let found =
            overterm_activity::agent::Agent::ALL.into_iter().find(|it| it.command() == agent.agent);
        let has_sandbox = found.is_some_and(|it| overterm_agents::isolation::offered(it).is_ok());
        let task = task.filter(|it| has_sandbox || it != crate::agents::SANDBOX);
        agent.isolation = held(agent.isolation.take(), task.as_deref());
    }
    let task = crate::earlier::way(&editing.began, Path::new(root));
    let is_left = task.is_some_and(|it| it != crate::agents::SANDBOX);
    let commands = layout
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.leaves())
        .map(|it| it.command.clone().filter(|_| it.agent.is_none()))
        .collect();
    Opened { session, commands, is_left }
}

/// How an agent of a layout is held in a new task's worktree: as the task's own is, or as it
/// was kept where that holds it and the task's isn't in a container. Never by less.
fn held(own: Option<String>, task: Option<&str>) -> Option<String> {
    match task {
        Some(task) if task != crate::agents::SANDBOX => Some(task.to_owned()),
        Some(task) => own.or_else(|| Some(task.to_owned())),
        None => own,
    }
}

/// A new task's layout: its tabs beside the tab that `terminal` is in, in one island with it
/// called `name`, their folders under `root`. `how` the task's agent is held
/// ([`way_of`](crate::agents::way_of)): so is each of these. Beside one in a container the
/// commands are typed and left for the person's Return: they would run outside it, on files
/// that it writes. None: the terminal is gone.
pub async fn open_beside(
    editing: &Editing,
    layout: &SavedLayout,
    terminal: &WeakEntity<TerminalPane>,
    (root, name): (&Path, &str),
    how: Option<String>,
    cx: &mut AsyncApp,
) -> Option<()> {
    let Opened { mut session, commands, is_left } =
        opened(editing, layout, &root.to_string_lossy(), cx).await;
    for (_, agent) in session.agents_mut() {
        agent.isolation = held(agent.isolation.take(), how.as_deref());
    }
    let is_left = is_left || how.is_some_and(|it| it != crate::agents::SANDBOX);
    loop {
        let opens = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            let pane = terminal.upgrade().and_then(|pane| it.pane_of(&pane));
            let Some(tab) = pane.and_then(|it_is| it.tabs().of_pane(it_is)).map(|it| it.id) else {
                return;
            };
            let like = it.front_terminal().cloned();
            let fresh = Fresh(editing.agents.clone());
            let tabs = it.open_beside(&session, (tab, name), fresh, window, cx);
            // Nobody looks at them yet, and what they start begins all the same.
            for (_, pane) in it.terminals().filter(|it| tabs.contains(&it.0)) {
                let like = like.clone();
                pane.update(cx, |it, cx| it.starts_unseen(like.as_ref().map(|it| it.read(cx))));
            }
            let terminals = panes_of(it, &tabs);
            // In an agent's task these are its too.
            let agents = &editing.agents;
            let first = terminal.upgrade();
            if first.is_some_and(|it| agents.read(cx).is_proposed(&it)) {
                for pane in terminals.iter().flatten().filter_map(WeakEntity::upgrade) {
                    agents.update(cx, |it, cx| it.marks_proposed(&pane, cx));
                }
            }
            start_commands(editing, commands.clone(), terminals, is_left, cx);
        };
        if crate::tasks::in_its_window(terminal, cx, opens).is_some() {
            return Some(());
        }
        // On its way to another window.
        terminal.upgrade()?;
        cx.background_executor().timer(crate::host::MOMENT).await;
    }
}

/// The panes of these tabs, in the order of a layout's commands.
pub fn panes_of(workspace: &Workspace, tabs: &[TabId]) -> Vec<Option<WeakEntity<TerminalPane>>> {
    let tabs = tabs.iter().filter_map(|it| workspace.tabs().get(*it));
    let panes = tabs.flat_map(|it| workspace.panes_in(it));
    panes.map(|it| it.map(Entity::downgrade)).collect()
}

/// A layout's window as it is opened: its island, and each pane's startup command in the
/// order of its panes.
pub struct Opened {
    pub session: Session,
    pub commands: Vec<Option<String>>,
    /// The worktree's own task is in a container: what these run would be outside it.
    pub is_left: bool,
}

/// Each pane's startup command, typed once its shell waits — after its pin was made again,
/// where it has one — run, or left for the person's Return: all of them where `is_left`.
pub fn start_commands(
    editing: &Editing,
    commands: Vec<Option<String>>,
    terminals: Vec<Option<WeakEntity<TerminalPane>>>,
    is_left: bool,
    cx: &mut Context<Workspace>,
) {
    for (terminal, command) in terminals.into_iter().zip(commands) {
        let (Some(terminal), Some(command)) = (terminal, command) else { continue };
        let clusters = editing.clusters.clone();
        cx.spawn(async move |_, cx| {
            let id = terminal.entity_id();
            let begun = std::time::Instant::now();
            let hold = loop {
                if let Some(hold) = clusters.read_with(cx, |it, _| it.holds_return(id)) {
                    break hold || is_left;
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

// The sheet.

/// One pane of the draft, as the sheet lists it.
struct PaneRow {
    /// Its tab and its place in it, in reading order.
    tab: usize,
    pane: usize,
    folder: String,
    pin: Option<String>,
    /// What starts it: an agent's name, else its startup command, edited here.
    agent: Option<&'static str>,
    command: Option<Entity<Field>>,
}

/// Save Layout…: its name, and each pane's startup command, over the window (Swift's
/// `SaveLayoutView`). A pane with an agent starts its agent; the others' lines are the
/// person's to change before it is kept.
pub struct NameSheet {
    editing: Editing,
    draft: SavedLayout,
    field: Entity<Field>,
    rows: Vec<PaneRow>,
    theme: ChromeTheme,
    said: Option<String>,
    _hearing: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for NameSheet {}

impl Focusable for NameSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

/// What an agent's pane says it starts.
fn agent_words(agent: SavedAgentName) -> &'static str {
    match agent {
        SavedAgentName::Claude => "Claude Code",
        SavedAgentName::Codex => "Codex",
        SavedAgentName::Opencode => "opencode",
        SavedAgentName::Pi => "pi",
        SavedAgentName::Gemini => "Gemini CLI",
    }
}

fn ask_name(editing: &Editing, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let editing = editing.clone();
    let here = workspace.read(cx);
    let suggested = here.tabs().selected().map(|tab| {
        tab.group()
            .and_then(|g| here.tabs().group(g))
            .map_or_else(|| tab.title().to_owned(), |g| g.name.clone())
    });
    let named = suggested.clone().filter(|it| SavedLayout::clean_name(it).is_some());
    let draft = layout_of(named.as_deref().unwrap_or("Layout"), here, &editing.agents, cx);
    let Some(draft) = draft else {
        return tell("There is no tab to save.".into(), window, cx);
    };
    workspace.update(cx, |it, cx| {
        let theme = *it.theme();
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        let view = cx.new(|cx| {
            let field = cx.new(|cx| Field::new("The layout’s name", cx).stops());
            field.update(cx, |it, cx| {
                it.colors = colors;
                if let Some(name) = &suggested {
                    it.set_text(name, cx);
                }
            });
            let mut rows = Vec::new();
            for (t, tab) in draft.tabs.iter().enumerate() {
                for (p, leaf) in tab.panes.leaves().into_iter().enumerate() {
                    let command = leaf.agent.is_none().then(|| {
                        let field = cx.new(|cx| Field::new("nothing — a shell", cx).stops());
                        field.update(cx, |it, cx| {
                            it.colors = colors;
                            it.set_text(leaf.command.as_deref().unwrap_or_default(), cx);
                        });
                        field
                    });
                    rows.push(PaneRow {
                        tab: t,
                        pane: p,
                        folder: if leaf.folder.is_empty() {
                            "./".into()
                        } else {
                            leaf.folder.clone()
                        },
                        pin: leaf.kube_context.clone(),
                        agent: leaf.agent.map(agent_words),
                        command,
                    });
                }
            }
            let fields = std::iter::once(field.clone())
                .chain(rows.iter().filter_map(|it| it.command.clone()));
            let hearing = fields
                .map(|field| {
                    here::subscribe(
                        &field,
                        window,
                        cx,
                        |this: &mut NameSheet, _, event, window, cx| match event {
                            FieldEvent::Entered(_) => this.done(window, cx),
                            FieldEvent::Escaped => cx.emit(DismissEvent),
                            _ => {}
                        },
                    )
                })
                .collect();
            NameSheet { editing, draft, field, rows, theme, said: None, _hearing: hearing }
        });
        it.lay_over(&view, window, cx);
        let described = view.downgrade();
        it.describe_over(move |_, cx| {
            described.upgrade().map_or_else(
                || Node::new("layout").id("layout.save"),
                |it| it.read(cx).describe(cx),
            )
        });
        let pressed = view.downgrade();
        it.press_over(move |id, window, cx| {
            let sheet = pressed.upgrade()?;
            let field = sheet.read(cx).field_of(id)?;
            window.focus(&field.focus_handle(cx), cx);
            Some(Ok(()))
        });
    });
}

impl NameSheet {
    /// The field a scenario's id names: the name's, or a pane's command.
    fn field_of(&self, id: &str) -> Option<Entity<Field>> {
        if id == "layout.name" {
            return Some(self.field.clone());
        }
        self.rows.iter().find(|it| id == command_id(it)).and_then(|it| it.command.clone())
    }

    /// Each tab's panes' commands as typed, in reading order.
    fn commands(&self, cx: &App) -> Vec<Vec<String>> {
        let mut commands: Vec<Vec<String>> = vec![Vec::new(); self.draft.tabs.len()];
        for row in &self.rows {
            let typed = row.command.as_ref().map(|it| it.read(cx).text().to_owned());
            if let Some(tab) = commands.get_mut(row.tab) {
                tab.push(typed.unwrap_or_default());
            }
        }
        commands
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.field.read(cx).text().to_owned();
        if SavedLayout::clean_name(&name).is_none() {
            self.said = Some("A layout needs a name.".into());
            return cx.notify();
        }
        let layout = edited(&self.draft, &name, &self.commands(cx));
        let words = match keep(&self.editing, &layout) {
            Ok(name) => format!("“{name}” is kept. ⌘K’s Open Layout opens it in any checkout."),
            Err(why) => {
                self.said = Some(why);
                return cx.notify();
            }
        };
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| tell(words, window, cx));
    }

    fn describe(&self, cx: &App) -> Node {
        let field = Node::new("field").id("layout.name").text(self.field.read(cx).text());
        let mut node = Node::new("layout").id("layout.save").text("Save Layout").child(field);
        for row in &self.rows {
            let id = format!("layout.pane.{}.{}", row.tab, row.pane);
            let mut pane = Node::new("row").id(&id).text(&row.folder);
            if let Some(pin) = &row.pin {
                pane = pane.child(Node::new("text").text(&format!("⎈ {pin}")));
            }
            pane = match (row.agent, &row.command) {
                (Some(agent), _) => pane.child(Node::new("text").text(&format!("starts {agent}"))),
                (None, Some(field)) => {
                    pane.child(Node::new("field").id(&command_id(row)).text(field.read(cx).text()))
                }
                (None, None) => pane,
            };
            node = node.child(pane);
        }
        if let Some(said) = &self.said {
            node = node.child(Node::new("note").id("layout.note").text(said));
        }
        node
    }

    fn key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn command_id(row: &PaneRow) -> String {
    format!("layout.command.{}.{}", row.tab, row.pane)
}

impl Render for NameSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let small = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let mut list = div()
            .id("layout.panes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(6.0))
            .px(px(14.0))
            .py(px(8.0));
        let mut tab_at = None;
        for row in &self.rows {
            if tab_at != Some(row.tab) {
                tab_at = Some(row.tab);
                let title = self.draft.tabs.get(row.tab).and_then(|it| it.title.clone());
                let title = title.unwrap_or_else(|| format!("Tab {}", row.tab + 1));
                list = list.child(div().pt(px(4.0)).text_color(theme.text2).child(title));
            }
            let folder = div().w(px(110.0)).flex_none().truncate().text_color(theme.text3);
            let starts = match (row.agent, &row.command) {
                (Some(agent), _) => div().child(format!("starts {agent}")),
                (None, Some(field)) => div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.card)
                    .child(field.clone()),
                (None, None) => div(),
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(folder.child(row.folder.clone()))
                    .children(row.pin.clone().map(|it| small(format!("⎈ {it}"))))
                    .child(starts),
            );
        }
        let note = self.said.clone().map(|it| div().text_color(theme.orange_text).child(it));
        let high = px(170.0 + 30.0 * self.rows.len().min(8) as f32);
        let card = over_card("Save Layout", (px(480.0), high), window, &theme)
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .text_size(px(12.5))
            .child(div().px(px(14.0)).pt(px(10.0)).child("Save the island as a layout"))
            .child(over_field(&self.field, &theme))
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .px(px(14.0))
                    .pb(px(10.0))
                    .child(small(
                        "A pane pinned to a production context gets its command typed; Return \
                         is yours."
                            .into(),
                    ))
                    .children(note),
            );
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
        let how = saved.isolation.clone().filter(|it| it != "none");
        let conversation = overterm_agents::start::Conversation::New;
        self.0.update(cx, |it, cx| it.start(pane, agent, conversation, how, cx));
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
    fn beside_a_task_an_agent_is_held_as_the_tasks_is_or_by_more() {
        let held = |own: Option<&str>, task| held(own.map(str::to_owned), task);
        assert_eq!(held(None, None), None);
        assert_eq!(held(Some("sandbox"), None).as_deref(), Some("sandbox"));
        assert_eq!(held(None, Some("sandbox")).as_deref(), Some("sandbox"));
        assert_eq!(held(Some("container"), Some("sandbox")).as_deref(), Some("container"));
        for own in [None, Some("sandbox"), Some("container")] {
            let all = held(own, Some("container:allowed"));
            assert_eq!(all.as_deref(), Some("container:allowed"), "{own:?}");
        }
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

    #[test]
    fn the_sheets_commands_replace_the_shells_and_leave_agents_be() {
        let mut draft = layout();
        let pinned =
            Leaf::new("", None, Some("kubectl get pods".into()), Some("prod".into()), None, None);
        draft.tabs[1].panes = Pane::Pane(pinned);
        let commands =
            vec![vec!["ignored for an agent".into(), "  make serve  ".into()], vec!["".into()]];
        let kept = edited(&draft, "Evening", &commands);
        assert_eq!(kept.name, "Evening");
        assert_eq!(kept.color.as_deref(), Some("green"));
        let first = kept.tabs[0].panes.leaves();
        assert_eq!(first[0].agent, Some(SavedAgentName::Claude));
        assert_eq!(first[0].command, None, "an agent's pane starts its agent");
        assert_eq!(first[0].isolation, Some(saved::Isolation::Sandbox));
        assert_eq!(first[1].command.as_deref(), Some("make serve"));
        assert_eq!(first[1].folder, "api");
        let second = kept.tabs[1].panes.leaves();
        assert_eq!(second[0].command, None, "emptied: a shell");
        assert_eq!(second[0].kube_context.as_deref(), Some("prod"), "its pin stays");
        assert_eq!(kept.tabs[0].focused_pane, Some(1));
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
