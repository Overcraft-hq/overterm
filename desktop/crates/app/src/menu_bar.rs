//! The bar of menus at the top of a Mac's screen, and the one menu that a window
//! has of them elsewhere: which commands are in it, and where. Their words, their keys and whether they can be done now are the
//! commands' own, wherever those are; nothing is said here a second time.

#![cfg_attr(target_os = "macos", allow(unsafe_code, reason = "the system's panel about the app"))]

use ghostty_config::{Action, CopyFormat, Keybinds};
use gpui::{App, KeyBinding, Menu, MenuItem, OsAction, actions};
use overterm_field::chosen;
use overterm_field::edit::{self, words};
use overterm_window::commands::{self, *};
use overterm_window::{AskPanel, ShowPanel, is_free, only_shown, written};

use crate::host::PANELS;
use crate::{NAME, Quit, QuitWhenAgentsFinish, taking};

actions!(
    overterm,
    [
        About,
        CheckForUpdates,
        CheckSetup,
        GettingStarted,
        Hide,
        HideOthers,
        ResetTips,
        SecureKeyboardEntry,
        Website,
        WhatsNew
    ]
);

const MAC: bool = cfg!(target_os = "macos");
const WEBSITE: &str = "https://github.com/Overcraft-hq/overterm";

/// The preview's own: the workspace's (`Cargo.toml`), a pre-release such as
/// `3.0.0-preview.1` when released — what its bundle, its packages and its
/// update check say (docs/rust.md, Updates). The Swift app's `VERSION` is
/// that app's alone.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const COMMIT: &str = env!("OVERTERM_COMMIT");

/// All of it, in a line.
pub fn version() -> String {
    format!("{} {VERSION} ({COMMIT})", crate::APP.name)
}

/// The app's own, wherever the keyboard is, and with every window minimized.
pub fn answer(isolated: bool, cx: &mut App) {
    // The window it is asked in can't be reached until that is done.
    cx.on_action(|_: &About, cx| cx.defer(about));
    cx.on_action(|_: &Quit, cx| overterm_window::quit(cx));
    cx.on_action(|_: &QuitWhenAgentsFinish, cx| overterm_window::quit_when_done(cx));
    if MAC {
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    }
    cx.on_action(move |_: &Website, cx| {
        if !isolated {
            cx.open_url(WEBSITE);
        }
    });
}

/// The keys Edit shows. On a Mac a terminal's are those the person chose, and a
/// file has the others; elsewhere the window says itself what a terminal has.
fn edits(theirs: &Keybinds, cx: &App) -> Vec<KeyBinding> {
    let shown: [(Box<dyn gpui::Action>, &str, Option<Action>); 7] = [
        (Box::new(edit::Undo), "edit.undo", None),
        (Box::new(edit::Redo), "edit.redo", None),
        (Box::new(edit::Cut), "edit.cut", None),
        (Box::new(edit::Copy), "edit.copy", Some(Action::Copy(CopyFormat::Mixed))),
        (Box::new(edit::Paste), "edit.paste", Some(Action::Paste)),
        (Box::new(edit::SelectAll), "edit.selectAll", Some(Action::SelectAll)),
        (Box::new(edit::Find), "edit.find", Some(Action::StartSearch)),
    ];
    let editor = |id| {
        let command = overterm_editor::Command::named(id);
        command.and_then(|it| it.keys(cx).into_iter().next())
    };
    let shown = shown.into_iter().filter_map(|(action, id, ghostty)| {
        let terminal = ghostty.filter(|_| MAC).and_then(|it| written(&it, theirs));
        Some(only_shown(&terminal.or_else(|| editor(id))?, action, cx))
    });
    shown.collect()
}

/// The keys only the menus have, and those they show for others. Before the
/// others are bound: of several on one command the first is shown.
pub fn bind_keys(theirs: &Keybinds, cx: &mut App) {
    let mut all = edits(theirs, cx);
    if !MAC {
        return cx.bind_keys(all);
    }
    let quit = written(&Action::Quit, theirs).map(|key| only_shown(&key, Box::new(Quit), cx));
    all.extend(quit);
    all.extend(own("app.hide", "cmd-h", Hide, theirs, cx));
    all.extend(own("app.hideOthers", "alt-cmd-h", HideOthers, theirs, cx));
    cx.bind_keys(all);
}

/// The app's own, wherever the keyboard is: on the key the person chose, or on
/// ours where they have nothing on it.
pub fn own(
    id: &str,
    ours: &str,
    action: impl gpui::Action + Clone,
    theirs: &Keybinds,
    cx: &App,
) -> Vec<KeyBinding> {
    let is_chosen = chosen::is_chosen(id, cx);
    let keys = chosen::keys(id, &[ours], cx).into_iter();
    let keys = keys.filter(|key| is_chosen || is_free(key, theirs));
    let bound = keys.filter_map(|key| {
        let action = Box::new(action.clone());
        KeyBinding::load(&chosen::heard(&key, cx), action, None, true, None, cx).ok()
    });
    bound.collect()
}

/// One of the window's.
fn line<A: gpui::Action>() -> MenuItem {
    let command = commands::command::<A>();
    let (name, action) = (command.title.into(), command.action());
    MenuItem::Action { name, action, os_action: None, checked: false, disabled: false }
}

/// One of the editor's, by its name.
fn of_file(id: &str) -> MenuItem {
    let command = overterm_editor::Command::named(id).expect("the editor has it");
    let (name, action) = (command.title.into(), command.action());
    MenuItem::Action { name, action, os_action: None, checked: false, disabled: false }
}

/// Of these the system asks a window of its own too, one that opens a file.
fn known(name: &'static str, action: impl gpui::Action, system: OsAction) -> MenuItem {
    MenuItem::os_action(name, action, system)
}

/// What a list of everything doesn't offer: a letter too many there would put the app away.
pub fn is_left_to_it(action: &dyn gpui::Action) -> bool {
    let is = action.as_any();
    is.is::<Hide>() || is.is::<HideOthers>() || is.is::<Quit>()
}

pub fn menus() -> Vec<Menu> {
    made(false)
}

/// With a tick at what is on.
pub fn made(is_secure: bool) -> Vec<Menu> {
    let or = MenuItem::separator;
    // A Mac's: to keep what is typed from other apps, and to hide one.
    let secure = MenuItem::action("Secure Keyboard Entry", SecureKeyboardEntry).checked(is_secure);
    let hides = [
        secure,
        or(),
        MenuItem::action(format!("Hide {NAME}"), Hide),
        MenuItem::action("Hide Others", HideOthers),
        or(),
    ];
    let settings = MenuItem::action("Settings…", ShowPanel(overterm_settings_page::SETTINGS.id));
    let about = MenuItem::action(format!("About {NAME}"), About);
    let check = MenuItem::action("Check for Updates…", CheckForUpdates);
    let app = [about, check, or(), settings, or()].into_iter();
    let app = app.chain([MenuItem::action(taking::NAME, taking::FromOverterm), or()]);
    let app = app.chain(hides.into_iter().filter(|_| MAC));
    let quits = [
        MenuItem::action("Quit When Agents Finish", QuitWhenAgentsFinish),
        MenuItem::action(format!("Quit {NAME}"), Quit),
    ];
    let app = app.chain(quits);
    let app = Menu::new(NAME).items(app);
    let file = Menu::new("File").items([
        line::<NewWindow>(),
        line::<NewTab>(),
        line::<NewClaudeTab>(),
        line::<NewCodexTab>(),
        line::<NewOpencodeTab>(),
        line::<NewPiTab>(),
        line::<NewGeminiTab>(),
        line::<NewTask>(),
        line::<QueuePrompt>(),
        line::<PinTab>(),
        line::<CopyLink>(),
        line::<MuteTab>(),
        line::<MarkUnread>(),
        line::<SuspendTab>(),
        or(),
        MenuItem::action(words::SAVE, edit::Save),
        of_file("file.saveAs"),
        line::<SaveAll>(),
        or(),
        line::<Close>(),
        line::<ReopenTab>(),
        line::<CloseWindow>(),
    ]);
    let edit = Menu::new("Edit").items([
        known(words::UNDO, edit::Undo, OsAction::Undo),
        known(words::REDO, edit::Redo, OsAction::Redo),
        or(),
        known(words::CUT, edit::Cut, OsAction::Cut),
        known(words::COPY, edit::Copy, OsAction::Copy),
        known(words::PASTE, edit::Paste, OsAction::Paste),
        known(words::SELECT_ALL, edit::SelectAll, OsAction::SelectAll),
        or(),
        MenuItem::action(words::FIND, edit::Find),
        line::<SearchTerminalAndFiles>(),
        line::<ClipboardHistory>(),
        or(),
        line::<AskSelection>(),
        line::<CopyLastOutput>(),
        line::<RerunLastCommand>(),
        line::<PaneCommands>(),
        line::<CopyMode>(),
    ]);
    let groups = Menu::new("Groups").items([
        line::<GoToGroup1>(),
        line::<GoToGroup2>(),
        line::<GoToGroup3>(),
        line::<GoToGroup4>(),
        line::<GoToGroup5>(),
        line::<GoToGroup6>(),
        line::<GoToGroup7>(),
        line::<GoToGroup8>(),
        line::<GoToGroup9>(),
        or(),
        line::<GroupTabs>(),
        line::<SwitchGroup>(),
        line::<FocusGroup>(),
        line::<StashGroup>(),
        line::<Broadcast>(),
    ]);
    let panes = Menu::new("Panes").items([
        line::<SplitRight>(),
        line::<SplitDown>(),
        line::<SplitBestFit>(),
        line::<NextPane>(),
        line::<PreviousPane>(),
        line::<ZoomPane>(),
        line::<EqualizePanes>(),
        line::<SwapPanes>(),
        line::<RotateSplit>(),
        line::<MovePaneOut>(),
        or(),
        line::<RenamePane>(),
    ]);
    let columns = Menu::new("Columns").items([
        line::<FocusSidebar>(),
        line::<FocusFront>(),
        line::<NextColumn>(),
        line::<PreviousColumn>(),
    ]);
    let folding = Menu::new("Folding").items([
        of_file("editor.fold"),
        of_file("editor.unfold"),
        or(),
        of_file("editor.foldAll"),
        of_file("editor.unfoldAll"),
        or(),
        of_file("editor.foldLevel1"),
        of_file("editor.foldLevel2"),
        of_file("editor.foldLevel3"),
    ]);
    // Settings is the app's, in its own menu.
    let panels = PANELS.iter().filter(|it| it.id != overterm_settings_page::SETTINGS.id);
    let panels = panels.flat_map(|it| {
        let asks = it.commands.iter().map(|it| MenuItem::action(it.title, AskPanel(it.id)));
        std::iter::once(MenuItem::action(it.name, ShowPanel(it.id))).chain(asks)
    });
    let view = [
        line::<NextAttention>(),
        line::<TabInfo>(),
        line::<TabPeek>(),
        line::<CommandPalette>(),
        or(),
        line::<ToggleSidebar>(),
    ];
    let view = view.into_iter().chain(panels).chain([
        or(),
        MenuItem::submenu(groups),
        MenuItem::submenu(panes),
        MenuItem::submenu(columns),
        MenuItem::submenu(folding),
    ]);
    let window = Menu::new("Window").items([
        line::<Minimize>(),
        line::<Zoom>(),
        or(),
        line::<NextTab>(),
        line::<PreviousTab>(),
        line::<GoBack>(),
        line::<GoForward>(),
        or(),
        line::<MoveTabOut>(),
        line::<MoveGroupOut>(),
    ]);
    let help = Menu::new("Help").items([
        MenuItem::action("Getting Started", GettingStarted),
        MenuItem::action("Check Setup…", CheckSetup),
        MenuItem::action("Reset Tips", ResetTips),
        MenuItem::separator(),
        MenuItem::action(format!("What’s New in {VERSION}"), WhatsNew),
        MenuItem::action("Overterm on GitHub", Website),
    ]);
    vec![app, file, edit, Menu::new("View").items(view), window, help]
}

/// The system's own panel, as every app has it: `Version 2.1.0 (7e68283)`.
#[cfg(target_os = "macos")]
fn about(_: &mut App) {
    use objc2::MainThreadMarker;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion,
        NSAboutPanelOptionVersion, NSApplication,
    };
    use objc2_foundation::{NSDictionary, NSString};
    let Some(main) = MainThreadMarker::new() else { return };
    // SAFETY: constants of the system's.
    let keys = unsafe {
        [
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
            NSAboutPanelOptionVersion,
        ]
    };
    let values = [crate::APP.name, VERSION, COMMIT].map(NSString::from_str);
    let values: Vec<&AnyObject> = values.iter().map(|it| (**it).as_ref()).collect();
    let said = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
    // SAFETY: a string is what the system expects of each of the three.
    unsafe {
        NSApplication::sharedApplication(main).orderFrontStandardAboutPanelWithOptions(&said)
    };
}

/// The same words where the system has no panel for them.
#[cfg(not(target_os = "macos"))]
fn about(cx: &mut App) {
    let words = format!("Version {VERSION} ({COMMIT})");
    let any = || overterm_window::windows(cx).first().map(|it| (*it).into());
    let Some(front) = cx.active_window().or_else(any) else { return };
    let _ = front.update(cx, |_, window, cx| {
        let said = window.prompt(gpui::PromptLevel::Info, NAME, Some(&words), &["OK"], cx);
        cx.background_executor().spawn(said).detach();
    });
}

#[cfg(test)]
mod tests;
