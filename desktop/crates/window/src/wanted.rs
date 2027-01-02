//! What of all windows is told where none of them is looked at. It reads every
//! window, so it is for the app and never for a window that is being drawn
//! (`overterm_field::here`).

use gpui::{App, Context, Entity, Hsla, WindowHandle};
use overterm_agents::attention::{Attention, Source};
use overterm_agents::card::Agent;
use overterm_layout::{Mark, PaneId, TabId, Wanted, wanted_first};
use overterm_terminal::TerminalPane;

use crate::closing::windows;
use crate::pane::Pane;
use crate::theme::color;
use crate::workspace::Workspace;

/// How the agents are, a tab each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    pub working: usize,
    /// They want the person.
    pub waiting: usize,
}

/// The tabs that want the person, the first to go to first, and the agents. A
/// muted tab isn't told of.
pub fn wanted(cx: &App) -> (Vec<Wanted>, Agents) {
    let windows = windows(cx);
    let (mut all, mut agents) = (Vec::new(), Agents::default());
    for (at, window) in windows.iter().enumerate() {
        let Ok(it) = window.read(cx) else { continue };
        for tab in it.tabs.iter() {
            let mut panes = tab.panes.leaves().into_iter().filter_map(|id| it.panes.get(&id));
            let agent = panes.find_map(Pane::agent);
            let mark = tab.activity.mark();
            if agent.is_some() {
                agents.working += usize::from(tab.activity.is_working());
                agents.waiting += usize::from(mark == Mark::Waiting);
            }
            if mark == Mark::None || tab.muted {
                continue;
            }
            all.push(Wanted {
                tab: tab.id,
                title: tab.title().to_owned(),
                mark,
                note: tab.activity.note().map(str::to_owned),
                since: tab.activity.waiting_since(),
                agent: agent.map(|it| it.name()),
                window: (windows.len() > 1).then_some(at + 1),
            });
        }
    }
    wanted_first(&mut all);
    (all, agents)
}

/// A tab that has something to say, for a list of all that waits.
#[derive(Clone)]
pub struct Waits {
    pub tab: TabId,
    /// The one of its panes that says it.
    pub pane: PaneId,
    pub title: String,
    pub attention: Attention,
    /// That runs in this pane, as those who read its screen call it.
    pub agent: Option<Agent>,
    pub terminal: Option<Entity<TerminalPane>>,
    pub group: Option<(String, Hsla)>,
    /// Which window it is in, from 1, where there are several.
    pub window: Option<usize>,
}

/// All of them, in the order of the windows and their tabs. A muted one too: who
/// looks at the list asks for it.
pub fn waits(cx: &App) -> Vec<Waits> {
    let mut all = every_tab(cx);
    all.retain(|it| has_a_word(&it.attention));
    all
}

/// Something waits there, whether the person has seen it or not.
fn has_a_word(it: &Attention) -> bool {
    const STANDING: [Source; 3] = [Source::Tool, Source::Terraform, Source::Checks];
    it.needs_you() || STANDING.iter().any(|from| it.standing(*from).is_some())
}

/// Every tab, whether it has something to say or not. Of one that has nothing the pane
/// is that of its first agent, else the one that the keyboard is in.
pub fn every_tab(cx: &App) -> Vec<Waits> {
    let windows = windows(cx);
    let mut all = Vec::new();
    for (at, window) in windows.iter().enumerate() {
        let Ok(it) = window.read(cx) else { continue };
        for tab in it.tabs.iter() {
            let attention = it.attention(tab.id).cloned().unwrap_or_default();
            let runs = |id: &PaneId| it.panes.get(id).is_some_and(|it| it.agent().is_some());
            let agents = tab.panes.leaves().into_iter().find(runs);
            let pane = match has_a_word(&attention) || runs(&tab.told_by()) {
                true => tab.told_by(),
                false => agents.unwrap_or(tab.focused),
            };
            let about = it.panes.get(&pane);
            let group = tab.group().and_then(|id| it.tabs.group(id));
            all.push(Waits {
                tab: tab.id,
                pane,
                title: tab.title().to_owned(),
                attention,
                agent: about.and_then(Pane::agent).map(known),
                terminal: about.and_then(|it| it.terminal().cloned()),
                group: group.map(|it| (it.name.clone(), color(it.color.rgb()))),
                window: (windows.len() > 1).then_some(at + 1),
            });
        }
    }
    all
}

pub(crate) fn known(agent: overterm_layout::Agent) -> Agent {
    use overterm_layout::Agent as Known;
    match agent {
        Known::Claude => Agent::Claude,
        Known::Codex => Agent::Codex,
        Known::Opencode => Agent::Opencode,
        Known::Pi => Agent::Pi,
        Known::Gemini => Agent::Gemini,
    }
}

impl Workspace {
    /// What the tab says is let go of, as if the person had looked at it.
    pub fn let_go(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.look_at(tab, cx);
    }
}

/// To a tab in whichever window it is, with the app in front. If it wants the person,
/// to the one of its panes that does.
pub fn go_to_tab(tab: TabId, cx: &mut App) {
    cx.activate(true);
    let is_closing = |it: &Workspace| it.tabs.closing().iter().any(|it| it.tab.id == tab);
    let is_in = |it: &Workspace| it.tabs.get(tab).is_some() || is_closing(it);
    let has = |it: &WindowHandle<Workspace>| it.read(cx).is_ok_and(is_in);
    let Some(window) = windows(cx).into_iter().find(has) else { return };
    let _ = window.update(cx, |workspace, window, cx| {
        window.activate_window();
        // One that was closed a moment ago runs on: it is that one again.
        if is_closing(workspace) {
            workspace.bring_back(tab, window, cx);
        }
        let wants = workspace.tabs.get(tab).filter(|it| it.activity.needs_attention());
        match wants.map(|it| it.told_by()) {
            Some(pane) => workspace.go_to_pane(pane, window, cx),
            None => workspace.go_to(tab, window, cx),
        }
    });
}

/// To a tab, with its Tab Info open.
pub fn show_info(tab: TabId, cx: &mut App) {
    go_to_tab(tab, cx);
    let has = |it: &WindowHandle<Workspace>| {
        it.read(cx).is_ok_and(|it| it.tabs.selected_id() == Some(tab))
    };
    let Some(window) = windows(cx).into_iter().find(has) else { return };
    let _ = window.update(cx, |it, window, cx| it.open_info(tab, window, cx));
}
