//! Every command's default key on Linux and on Windows, beside the Mac's in
//! [`COMMANDS`](super::COMMANDS). The Swift app has none: this is the decided
//! list (docs/rust.md, Keys on Linux and Windows), written as keybindings.json
//! writes a key, `cmd` being Super or the Windows key there.
//!
//! The rules, in short:
//!
//! - **A key that works in a terminal has Ctrl and Shift** (GNOME Terminal's,
//!   Windows Terminal's and VS Code's terminal's way): no program in a terminal
//!   is sent such a letter, so Ctrl and a letter stay the shell's, Emacs' and
//!   Vim's. Ghostty's own defaults there keep their keys.
//! - **Two leading keys** where the letters run out: `ctrl+shift+x`, then the
//!   letter the Mac has with ⌥⌘ (a panel, a page, a new agent's tab);
//!   `ctrl+shift+g`, then the one it has with ⌃⌘ (the groups, the switchers).
//!   With Shift after `ctrl+shift+x`: a ⇧⌘ command whose Ctrl+Shift key is
//!   Ghostty's or the window's already, and the two ⌥⌘ letters the window had
//!   given away before (T, Tab Info; O, every tab at once).
//! - **Where text is typed** (a field, the editor) the system's own: Ctrl+Z,
//!   Ctrl+C, Ctrl+S. Those are never taken from a terminal ([`Place::Text`]).
//! - **The editor and the browser**, which have the keyboard when they are in
//!   front, have VS Code's and the browsers' own keys there.
//! - **Nothing on a key the system or a common desktop holds**: Super or the
//!   Windows key, Ctrl+Alt (AltGr on Windows; the desktops' on Linux), Alt and
//!   a letter (the shell's Meta), the window managers' Alt and an F key,
//!   Ctrl+Shift+U, Ctrl+Shift and a digit ([`RESERVED_LINUX`],
//!   [`RESERVED_WINDOWS`]).
//!
//! A command with no key here has none by default on that system; for one
//! that is Ghostty's action and has no key on the Mac either, that means what
//! Ghostty binds there, as on the Mac.

use super::Command;

/// Which system a key is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum System {
    Mac,
    Linux,
    Windows,
}

impl System {
    /// The one this runs on.
    pub const fn current() -> System {
        if cfg!(target_os = "macos") {
            System::Mac
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        }
    }
}

/// Where a command's key is heard on Linux and Windows: who has to have the
/// keyboard for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Anywhere in the window, a terminal too: it has Ctrl and Shift.
    Window,
    /// Only where text is typed, a field or the editor, never a terminal:
    /// the system's own Ctrl and a letter. In a terminal Ghostty's own
    /// (Ctrl+Shift+C, Ctrl+Shift+V…) are the terminal's.
    Text,
    /// Only while the editor has it.
    Editor,
    /// Only while the browser has it.
    Browser,
}

/// The commands of [`Place::Text`].
pub const TEXT_COMMANDS: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.selectAll",
    "edit.find",
    "file.save",
];

impl Command {
    /// Its default key on `system`, as keybindings.json writes it; two keys
    /// one after the other have a space between them.
    pub fn key_on(&self, system: System) -> Option<&'static str> {
        match system {
            System::Mac => self.key,
            System::Linux => other_keys(self.id).and_then(|it| it.linux),
            System::Windows => other_keys(self.id).and_then(|it| it.windows),
        }
    }

    /// Where its key is heard off the Mac.
    pub fn place(&self) -> Place {
        if self.editor {
            Place::Editor
        } else if self.browser {
            Place::Browser
        } else if TEXT_COMMANDS.contains(&self.id) {
            Place::Text
        } else {
            Place::Window
        }
    }
}

/// One command's keys off the Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherKeys {
    pub id: &'static str,
    pub linux: Option<&'static str>,
    pub windows: Option<&'static str>,
}

/// The row of `id`.
pub fn other_keys(id: &str) -> Option<&'static OtherKeys> {
    OTHER_KEYS.iter().find(|it| it.id == id)
}

/// Keys a common Linux desktop (GNOME, KDE, Ubuntu's, IBus) holds by
/// default: a default of ours is never one. Besides these, nothing with
/// Super, and nothing with Ctrl and Alt (the workspaces', the consoles').
pub const RESERVED_LINUX: &[&str] = &[
    "alt+tab",
    "alt+shift+tab",
    "alt+space",
    "alt+escape",
    "alt+f1",
    "alt+f2",
    "alt+f5",
    "alt+f7",
    "alt+f8",
    "alt+f10",
    "ctrl+alt+t",
    "ctrl+alt+l",
    "ctrl+alt+d",
    "ctrl+alt+delete",
    "ctrl+alt+backspace",
    "ctrl+alt+up",
    "ctrl+alt+down",
    "ctrl+alt+left",
    "ctrl+alt+right",
    "ctrl+shift+u",
    "ctrl+.",
    "ctrl+;",
];

/// Keys Windows holds. Besides these, nothing with the Windows key, nothing
/// with Ctrl and Alt but an arrow in the editor (AltGr writes `€`, `@`, `\`
/// with a character), and nothing with Ctrl and Shift and a digit (a keyboard
/// layout's key).
pub const RESERVED_WINDOWS: &[&str] = &[
    "alt+tab",
    "alt+shift+tab",
    "alt+space",
    "alt+escape",
    "ctrl+escape",
    "ctrl+shift+escape",
    "ctrl+alt+delete",
];

/// Keys that are Ghostty's own defaults on Linux and Windows, kept for the
/// command that is that action, though they break a rule above: a person
/// who used Ghostty there has them in their fingers.
pub const GHOSTTY_KEPT: &[&str] =
    &["ctrl+,", "ctrl+tab", "ctrl+shift+tab", "ctrl+cmd+[", "ctrl+cmd+]", "alt+f4"];

macro_rules! keys {
    ($($id:literal => $linux:expr, $windows:expr;)*) => {
        &[$(OtherKeys { id: $id, linux: $linux, windows: $windows }),*]
    };
}

const fn k(key: &'static str) -> Option<&'static str> {
    Some(key)
}

const N: Option<&str> = None;

/// Every command, in [`COMMANDS`](super::COMMANDS)' order: Linux, Windows.
#[rustfmt::skip]
pub static OTHER_KEYS: &[OtherKeys] = keys![
    // Overterm
    "app.settings" => k("ctrl+,"), k("ctrl+,");
    "app.changelog" => N, N;
    "app.about" => N, N;
    "app.checkForUpdates" => N, N;
    "help.github" => N, N;
    "help.keysHere" => N, N;
    "help.shortcuts" => N, N;
    "help.whatsNew" => N, N;
    "help.gettingStarted" => N, N;
    "help.resetTips" => N, N;
    "help.setup" => N, N;
    "app.secureKeyboardEntry" => N, N;
    // Hiding is the desktop's and the system's (the window's own button).
    "app.hide" => N, N;
    "app.hideOthers" => N, N;
    "app.quitWhenAgentsFinish" => N, N;
    "app.quit" => k("ctrl+shift+q"), k("ctrl+shift+q");
    // Tabs
    "tabs.new" => k("ctrl+shift+t"), k("ctrl+shift+t");
    "tabs.newClaude" => k("ctrl+shift+x c"), k("ctrl+shift+x c");
    "tabs.newCodex" => k("ctrl+shift+x x"), k("ctrl+shift+x x");
    // O is every tab at once there.
    "tabs.newOpencode" => k("ctrl+shift+x shift+o"), k("ctrl+shift+x shift+o");
    "tabs.newPi" => N, N;
    "tabs.newGemini" => N, N;
    // Ctrl+Shift+N is a new window, Ghostty's.
    "tasks.new" => k("ctrl+shift+x shift+n"), k("ctrl+shift+x shift+n");
    "file.openFolder" => N, N;
    "layouts.save" => N, N;
    "layouts.open" => N, N;
    "workingSet.remember" => N, N;
    "workingSet.restore" => N, N;
    "tabs.pin" => N, N;
    "tabs.copyLink" => N, N;
    "tabs.suspend" => N, N;
    "tabs.mute" => N, N;
    "tabs.markUnread" => N, N;
    "tabs.moveToNewWindow" => N, N;
    "worktrees.cleanUp" => N, N;
    "tabs.close" => k("ctrl+shift+w"), k("ctrl+shift+w");
    "tabs.reopenClosed" => k("ctrl+shift+r"), k("ctrl+shift+r");
    "tabs.next" => k("ctrl+tab"), k("ctrl+tab");
    "tabs.previous" => k("ctrl+shift+tab"), k("ctrl+shift+tab");
    "tabs.back" => k("ctrl+shift+["), k("ctrl+shift+[");
    "tabs.forward" => k("ctrl+shift+]"), k("ctrl+shift+]");
    "tabs.info" => k("ctrl+shift+x t"), k("ctrl+shift+x t");
    "inbox.show" => k("ctrl+shift+x i"), k("ctrl+shift+x i");
    "tabs.nextAttention" => k("ctrl+shift+y"), k("ctrl+shift+y");
    "tabs.peek" => k("ctrl+shift+x o"), k("ctrl+shift+x o");
    // Ctrl+Shift+A is Ghostty's Select All.
    "agents.overview" => k("ctrl+shift+x shift+a"), k("ctrl+shift+x shift+a");
    // Window
    "view.presentation" => k("ctrl+shift+g shift+p"), k("ctrl+shift+g shift+p");
    "columns.sidebar" => k("ctrl+shift+s"), k("ctrl+shift+s");
    "files.focus" => N, N;
    // The sidebar's key again gives the keyboard back.
    "columns.terminal" => N, N;
    // Ctrl+Alt and a digit is AltGr's; Ctrl+Shift and one a layout's.
    "columns.editor" => N, N;
    "columns.right" => N, N;
    "columns.inbox" => N, N;
    // Programs in a terminal have F6 there.
    "columns.next" => N, N;
    "columns.previous" => N, N;
    // Groups
    "groups.new" => k("ctrl+shift+g n"), k("ctrl+shift+g n");
    "groups.switcher" => k("ctrl+shift+g g"), k("ctrl+shift+g g");
    "groups.focus" => k("ctrl+shift+g f"), k("ctrl+shift+g f");
    "groups.stash" => k("ctrl+shift+g s"), k("ctrl+shift+g s");
    "groups.broadcast" => k("ctrl+shift+g b"), k("ctrl+shift+g b");
    "groups.moveToNewWindow" => N, N;
    "groups.goto1" => k("ctrl+shift+g 1"), k("ctrl+shift+g 1");
    "groups.goto2" => k("ctrl+shift+g 2"), k("ctrl+shift+g 2");
    "groups.goto3" => k("ctrl+shift+g 3"), k("ctrl+shift+g 3");
    "groups.goto4" => k("ctrl+shift+g 4"), k("ctrl+shift+g 4");
    "groups.goto5" => k("ctrl+shift+g 5"), k("ctrl+shift+g 5");
    "groups.goto6" => k("ctrl+shift+g 6"), k("ctrl+shift+g 6");
    "groups.goto7" => k("ctrl+shift+g 7"), k("ctrl+shift+g 7");
    "groups.goto8" => k("ctrl+shift+g 8"), k("ctrl+shift+g 8");
    "groups.goto9" => k("ctrl+shift+g 9"), k("ctrl+shift+g 9");
    // Panes
    "splits.right" => k("ctrl+shift+o"), k("ctrl+shift+o");
    "splits.down" => k("ctrl+shift+e"), k("ctrl+shift+e");
    "splits.bestFit" => N, N;
    "splits.next" => k("ctrl+cmd+]"), k("ctrl+cmd+]");
    "splits.previous" => k("ctrl+cmd+["), k("ctrl+cmd+[");
    "splits.zoom" => k("ctrl+shift+enter"), k("ctrl+shift+enter");
    "splits.equalize" => k("ctrl+shift+g ="), k("ctrl+shift+g =");
    "splits.swap" => N, N;
    "splits.rotate" => N, N;
    "splits.moveToNewTab" => N, N;
    "splits.rename" => N, N;
    "splits.lockInput" => N, N;
    "splits.openPort" => N, N;
    "splits.mirrorKeys" => k("ctrl+shift+g m"), k("ctrl+shift+g m");
    "splits.left" => N, N;
    "splits.rightPane" => N, N;
    "splits.up" => N, N;
    "splits.below" => N, N;
    // Panels
    "palette.show" => k("ctrl+shift+p"), k("ctrl+shift+p");
    "sidebar.toggle" => k("ctrl+shift+b"), k("ctrl+shift+b");
    "overgit.show" => k("ctrl+shift+x g"), k("ctrl+shift+x g");
    // Git: the Mac's ⌃⌥⌘ has no counterpart (Ctrl+Alt is AltGr, Super the
    // desktop's) and the two leading keys are full; ≡, ⌘K's palette and
    // Overgit's buttons have them.
    "git.fetch" => N, N;
    "git.pull" => N, N;
    "git.pullRebase" => N, N;
    "git.push" => N, N;
    "git.commit" => N, N;
    "git.stash" => N, N;
    "git.newBranch" => N, N;
    "git.checkOut" => N, N;
    "pullRequests.inbox" => N, N;
    "api.show" => k("ctrl+shift+x r"), k("ctrl+shift+x r");
    "notes.show" => k("ctrl+shift+x n"), k("ctrl+shift+x n");
    "database.show" => k("ctrl+shift+x b"), k("ctrl+shift+x b");
    "database.goToTable" => N, N;
    "files.show" => N, N;
    "sessions.show" => N, N;
    "snippets.show" => N, N;
    "tabs.list" => N, N;
    "simulator.toggle" => N, N;
    "docker.panel" => N, N;
    "kubernetes.panel" => N, N;
    "pullRequest.show" => N, N;
    "docker.page" => k("ctrl+shift+x p"), k("ctrl+shift+x p");
    "docker.switch" => k("ctrl+shift+g p"), k("ctrl+shift+g p");
    "docker.composeUp" => N, N;
    "docker.composeDown" => N, N;
    "docker.composeRestart" => N, N;
    "docker.composeWatch" => N, N;
    "kubernetes.page" => k("ctrl+shift+x j"), k("ctrl+shift+x j");
    "kubernetes.switch" => k("ctrl+shift+g j"), k("ctrl+shift+g j");
    "kubernetes.terminal" => N, N;
    "kubernetes.exportCSV" => N, N;
    "activity.page" => k("ctrl+shift+x a"), k("ctrl+shift+x a");
    "disk.page" => k("ctrl+shift+x v"), k("ctrl+shift+x v");
    "activity.switch" => k("ctrl+shift+g a"), k("ctrl+shift+g a");
    "activity.listening" => N, N;
    "activity.freePort" => N, N;
    "terraform.show" => k("ctrl+shift+x e"), k("ctrl+shift+x e");
    "terraform.switch" => k("ctrl+shift+g e"), k("ctrl+shift+g e");
    "terraform.terminal" => N, N;
    "terraform.plan" => N, N;
    "terraform.copySummary" => N, N;
    "terraform.page" => N, N;
    // T is Tab Info there.
    "notes.daily" => k("ctrl+shift+x shift+t"), k("ctrl+shift+x shift+t");
    "notes.graph" => k("ctrl+shift+x k"), k("ctrl+shift+x k");
    "notes.previousDaily" => N, N;
    "notes.nextDaily" => N, N;
    "notes.new" => N, N;
    "notes.branchNote" => N, N;
    "notes.outputToDaily" => N, N;
    "notes.askAgent" => N, N;
    "notes.livePreview" => N, N;
    "notes.quickNote" => N, N;
    "notes.revertLastChange" => N, N;
    "notes.gitHistory" => N, N;
    "notes.reviewNote" => N, N;
    "notes.postReviewNote" => N, N;
    "notes.drawCompose" => N, N;
    "notes.drawPlan" => N, N;
    "notes.drawKubeTree" => N, N;
    "notes.copyDrawingPNG" => N, N;
    "notes.copyDrawingSVG" => N, N;
    "notes.exportDrawing" => N, N;
    "notes.print" => N, N;
    "notes.exportPDF" => N, N;
    "changes.toggle" => k("ctrl+shift+x d"), k("ctrl+shift+x d");
    // Ctrl+Shift+R reopens a closed tab.
    "review.branch" => k("ctrl+shift+x shift+r"), k("ctrl+shift+x shift+r");
    "pullRequest.create" => N, N;
    "browser.userAgent.default" => N, N;
    "browser.userAgent.safariMac" => N, N;
    "browser.userAgent.safariIPhone" => N, N;
    "browser.userAgent.safariIPad" => N, N;
    "browser.userAgent.edgeMac" => N, N;
    "browser.userAgent.edgeWindows" => N, N;
    "browser.userAgent.chromeMac" => N, N;
    "browser.userAgent.chromeWindows" => N, N;
    "browser.userAgent.firefoxMac" => N, N;
    "browser.userAgent.firefoxWindows" => N, N;
    "browser.userAgentOther" => N, N;
    "browser.deviceMode" => N, N;
    "browser.appearance.auto" => N, N;
    "browser.appearance.light" => N, N;
    "browser.appearance.dark" => N, N;
    "browser.captureSizes" => N, N;
    "browser.pickElement" => N, N;
    "browser.disableJavaScript" => N, N;
    "browser.disableImages" => N, N;
    "browser.emptyCaches" => N, N;
    "browser.saveWebArchive" => N, N;
    "browser.savePDF" => N, N;
    "browser.print" => N, N;
    "browser.openInSafari" => N, N;
    "browser.openInTechnologyPreview" => N, N;
    "browser.openInSimulator" => N, N;
    // Ctrl+Shift+B is the sidebar.
    "browser.toggle" => k("ctrl+shift+x shift+b"), k("ctrl+shift+x shift+b");
    "browser.page" => k("ctrl+shift+x l"), k("ctrl+shift+x l");
    "browser.panel" => N, N;
    // Ctrl+H, the browsers' own, is Backspace in a terminal; Ctrl+Shift+Y
    // the next tab that needs you.
    "browser.history" => k("ctrl+shift+x y"), k("ctrl+shift+x y");
    "browser.movePage" => N, N;
    // Ctrl+Shift+X Shift+N is New Task; ≡ and the browser's ⋯ have it.
    "browser.privatePage" => N, N;
    "browser.focusAddress" => k("ctrl+shift+g l"), k("ctrl+shift+g l");
    // The browsers' own, while the browser has the keyboard.
    "browser.inspector" => k("ctrl+shift+i"), k("ctrl+shift+i");
    "browser.console" => k("ctrl+shift+j"), k("ctrl+shift+j");
    "browser.selectElement" => k("ctrl+shift+c"), k("ctrl+shift+c");
    "browser.pageSource" => k("ctrl+u"), k("ctrl+u");
    "browser.timeline" => N, N;
    // Esc would be taken from the page; ↻ is ✕ while it loads.
    "browser.stop" => N, N;
    "browser.newPage" => k("ctrl+t"), k("ctrl+t");
    "browser.closePage" => k("ctrl+w"), k("ctrl+w");
    "browser.reopenPage" => k("ctrl+shift+t"), k("ctrl+shift+t");
    "browser.openLocation" => k("ctrl+l"), k("ctrl+l");
    "browser.reload" => k("ctrl+r"), k("ctrl+r");
    "browser.reloadFromOrigin" => k("ctrl+shift+r"), k("ctrl+shift+r");
    "browser.back" => k("alt+left"), k("alt+left");
    "browser.forward" => k("alt+right"), k("alt+right");
    "browser.printKey" => k("ctrl+p"), k("ctrl+p");
    "browser.saveAddress" => k("ctrl+d"), k("ctrl+d");
    "browser.find" => k("ctrl+f"), k("ctrl+f");
    "usage.show" => k("ctrl+shift+x u"), k("ctrl+shift+x u");
    "search.terminal" => N, N;
    // Editing: where text is typed.
    "edit.undo" => k("ctrl+z"), k("ctrl+z");
    "edit.redo" => k("ctrl+y"), k("ctrl+y");
    "edit.cut" => k("ctrl+x"), k("ctrl+x");
    "edit.copy" => k("ctrl+c"), k("ctrl+c");
    "edit.paste" => k("ctrl+v"), k("ctrl+v");
    "edit.selectAll" => k("ctrl+a"), k("ctrl+a");
    "clipboard.history" => N, N;
    "agents.askSelection" => k("ctrl+shift+d"), k("ctrl+shift+d");
    "agents.queuePrompt" => N, N;
    "edit.find" => k("ctrl+f"), k("ctrl+f");
    // Ctrl+Shift+F is the terminal's search, Ghostty's.
    "search.files" => k("ctrl+shift+x f"), k("ctrl+shift+x f");
    "file.save" => k("ctrl+s"), k("ctrl+s");
    "file.saveAll" => N, N;
    "file.saveAs" => N, N;
    // Terminal
    "terminal.clear" => k("ctrl+shift+k"), k("ctrl+shift+k");
    "terminal.fontBigger" => N, N;
    "terminal.fontSmaller" => N, N;
    "terminal.fontReset" => N, N;
    "terminal.promptPrevious" => k("ctrl+shift+up"), k("ctrl+shift+up");
    "terminal.promptNext" => k("ctrl+shift+down"), k("ctrl+shift+down");
    // Ctrl+Shift+C is the terminal's copy.
    "terminal.copyOutput" => k("ctrl+shift+x shift+c"), k("ctrl+shift+x shift+c");
    // Ctrl+Shift+R reopens a closed tab, and Ctrl+Shift+L is the editor's in a file, where
    // the window's own key would never be heard: X leads to Shift+L, the last command.
    "terminal.rerun" => k("ctrl+shift+x shift+l"), k("ctrl+shift+x shift+l");
    "terminal.commands" => k("ctrl+shift+h"), k("ctrl+shift+h");
    // Ctrl+Shift+X leads, and Ctrl+Shift+M is the editor's in a file.
    "terminal.copyMode" => k("ctrl+shift+x shift+x"), k("ctrl+shift+x shift+x");
    "terminal.openOutput" => N, N;
    "terminal.saveOutput" => N, N;
    "terminal.scrollTop" => N, N;
    "terminal.scrollBottom" => N, N;
    // Window
    "window.new" => k("ctrl+shift+n"), k("ctrl+shift+n");
    "window.close" => k("alt+f4"), k("alt+f4");
    // The desktop's.
    "window.minimize" => N, N;
    // Editor: VS Code's keys on each system, as `overterm-editor` has them.
    "editor.goToFile" => k("ctrl+p"), k("ctrl+p");
    "editor.goToLine" => k("ctrl+g"), k("ctrl+g");
    "editor.goToSymbol" => k("ctrl+shift+o"), k("ctrl+shift+o");
    "editor.goToDefinition" => k("f12"), k("f12");
    "editor.findReferences" => k("shift+f12"), k("shift+f12");
    "editor.goBack" => k("alt+left"), k("alt+left");
    "editor.goForward" => k("alt+right"), k("alt+right");
    "editor.nextProblem" => k("f8"), k("f8");
    "editor.previousProblem" => k("shift+f8"), k("shift+f8");
    "editor.problems" => k("ctrl+shift+m"), k("ctrl+shift+m");
    "editor.fixProblems" => N, N;
    // Alt+F8 resizes the window on GNOME and KDE.
    "editor.nextConflict" => k("ctrl+f8"), k("alt+f8");
    "editor.previousConflict" => k("ctrl+shift+f8"), k("alt+shift+f8");
    "editor.acceptOurs" => N, N;
    "editor.acceptTheirs" => N, N;
    "editor.acceptBoth" => N, N;
    "editor.markResolved" => N, N;
    "editor.conflictPanes" => N, N;
    // Alt+F1 is the desktop's on Linux.
    "editor.showHover" => k("ctrl+f1"), k("ctrl+f1");
    "editor.complete" => k("ctrl+space"), k("ctrl+space");
    "editor.parameterHints" => k("ctrl+shift+space"), k("ctrl+shift+space");
    "editor.format" => k("ctrl+shift+i"), k("alt+shift+f");
    "editor.toggleComment" => k("ctrl+/"), k("ctrl+/");
    "editor.moveLineUp" => k("alt+up"), k("alt+up");
    "editor.moveLineDown" => k("alt+down"), k("alt+down");
    // VS Code's Ctrl+Shift+Alt+↑↓ moves the window to another workspace on
    // GNOME, and Alt+Shift+↑↓ adds a caret in the editor there.
    "editor.duplicateLineUp" => N, k("alt+shift+up");
    "editor.duplicateLineDown" => N, k("alt+shift+down");
    "editor.deleteLine" => k("ctrl+shift+k"), k("ctrl+shift+k");
    "editor.insertLineBelow" => k("ctrl+enter"), k("ctrl+enter");
    "editor.insertLineAbove" => k("ctrl+shift+enter"), k("ctrl+shift+enter");
    "editor.selectNext" => k("ctrl+d"), k("ctrl+d");
    "editor.selectAll" => k("ctrl+shift+l"), k("ctrl+shift+l");
    "editor.joinLines" => k("ctrl+j"), k("ctrl+j");
    "editor.indent" => k("ctrl+]"), k("ctrl+]");
    "editor.outdent" => k("ctrl+["), k("ctrl+[");
    "editor.toggleSoftWrap" => k("alt+z"), k("alt+z");
    "editor.fold" => k("ctrl+k ctrl+["), k("ctrl+k ctrl+[");
    "editor.unfold" => k("ctrl+k ctrl+]"), k("ctrl+k ctrl+]");
    "editor.foldAll" => k("ctrl+k ctrl+0"), k("ctrl+k ctrl+0");
    "editor.unfoldAll" => k("ctrl+k ctrl+j"), k("ctrl+k ctrl+j");
    "editor.foldLevel1" => k("ctrl+k ctrl+1"), k("ctrl+k ctrl+1");
    "editor.foldLevel2" => k("ctrl+k ctrl+2"), k("ctrl+k ctrl+2");
    "editor.foldLevel3" => k("ctrl+k ctrl+3"), k("ctrl+k ctrl+3");
    "editor.toggleZoom" => k("shift+escape"), k("shift+escape");
    "editor.markdownPreview" => k("ctrl+shift+v"), k("ctrl+shift+v");
    "editor.markdownBold" => N, N;
    "editor.markdownItalic" => N, N;
    "editor.markdownToggleTask" => N, N;
    "editor.inlineDiff" => N, N;
    // Alt+F5 restores the window on GNOME: F7, VS Code's next change in a diff.
    "editor.nextChange" => k("f7"), k("alt+f5");
    "editor.previousChange" => k("shift+f7"), k("alt+shift+f5");
    "editor.revertHunk" => N, N;
    "editor.copyNoteLink" => N, N;
    "editor.notesMentioning" => N, N;
    "terraform.validate" => N, N;
    "database.runAll" => N, N;
    "database.nextResult" => N, N;
    "database.previousResult" => N, N;
    "database.focusResults" => N, N;
    "database.filterRows" => N, N;
    "database.columns" => N, N;
    "database.record" => N, N;
    "database.goToError" => N, N;
    "editor.closeFile" => k("ctrl+w"), k("ctrl+w");
    "editor.nextFile" => k("ctrl+pagedown"), k("ctrl+pagedown");
    "editor.previousFile" => k("ctrl+pageup"), k("ctrl+pageup");
    "editor.recentFile" => k("ctrl+`"), k("ctrl+`");
];

#[cfg(test)]
mod tests;
