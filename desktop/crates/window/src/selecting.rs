//! What is done with text that was selected in a terminal: the strip over it, and handing
//! it to an agent (#162). The strip comes when the mouse is let go of and goes with the next
//! press or once something of it was done; a selection made by keys has none.

use gpui::{App, Context, SharedString, WeakEntity, Window, div, prelude::*, px};
use overterm_agents::brief::{Brief, Came, fenced};
use overterm_agents::card::Agent;
use overterm_layout::PaneId;

use crate::ChromeTheme;
use crate::commands::{AskSelection, command};
use crate::corner::Corner;
use crate::panel::Selected;
use crate::wanted::known;
use crate::workspace::Workspace;

#[derive(Clone, Copy)]
enum Does {
    Ask,
    Copy,
    CopyFenced,
    Keep,
    Search,
}

impl Workspace {
    /// Hands something to an agent, once the person said to which and with what. The one
    /// way in for every page: it says what it has to say, and no more.
    pub fn ask_agent(&mut self, brief: Brief, window: &mut Window, cx: &mut Context<Self>) {
        self.host.clone().ask_agent(brief, self, window, cx);
    }

    /// The agents that run in this window, in the strip's order, those of the tab in front
    /// first, and the names of their tabs. Not `but`: one isn't asked about what it says
    /// itself.
    pub fn agents_to_ask(&self, but: Option<PaneId>) -> Vec<(PaneId, Agent, String)> {
        let selected = self.tabs.selected_id();
        let panes = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.leaves().into_iter().map(move |it| (tab, it)));
        let agents = panes.filter(|(_, pane)| Some(*pane) != but).filter_map(|(tab, pane)| {
            let agent = self.panes.get(&pane).filter(|it| !it.is_suspended())?.agent()?;
            Some((Some(tab.id) != selected, (pane, known(agent), tab.title().to_owned())))
        });
        let mut agents: Vec<_> = agents.collect();
        agents.sort_by_key(|it| it.0);
        agents.into_iter().map(|it| it.1).collect()
    }

    /// An agent in a tab of its own, begun in `folder`, or in that of the tab in front.
    pub fn open_agent(
        &mut self,
        agent: Agent,
        folder: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Entity<overterm_terminal::TerminalPane>> {
        let folder = folder.or_else(|| self.directory().map(ToOwned::to_owned));
        self.open_agent_tab((agent, false), folder, self.tabs.selected_id(), window, cx);
        self.front_terminal().cloned()
    }

    /// What is selected in the pane in front goes to an agent.
    pub(crate) fn ask_about_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(front) = self.front() {
            self.ask_about(front, window, cx);
        }
    }

    pub(crate) fn ask_about(&mut self, id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let brief = self.brief_of(id, cx).filter(|it| !it.is_empty());
        let Some(brief) = brief else {
            // A key that seems dead is pressed again and again.
            let key = command::<AskSelection>().key(&self.settings.keybinds, cx);
            let key = key.map_or_else(String::new, |it| format!("{it} "));
            let words = format!(
                "Select some text in the terminal first. {key}hands it to an agent, with the \
                 command that it came from."
            );
            let corner = Corner { title: "Ask an Agent".into(), words: words.into(), open: None };
            self.show_corner(corner, |_, _, _| (), window, cx);
            return;
        };
        self.ask_agent(brief, window, cx);
    }

    fn brief_of(&self, id: PaneId, cx: &App) -> Option<Brief> {
        let pane = self.panes.get(&id)?;
        let terminal = pane.terminal()?.read(cx);
        let text = terminal.selected_text()?;
        // What an agent shows came from no command of the person's.
        let came = terminal.selected_of().filter(|_| pane.agent().is_none());
        let came = came.map(|it| Came { line: it.line, exit: it.exit });
        Some(Brief { folder: pane.directory.clone(), ..Brief::selected(&text, came) })
    }

    fn selected(&mut self, id: PaneId, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.panes.get(&id).and_then(|it| it.terminal()).cloned() else {
            return;
        };
        let text = terminal.update(cx, |it, cx| {
            it.unpick(cx);
            it.selected_text()
        });
        let Some(text) = text else { return };
        match does {
            Does::Ask => self.ask_about(id, window, cx),
            Does::Copy => terminal.update(cx, |it, cx| it.copy(window, cx)),
            Does::CopyFenced => self.copy(fenced(&text), cx),
            Does::Keep => {
                let Some(pane) = self.panes.get(&id).filter(|it| !it.has_secrets()) else { return };
                // What an agent shows came from no command of the person's.
                let ran = terminal.read(cx).selected_of().filter(|_| pane.agent().is_none());
                let (command, folder) = (ran.map(|it| it.line), pane.directory.clone());
                self.keep_text(Selected { text, command, folder }, window, cx);
            }
            Does::Search => cx.open_url(&searched(&text)),
        }
    }

    /// Whether a panel takes a text now: a note does.
    pub fn may_keep_text(&self, cx: &App) -> bool {
        self.panels.iter().any(|it| it.takes_text(cx).is_some())
    }

    /// Puts a text into something of a panel's, which says where it went wrong itself.
    pub fn keep_text(&self, text: Selected, window: &mut Window, cx: &mut App) {
        if let Some(panel) = self.panels.iter().find(|it| it.takes_text(cx).is_some()) {
            panel.clone().take_text(text, window, cx);
        }
    }

    /// The strip over what is selected in a pane. Asked by the pane as it is drawn, so the
    /// window can be read, but not from within its own drawing.
    pub(crate) fn selection_strip(
        this: &WeakEntity<Self>,
        id: PaneId,
        cx: &App,
    ) -> Option<gpui::AnyElement> {
        let it = this.upgrade()?;
        let it = it.read(cx);
        let ask = command::<AskSelection>();
        let key = ask.key(&it.settings.keybinds, cx);
        let theme = it.theme;
        let part = |name: &'static str, words: SharedString, does: Does| {
            let this = this.clone();
            part(name, words, &theme)
                .when(matches!(does, Does::Ask), |it| {
                    it.bg(theme.accent.opacity(0.25)).font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |it, cx| it.selected(id, does, window, cx));
                })
        };
        let ask = part("ask an agent", crate::card::with_key("Ask an Agent", key), Does::Ask);
        // What Terraform keeps secret is kept in no file.
        let may_keep = it.panes.get(&id).is_some_and(|it| !it.has_secrets());
        let keep = it.panels.iter().filter(|_| may_keep).find_map(|it| it.takes_text(cx));
        let keep = keep.map(|words| part("keep it", words.into(), Does::Keep));
        let strip = div()
            .flex()
            .gap(px(2.0))
            .p(px(4.0))
            .rounded(px(9.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .shadow_md()
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(ask)
            .child(part("copy it", "Copy".into(), Does::Copy))
            .child(part("copy it fenced", "Copy as Markdown".into(), Does::CopyFenced))
            .children(keep)
            .child(part("search for it", "Search the Web".into(), Does::Search));
        Some(strip.into_any_element())
    }

    /// Whether the key of it has something to go to: a terminal in front.
    pub(crate) fn can_ask_about_selection(&self) -> bool {
        self.page.is_none() && self.front_terminal().is_some()
    }
}

/// A press on one leaves the keyboard in the terminal.
fn part(name: &'static str, words: SharedString, theme: &ChromeTheme) -> gpui::Stateful<gpui::Div> {
    let hovered = theme.row_hovered;
    div()
        .id(name)
        .debug_selector(move || name.into())
        .role(gpui::accesskit::Role::Button)
        .aria_label(words.clone())
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .whitespace_nowrap()
        .hover(move |it| it.bg(hovered))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
        .child(words)
}

/// The address that searches for a text. Of a long one the start.
fn searched(text: &str) -> String {
    const LONGEST: usize = 500;
    let mut address = "https://duckduckgo.com/?q=".to_owned();
    let words: Vec<_> = text.split_whitespace().collect();
    let words: String = words.join(" ").chars().take(LONGEST).collect();
    for byte in words.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                address.push(char::from(byte));
            }
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_searched_as_it_is() {
        let address = "https://duckduckgo.com/?q=";
        assert_eq!(searched(" a b&c\n#é "), format!("{address}a%20b%26c%20%23%C3%A9"));
        assert!(searched(&"x".repeat(9000)).len() < 600);
    }
}
