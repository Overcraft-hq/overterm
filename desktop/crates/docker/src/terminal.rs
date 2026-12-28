//! The detail's Terminal tab: a container's shell inside its detail, so the
//! person stays on the page (`e`). A terminal of the window's making in no
//! tab (`Workspace::loose_terminal`), its line `exec docker exec -it …`, one
//! a container, kept while the window lives — through another container,
//! another tab of the detail, the page hidden — and closed on purpose: the
//! tab's ×, asked first, or Move to a Tab, which hands the live terminal to
//! the strip. Swift's `DockerTerminals`.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable as _, Subscription, Window, div, prelude::*,
    px,
};
use overterm_docker::commands;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::{Confirmation, Icon, button, push, tip};

use crate::page::{DockerPage, Tab};
use crate::panel::Typed;

/// Said when the window could make no terminal.
pub const NO_TERMINAL: &str = "No terminal could be opened here.";

pub struct Shell {
    /// The container's name when it was opened: what the tab and the
    /// questions say.
    pub name: String,
    pub folder: Option<std::path::PathBuf>,
    pub pane: Entity<TerminalPane>,
    /// Its shell ended — the container's shell exited, or the container
    /// stopped: its last screen kept until it is closed or opened again.
    pub ended: bool,
    _hears: Subscription,
}

/// The container ids whose shells go by themselves: ended, and their
/// container no longer listed. A live one stays whatever the list says — a
/// reconnecting engine lists nothing for a moment; its exec ends by itself
/// when the container really goes.
pub fn prunable<'a>(
    shells: impl Iterator<Item = (&'a String, bool)>,
    listed: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    shells.filter(|(id, ended)| *ended && !listed(id)).map(|it| it.0.clone()).collect()
}

/// What the tab's × asks: always, as a tab's close does by default.
pub fn close_question(name: &str, ended: bool) -> (String, String) {
    let title = format!("Close the shell in “{name}”?");
    match ended {
        true => (title, "Its shell has ended.".into()),
        false => (title, "It is still running inside the container. Closing ends it.".into()),
    }
}

impl DockerPage {
    /// The container's shell in its detail: the live one shown, else one
    /// opened.
    pub fn open_shell_here(
        &mut self,
        container: &ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shells.get(&container.id).is_some_and(|it| !it.ended) {
            return self.show_shell(&container.id, window, cx);
        }
        if container.container_state() != ContainerState::Running {
            return self.refuse(
                format!("{} isn't running: a shell needs it running", container.name()),
                cx,
            );
        }
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let command = commands::embedded_shell(container, endpoint.as_ref());
        let folder = container.compose_working_dir().map(std::path::PathBuf::from);
        let typed = Typed { line: command, folder: folder.clone() };
        let opens = self.open_shell.clone();
        let opened = self.window.update(cx, |it, cx| opens(it, typed, window, cx));
        let Ok(Ok(pane)) = opened else { return self.refuse(NO_TERMINAL, cx) };
        let id = container.id.clone();
        let _hears = cx.subscribe(&pane, move |this, _, event: &PaneEvent, cx| {
            if matches!(event, PaneEvent::Closed)
                && let Some(shell) = this.shells.get_mut(&id)
            {
                shell.ended = true;
                cx.notify();
            }
        });
        let name = container.name();
        let shell = Shell { name, folder, pane, ended: false, _hears };
        self.shells.insert(container.id.clone(), shell);
        self.show_shell(&container.id, window, cx);
    }

    /// The page on the container, its Terminal tab showing, the keyboard in it.
    pub fn show_shell(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = crate::rows::Name::Container(id.to_owned());
        if self.section != crate::rows::Section::Containers {
            self.go(crate::rows::Section::Containers, window, cx);
        }
        self.part_mut().listing.chosen.one(name.clone());
        self.open_detail(name, cx);
        self.set_tab(Tab::Terminal, cx);
        if let Some(shell) = self.shells.get(id) {
            window.focus(&shell.pane.focus_handle(cx), cx);
        }
    }

    /// The tab's ×: asked, then closed — which ends its shell.
    pub fn close_shell(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.get(id) else { return };
        let (title, line) = close_question(&shell.name, shell.ended);
        let asks = Confirmation {
            title: title.into(),
            lines: vec![line.into()],
            button: "Close".into(),
            is_destructive: !shell.ended,
            ..Confirmation::default()
        };
        let id = id.to_owned();
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.end_shell(&id, window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Closed: its terminal dropped, which ends its pty.
    pub fn end_shell(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.shells.remove(id).is_none() {
            return;
        }
        if self.tab == Tab::Terminal && self.opened == Some(crate::rows::Name::Container(id.into()))
        {
            self.set_tab(Tab::Overview, cx);
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Move to a Tab: the live shell handed to the strip, the detail back on
    /// its Overview.
    pub fn move_shell_to_tab(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shells.remove(id) else { return };
        if self.tab == Tab::Terminal {
            self.set_tab(Tab::Overview, cx);
        }
        let (pane, folder) = (shell.pane.clone(), shell.folder.clone());
        drop(shell);
        // The strip's tab in front hides the page, which is being updated now.
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.adopt_terminal(pane, folder, window, cx));
        });
        cx.notify();
    }

    /// Ended ones whose container is gone: nothing to open again.
    pub(crate) fn prune_shells(&mut self, cx: &gpui::App) {
        if self.shells.is_empty() {
            return;
        }
        let snapshot = &self.hub.read(cx).snapshot;
        let listed = |id: &str| snapshot.containers.iter().any(|it| it.id == id);
        let shells = self.shells.iter().map(|(id, it)| (id, it.ended));
        for id in prunable(shells, &listed) {
            self.shells.remove(&id);
        }
    }

    /// The tab as drawn: the live shell under its line, or the way to open one.
    pub fn terminal_tab(&self, container: &ContainerSummary, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let is_running = container.container_state() == ContainerState::Running;
        let Some(shell) = self.shells.get(&container.id) else {
            let words = match is_running {
                true => {
                    "A shell in the container, here in its detail: it stays open while you \
                    look at other containers, and Move to a Tab puts it in the strip."
                }
                false => "It isn't running.",
            };
            let open = is_running.then(|| {
                let container = container.clone();
                push("Open a Shell", true, &theme)
                    .debug_selector(|| "docker.terminal.open".into())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_shell_here(&container, window, cx);
                    }))
            });
            return div()
                .id("terminal tab")
                .debug_selector(|| "docker.terminal.empty".into())
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .p(px(24.0))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("No shell open"))
                .child(div().max_w(px(380.0)).text_center().text_color(theme.text2).child(words))
                .children(open)
                .into_any_element();
        };
        let id = container.id.clone();
        let said = match shell.ended {
            true => format!("The shell in “{}” ended.", shell.name),
            false => format!("A shell in “{}”", shell.name),
        };
        let again = shell.ended.then(|| {
            let container = container.clone();
            let help =
                if is_running { "A new shell in the container, here" } else { "It isn't running." };
            push("Open Again", false, &theme)
                .h(px(22.0))
                .debug_selector(|| "docker.terminal.again".into())
                .tooltip(tip(help, &theme))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.shells.remove(&container.id);
                    this.open_shell_here(&container, window, cx);
                }))
        });
        let moves = (!shell.ended).then(|| {
            let id = id.clone();
            push("Move to a Tab", false, &theme)
                .h(px(22.0))
                .debug_selector(|| "docker.terminal.move".into())
                .tooltip(tip("This shell, still running, in a terminal tab of its own", &theme))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.move_shell_to_tab(&id, window, cx);
                }))
        });
        let help = match shell.ended {
            true => "Close this tab's shell",
            false => "Close this shell — it ends inside the container; asked first",
        };
        let close = button("close shell", Icon::CLOSE, px(20.0), help, &theme)
            .debug_selector(|| "docker.terminal.close".into())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.close_shell(&id, window, cx);
            }));
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(30.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .child(div().flex_1().min_w_0().truncate().text_color(theme.text2).child(said))
            .children(again)
            .children(moves)
            .child(close);
        div()
            .id("terminal tab")
            .debug_selector(|| "docker.terminal.pane".into())
            .size_full()
            .flex()
            .flex_col()
            .child(line)
            .child(div().flex_1().min_h_0().child(shell.pane.clone()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ended_shell_goes_with_its_container_and_a_live_one_stays() {
        let shells = [("a".to_owned(), true), ("b".to_owned(), false), ("c".to_owned(), true)];
        let listed = |id: &str| id == "c";
        let gone = prunable(shells.iter().map(|(id, ended)| (id, *ended)), &listed);
        assert_eq!(gone, ["a"]);
    }

    #[test]
    fn the_close_says_whether_it_still_runs() {
        assert_eq!(close_question("web", true).1, "Its shell has ended.");
        assert!(close_question("web", false).1.contains("Closing ends it"));
        assert_eq!(close_question("web", false).0, "Close the shell in “web”?");
    }
}
