//! What a window does when it is asked, by a key, by a menu or by the system's
//! bar of them: each once, with its words, its key, and whether there is
//! anything to do it for now.

use std::any::TypeId;
use std::sync::LazyLock;

use ghostty_config::{Action, GotoSplit, Keybinds, NewSplit};
use gpui::{App, Context, Div, SharedString, Window, actions, prelude::*};

use overterm_agents::card::Agent;
use overterm_field::{chosen, edit};

use crate::card::with_key;
use crate::keys;
use crate::menu::MenuItem;
use crate::workspace::Workspace;

actions!(
    window,
    [
        NewWindow,
        NewTab,
        NewClaudeTab,
        NewCodexTab,
        NewOpencodeTab,
        NewPiTab,
        NewGeminiTab,
        /// A worktree with a branch of its own, and an agent in it.
        NewTask,
        /// For the agent in the tab in front, sent when its turn is over.
        QueuePrompt,
        PinTab,
        /// A link that any page or message can hold, and that goes to this tab.
        CopyLink,
        MuteTab,
        MarkUnread,
        SaveAll,
        Close,
        /// The tab closed last, or what is left of it, back.
        ReopenTab,
        CloseWindow,
        /// To the tab that has waited longest for you.
        NextAttention,
        /// What runs in the tab stopped where it is, or let go on.
        SuspendTab,
        /// Every tab at once, small.
        TabPeek,
        /// One list of everything to go to or to do.
        CommandPalette,
        /// One query over the terminal, the checkout's files and what they
        /// say, and the other panes.
        SearchTerminalAndFiles,
        /// What was copied lately, to paste again.
        ClipboardHistory,
        /// What runs in the tab in front, under it.
        TabInfo,
        ToggleSidebar,
        GoToGroup1,
        GoToGroup2,
        GoToGroup3,
        GoToGroup4,
        GoToGroup5,
        GoToGroup6,
        GoToGroup7,
        GoToGroup8,
        GoToGroup9,
        /// The tabs that are marked, or the one in front, as an island.
        GroupTabs,
        SwitchGroup,
        /// Only the island you are in, or all of them again.
        FocusGroup,
        StashGroup,
        /// One line for every tab of the island you are in.
        Broadcast,
        SplitRight,
        SplitDown,
        SplitBestFit,
        NextPane,
        PreviousPane,
        ZoomPane,
        EqualizePanes,
        SwapPanes,
        RotateSplit,
        MovePaneOut,
        RenamePane,
        /// The keyboard to the sidebar, or back to what is in front.
        FocusSidebar,
        FocusFront,
        NextColumn,
        PreviousColumn,
        Minimize,
        Zoom,
        NextTab,
        PreviousTab,
        /// To where you were before, over tabs.
        GoBack,
        GoForward,
        MoveTabOut,
        /// The island the tab in front is in, with all its tabs.
        MoveGroupOut,
        /// What is selected in the terminal in front, to an agent.
        AskSelection,
        /// What the last command in the pane in front printed, on the clipboard.
        CopyLastOutput,
        /// The last command in the pane in front typed again; Return is the person's.
        RerunLastCommand,
        /// What the pane in front has run, newest first.
        PaneCommands,
        CopyMode,
        /// Nothing: of two keys the second was not meant, or there is nothing
        /// to do what a key does for.
        Nevermind,
    ]
);

type Can = fn(&Workspace, &Window, &App) -> bool;

/// What a pane's commands are asked for ([`crate::Host::pane_commands`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocks {
    CopyOutput,
    Rerun,
    List,
}

/// A terminal is in front, and nothing is asked over it.
fn has_terminal(it: &Workspace, _: &Window, _: &App) -> bool {
    it.front_terminal().is_some() && !it.has_sheet()
}

type Run = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

enum Does {
    /// What Ghostty does too, on the key the person has it on there.
    Ghostty(Action),
    Own(Can, Run),
}

pub struct Command {
    /// The app people have now has it by this name in the file of their keys.
    pub id: &'static str,
    /// As the system's bar of menus says it, which knows of nothing.
    pub title: &'static str,
    /// As a menu says it that is about the thing itself: before it is so, and
    /// when it is.
    about: Option<[&'static str; 2]>,
    kind: TypeId,
    action: fn() -> Box<dyn gpui::Action>,
    does: Does,
    /// On a Mac, and elsewhere.
    keys: Option<(&'static str, Option<&'static str>)>,
}

impl Command {
    fn new<A: gpui::Action + Default>(id: &'static str, title: &'static str, does: Does) -> Self {
        let action = || Box::new(A::default()) as Box<dyn gpui::Action>;
        Self { id, title, about: None, kind: TypeId::of::<A>(), action, does, keys: None }
    }

    fn about(self, to: &'static str, back: &'static str) -> Self {
        Self { about: Some([to, back]), ..self }
    }

    fn on(self, mac: &'static str, other: Option<&'static str>) -> Self {
        Self { keys: Some((mac, other)), ..self }
    }

    pub fn action(&self) -> Box<dyn gpui::Action> {
        (self.action)()
    }

    pub(crate) fn when(&self, is_so: bool) -> &'static str {
        self.about.map_or(self.title, |it| it[usize::from(is_so)])
    }

    /// The keys it has here that aren't Ghostty's: ours, or those the person chose.
    pub(crate) fn own_keys(&self, cx: &App) -> Vec<String> {
        let ours = self.keys.and_then(|(mac, other)| keys::here(mac, other));
        let mut keys = chosen::keys(self.id, ours.as_slice(), cx);
        // One key of what Ghostty does is among Ghostty's.
        if self.ghostty().is_some() {
            keys.retain(|it| it.contains(' '));
        }
        keys
    }

    /// Its own key on Linux and Windows, whatever this is.
    #[cfg(test)]
    pub(crate) fn elsewhere(&self) -> Option<&'static str> {
        self.keys?.1
    }

    /// What of Ghostty's it is.
    pub fn ghostty(&self) -> Option<&Action> {
        match &self.does {
            Does::Ghostty(action) => Some(action),
            Does::Own(..) => None,
        }
    }

    /// Its key as a person reads it, while it has one.
    pub(crate) fn key(&self, theirs: &Keybinds, cx: &App) -> Option<String> {
        match &self.does {
            Does::Ghostty(action) => {
                let two = || keys::words_of_own(self.own_keys(cx).first()?, &*self.action(), cx);
                keys::words_of(action, theirs).or_else(two)
            }
            Does::Own(..) => keys::words_of_own(self.own_keys(cx).first()?, &*self.action(), cx),
        }
    }

    /// Done as its menu item does it, or why it can't be now.
    pub fn perform(
        &self,
        it: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Result<(), String> {
        if !self.can(it, window, cx) {
            return Err(format!("{} can't be done now", self.title));
        }
        self.run(it, window, cx);
        Ok(())
    }

    fn can(&self, it: &Workspace, window: &Window, cx: &App) -> bool {
        match &self.does {
            Does::Ghostty(action) => it.can(action),
            Does::Own(can, _) => can(it, window, cx),
        }
    }

    fn run(&self, it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        match &self.does {
            Does::Ghostty(action) => {
                it.perform(action, window, cx);
            }
            Does::Own(_, run) => run(it, window, cx),
        }
    }
}

/// The one that does this.
pub fn command<A: gpui::Action>() -> &'static Command {
    let mut all = ALL.iter();
    all.find(|it| it.kind == TypeId::of::<A>()).expect("in the list")
}

/// The one an action of a menu is, if it is the window's.
pub(crate) fn command_of(action: &dyn gpui::Action) -> Option<&'static Command> {
    ALL.iter().find(|it| it.kind == action.as_any().type_id())
}

pub(crate) fn all() -> &'static [Command] {
    &ALL
}

/// The one that is called so in the file of a person's keys.
pub fn named(id: &str) -> Option<&'static Command> {
    ALL.iter().find(|it| it.id == id)
}

fn ghostty<A: gpui::Action + Default>(
    id: &'static str,
    title: &'static str,
    action: Action,
) -> Command {
    Command::new::<A>(id, title, Does::Ghostty(action))
}

fn own<A: gpui::Action + Default>(
    id: &'static str,
    title: &'static str,
    can: Can,
    run: Run,
) -> Command {
    Command::new::<A>(id, title, Does::Own(can, run))
}

/// To the island at a place in the strip, from 1.
macro_rules! to_group {
    ($action:ident, $at:literal) => {
        own::<$action>(
            concat!("groups.goto", $at),
            concat!("Go to Group ", $at),
            |it, _, _| it.group_at($at).is_some(),
            |it, window, cx| it.go_to_group($at, window, cx),
        )
        .on(concat!("ctrl-cmd-", $at), Some(concat!("ctrl-shift-g ", $at)))
    };
}

/// A tab with this agent in it.
macro_rules! new_agent {
    ($action:ident, $agent:ident, $id:literal, $title:literal) => {
        own::<$action>(
            $id,
            $title,
            |_, _, _| true,
            |it, window, cx| {
                it.new_agent_tab(Agent::$agent, window, cx);
            },
        )
    };
}

fn is_split(it: &Workspace, _: &Window, _: &App) -> bool {
    it.can(&Action::EqualizeSplits)
}

fn is_there(it: &Workspace, _: &Window, _: &App) -> bool {
    !it.tabs.is_empty()
}

fn has_group(it: &Workspace, _: &Window, _: &App) -> bool {
    it.here().is_some()
}

/// Elsewhere than on a Mac every key is with Ctrl and Shift, which a program in
/// a terminal is never sent; what would need another has none. The islands'
/// are two, one after the other: the letters are used up. None is one that the
/// editor has. Which key is whose there is decided in one list, the settings'
/// (docs/rust.md, Keys): this one follows it.
static ALL: LazyLock<Vec<Command>> = LazyLock::new(|| {
    vec![
        ghostty::<NewWindow>("window.new", "New Window", Action::NewWindow),
        ghostty::<NewTab>("tabs.new", "New Tab", Action::NewTab),
        new_agent!(NewClaudeTab, Claude, "tabs.newClaude", "New Claude Tab")
            .on("alt-cmd-c", Some("ctrl-shift-x c")),
        new_agent!(NewCodexTab, Codex, "tabs.newCodex", "New Codex Tab")
            .on("alt-cmd-x", Some("ctrl-shift-x x")),
        new_agent!(NewOpencodeTab, Opencode, "tabs.newOpencode", "New opencode Tab")
            .on("alt-cmd-o", Some("ctrl-shift-x shift-o")),
        new_agent!(NewPiTab, Pi, "tabs.newPi", "New pi Tab"),
        new_agent!(NewGeminiTab, Gemini, "tabs.newGemini", "New Gemini Tab"),
        own::<NewTask>(
            "tasks.new",
            "New Task…",
            |it, _, _| !it.has_sheet(),
            |it, window, cx| it.host.clone().new_task(it, window, cx),
        )
        .on("cmd-shift-n", Some("ctrl-shift-x shift-n")),
        own::<QueuePrompt>(
            "agents.queuePrompt",
            "Queue a Prompt for This Agent…",
            |it, _, _| !it.has_sheet() && it.agents_pane().is_some(),
            |it, window, cx| {
                if let Some(pane) = it.agents_pane() {
                    it.host.clone().queue_prompt(pane, it, window, cx);
                }
            },
        ),
        own::<CopyLink>(
            "tabs.copyLink",
            "Copy Link to Tab",
            |it, _, _| it.link_to_front().is_some(),
            |it, _, cx| {
                if let Some(link) = it.link_to_front() {
                    it.copy(link, cx);
                }
            },
        ),
        own::<PinTab>("tabs.pin", "Pin / Unpin Tab", is_there, |it, window, cx| {
            if let Some((id, pinned)) = it.tabs.selected().map(|it| (it.id, it.is_pinned())) {
                it.set_pinned(id, !pinned, window, cx);
            }
        })
        .about("Pin Tab", "Unpin Tab"),
        own::<MuteTab>("tabs.mute", "Mute / Unmute Tab", is_there, |it, window, cx| {
            if let Some(id) = it.tabs.selected_id() {
                it.change(id, |tab| tab.muted = !tab.muted, window, cx);
            }
        })
        .about("Mute Tab", "Unmute Tab"),
        own::<MarkUnread>(
            "tabs.markUnread",
            "Mark Tab as Unread",
            |it, _, _| it.tabs.selected().is_some_and(|it| !it.activity.needs_attention()),
            |it, _, cx| {
                if let Some(id) = it.tabs.selected_id() {
                    it.mark_unread(id, cx);
                }
            },
        )
        .about("Mark as Unread", "Mark as Unread"),
        own::<SuspendTab>(
            "tabs.suspend",
            "Suspend / Resume Tab",
            |it, _, _| it.tabs.selected_id().is_some_and(|id| it.can_suspend(id)),
            Workspace::toggle_suspended,
        )
        .about("Suspend Tab", "Resume Tab"),
        own::<SaveAll>(
            "file.saveAll",
            "Save All",
            |it, _, cx| it.is_any_unsaved(cx),
            |_, _, cx| cx.defer(crate::files::save_all),
        )
        .on("alt-cmd-s", None),
        ghostty::<Close>("tabs.close", "Close", Action::CloseSurface)
            .about("Close Tab", "Close Pane"),
        own::<ReopenTab>(
            "tabs.reopenClosed",
            "Reopen Closed Tab",
            |it, _, _| it.can_reopen(),
            Workspace::reopen,
        )
        .on("cmd-shift-t", Some("ctrl-shift-r")),
        ghostty::<CloseWindow>("window.close", "Close Window", Action::CloseWindow),
        own::<NextAttention>(
            "tabs.nextAttention",
            "Next Failure or Tab That Needs You",
            |it, _, cx| it.has_next(cx),
            Workspace::next_attention,
        )
        .on("alt-cmd-down", Some("ctrl-shift-y")),
        own::<AskSelection>(
            "agents.askSelection",
            "Ask an Agent About the Selection",
            |it, _, _| it.can_ask_about_selection(),
            Workspace::ask_about_selection,
        )
        .on("cmd-l", Some("ctrl-shift-d")),
        own::<CopyLastOutput>(
            "terminal.copyOutput",
            "Copy the Last Command's Output",
            has_terminal,
            |it, window, cx| it.host.clone().pane_commands(Blocks::CopyOutput, it, window, cx),
        )
        .on("shift-cmd-c", Some("ctrl-shift-x shift-c")),
        own::<RerunLastCommand>(
            "terminal.rerun",
            "Run the Last Command Again",
            has_terminal,
            |it, window, cx| it.host.clone().pane_commands(Blocks::Rerun, it, window, cx),
        )
        .on("cmd-r", Some("ctrl-shift-x shift-l")),
        own::<PaneCommands>(
            "terminal.commands",
            "Commands Run in This Pane…",
            has_terminal,
            |it, window, cx| it.host.clone().pane_commands(Blocks::List, it, window, cx),
        )
        .on("shift-cmd-h", Some("ctrl-shift-h")),
        own::<CopyMode>(
            "terminal.copyMode",
            "Copy Mode",
            |it, _, cx| it.can_copy_mode(cx),
            Workspace::toggle_copy_mode,
        )
        .on("shift-cmd-x", Some("ctrl-shift-x shift-x")),
        own::<TabInfo>("tabs.info", "Tab Info", is_there, Workspace::toggle_info)
            .on("ctrl-cmd-i", Some("ctrl-shift-x t")),
        own::<CommandPalette>(
            "palette.show",
            "Command Palette",
            |it, _, _| !it.has_sheet(),
            |it, window, cx| it.host.clone().palette(it, window, cx),
        )
        .on("cmd-k", Some("ctrl-shift-p")),
        own::<SearchTerminalAndFiles>(
            "search.files",
            "Search Terminal & Files…",
            |it, _, _| !it.has_sheet(),
            |it, window, cx| it.host.clone().search(it, window, cx),
        )
        .on("alt-cmd-f", Some("ctrl-shift-x f")),
        own::<ClipboardHistory>(
            "clipboard.history",
            "Clipboard History",
            |it, _, _| !it.has_sheet(),
            |it, window, cx| it.host.clone().clipboard(it, window, cx),
        ),
        own::<TabPeek>("tabs.peek", "Tab Peek", |it, _, _| it.can_peek(), Workspace::toggle_peek)
            .on("cmd-shift-e", Some("ctrl-shift-x o")),
        own::<ToggleSidebar>(
            "sidebar.toggle",
            "Toggle Sidebar",
            |it, _, _| it.has_sidebar().0,
            Workspace::toggle_sidebar,
        )
        .about("Show Sidebar", "Hide Sidebar")
        .on("cmd-b", Some("ctrl-shift-b")),
        to_group!(GoToGroup1, 1),
        to_group!(GoToGroup2, 2),
        to_group!(GoToGroup3, 3),
        to_group!(GoToGroup4, 4),
        to_group!(GoToGroup5, 5),
        to_group!(GoToGroup6, 6),
        to_group!(GoToGroup7, 7),
        to_group!(GoToGroup8, 8),
        to_group!(GoToGroup9, 9),
        own::<GroupTabs>("groups.new", "Group Selected Tabs", is_there, |it, window, cx| {
            let chosen = it.tabs.chosen();
            it.group_tabs(&chosen, window, cx);
        })
        .on("ctrl-cmd-n", Some("ctrl-shift-g n")),
        own::<SwitchGroup>(
            "groups.switcher",
            "Group Switcher",
            |it, _, _| it.can_switch(),
            Workspace::toggle_switcher,
        )
        .on("ctrl-cmd-g", Some("ctrl-shift-g g")),
        own::<FocusGroup>(
            "groups.focus",
            "Focus on This Group",
            |it, _, _| it.focused_or_here().is_some(),
            |it, window, cx| {
                if let Some(id) = it.focused_or_here() {
                    it.toggle_focus(id, window, cx);
                }
            },
        )
        .about("Focus on This Group", "Leave Focus")
        .on("ctrl-cmd-f", Some("ctrl-shift-g f")),
        own::<StashGroup>("groups.stash", "Stash Group", has_group, |it, window, cx| {
            if let Some(id) = it.here() {
                it.stash(id, window, cx);
            }
        })
        .on("ctrl-cmd-s", Some("ctrl-shift-g s")),
        own::<Broadcast>(
            "groups.broadcast",
            "Broadcast Input to Group…",
            has_group,
            |it, window, cx| {
                if let Some(id) = it.here() {
                    it.begin_broadcast(id, window, cx);
                }
            },
        )
        .on("ctrl-cmd-b", Some("ctrl-shift-g b")),
        ghostty::<SplitRight>("splits.right", "Split Right", Action::NewSplit(NewSplit::Right)),
        ghostty::<SplitDown>("splits.down", "Split Down", Action::NewSplit(NewSplit::Down)),
        ghostty::<SplitBestFit>(
            "splits.bestFit",
            "Split Best Fit",
            Action::NewSplit(NewSplit::Auto),
        ),
        ghostty::<NextPane>("splits.next", "Next Pane", Action::GotoSplit(GotoSplit::Next)),
        ghostty::<PreviousPane>(
            "splits.previous",
            "Previous Pane",
            Action::GotoSplit(GotoSplit::Previous),
        ),
        ghostty::<ZoomPane>("splits.zoom", "Zoom Pane", Action::ToggleSplitZoom)
            .about("Zoom Pane", "Unzoom Pane"),
        ghostty::<EqualizePanes>("splits.equalize", "Equalize Panes", Action::EqualizeSplits)
            .on("ctrl-cmd-=", Some("ctrl-shift-g =")),
        own::<SwapPanes>("splits.swap", "Swap with Next Pane", is_split, |it, window, cx| {
            if let Some(front) = it.front() {
                it.swap_pane(front, window, cx);
            }
        }),
        own::<RotateSplit>("splits.rotate", "Rotate Split", is_split, |it, window, cx| {
            if let Some(front) = it.front() {
                it.rotate_split(front, window, cx);
            }
        }),
        own::<MovePaneOut>(
            "splits.moveToNewTab",
            "Move Pane to New Tab",
            is_split,
            |it, window, cx| {
                if let Some(front) = it.front() {
                    it.move_pane_out(front, window, cx);
                }
            },
        ),
        own::<RenamePane>(
            "splits.rename",
            "Rename Pane…",
            |it, _, _| it.page.is_none() && it.front().is_some(),
            |it, window, cx| {
                if let Some(front) = it.front() {
                    it.begin_rename(front, window, cx);
                }
            },
        ),
        own::<FocusSidebar>(
            "columns.sidebar",
            "Focus the Sidebar",
            |it, _, _| it.has_sidebar().0,
            Workspace::focus_sidebar,
        )
        .on("ctrl-alt-cmd-1", Some("ctrl-shift-s")),
        own::<FocusFront>("columns.terminal", "Focus the Tab", is_there, Workspace::focus_front)
            .on("ctrl-alt-cmd-2", None),
        own::<NextColumn>(
            "columns.next",
            "Next Column",
            |it, _, _| it.has_columns(),
            |it, window, cx| it.step_column(1, window, cx),
        )
        .on("f6", None),
        own::<PreviousColumn>(
            "columns.previous",
            "Previous Column",
            |it, _, _| it.has_columns(),
            |it, window, cx| it.step_column(-1, window, cx),
        )
        .on("shift-f6", None),
        own::<Minimize>(
            "window.minimize",
            "Minimize",
            |_, window, _| !window.is_fullscreen(),
            |_, window, _| window.minimize_window(),
        )
        .on("cmd-m", None),
        ghostty::<Zoom>("window.zoom", "Zoom", Action::ToggleMaximize),
        ghostty::<NextTab>("tabs.next", "Show Next Tab", Action::NextTab),
        ghostty::<PreviousTab>("tabs.previous", "Show Previous Tab", Action::PreviousTab),
        own::<GoBack>(
            "tabs.back",
            "Back to the Last Tab or Pane",
            |it, _, _| it.can_step(-1),
            |it, window, cx| it.step(-1, window, cx),
        )
        .on("ctrl-cmd-[", Some("ctrl-shift-[")),
        own::<GoForward>(
            "tabs.forward",
            "Forward to the Next Tab or Pane",
            |it, _, _| it.can_step(1),
            |it, window, cx| it.step(1, window, cx),
        )
        .on("ctrl-cmd-]", Some("ctrl-shift-]")),
        own::<MoveTabOut>(
            "tabs.moveToNewWindow",
            "Move Tab to New Window",
            |it, _, cx| it.front_goes(false).is_some_and(|goes| it.can_move_out(goes, cx)),
            |it, window, cx| {
                if let Some(goes) = it.front_goes(false) {
                    it.move_out(goes, window, cx);
                }
            },
        ),
        own::<MoveGroupOut>(
            "groups.moveToNewWindow",
            "Move Group to New Window",
            |it, _, cx| it.front_goes(true).is_some_and(|goes| it.can_move_out(goes, cx)),
            |it, window, cx| {
                if let Some(goes) = it.front_goes(true) {
                    it.move_out(goes, window, cx);
                }
            },
        ),
    ]
});

impl Workspace {
    /// The key of one, as a menu says it.
    pub(crate) fn key_of<A: gpui::Action>(&self, cx: &App) -> Option<String> {
        command::<A>().key(&self.settings.keybinds, cx)
    }

    /// What is said over a button for one, with its key.
    pub(crate) fn says<A: gpui::Action>(&self, is_so: bool, cx: &App) -> SharedString {
        with_key(command::<A>().when(is_so), self.key_of::<A>(cx))
    }

    /// A line for one of them in a menu, which does it to what that is about;
    /// `is_so` of what goes on and off.
    pub(crate) fn line_for<A: gpui::Action>(
        &self,
        is_so: bool,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        Self::line(command::<A>().when(is_so), cx, does).key(self.key_of::<A>(cx))
    }

    /// Hears of what can be done now, and of nothing else: by that the
    /// system's bar of menus knows what to grey.
    pub(crate) fn answers(&self, content: Div, window: &Window, cx: &Context<Self>) -> Div {
        let unsaved = self.front_item().filter(|it| it.is_unsaved(cx)).cloned();
        let content = content.on_action(|_: &Nevermind, _, _| {}).when_some(unsaved, |it, item| {
            it.on_action(move |_: &edit::Save, window, cx| item.save(window, cx))
        });
        let can = ALL.iter().filter(|it| it.can(self, window, cx));
        can.fold(content, |content, command| {
            let this = cx.weak_entity();
            content.on_boxed_action(&*command.action(), move |_, window, cx| {
                let _ = this.update(cx, |this, cx| command.run(this, window, cx));
            })
        })
    }
}
