//! What the editor's keys do, in one list. A command is on the key the person chose
//! for it (`overterm_field::chosen`), or else on ours.
//!
//! On macOS they are the ones of the app people have now; elsewhere VS Code's.

use std::rc::Rc;

use gpui::{
    Action, App, KeyBinding, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke, Modifiers,
    actions,
};
use gpui_base::actions as moves;
use gpui_base::input::{self as view, Enter};
use overterm_field::chosen;
use overterm_field::edit::words;
// The app's own menus have these too.
pub use overterm_field::edit::{Find, Save};

actions!(
    editor,
    [
        SaveAs,
        CreateFile,
        FindNext,
        FindPrevious,
        Replace,
        ReplaceAll,
        NextChange,
        PreviousChange,
        ShowOldLines,
        RevertHunk,
        NextConflict,
        PreviousConflict,
        AcceptOurs,
        AcceptTheirs,
        AcceptBoth,
        MarkResolved,
        InsertLineBelow,
        InsertLineAbove,
        ToggleComment,
        Bold,
        Italic,
        ToggleTask,
        MoveLinesUp,
        MoveLinesDown,
        CopyLinesUp,
        CopyLinesDown,
        DeleteLines,
        JoinLines,
        SelectNextMatch,
        SelectAllMatches,
        ToggleWrap,
        Fold,
        Unfold,
        ToggleFold,
        FoldAll,
        UnfoldAll,
        FoldLevel1,
        FoldLevel2,
        FoldLevel3,
        NextProblem,
        PreviousProblem,
        ListProblems,
        FixProblems,
        Complete,
        ShowSignature,
        ShowHover,
        GoToDefinition,
        FindReferences,
        GoToSymbol,
        RenameSymbol,
        FormatDocument,
        Validate,
        ShowCommit,
        OpenElsewhere,
        OpenWith,
        Run,
        CopyNoteLink,
        NotesMentioning,
        RestartServer,
        GoBack,
        GoForward,
        GoToLine,
        GoToFile,
        ShowMenu,
    ]
);

/// Where a key means it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In any field, the text among them.
    Field,
    /// In the text.
    Text,
    /// In the text and in what is around it: the find bar.
    Editor,
}

/// The names the parts of the editor have for the keyboard.
pub(crate) const EDITOR: &str = "OvertermEditor";
pub(crate) const TEXT: &str = "OvertermEditorText";

impl Place {
    fn predicate(self) -> &'static str {
        match self {
            Self::Field => "Input",
            Self::Text => "OvertermEditorText > Input",
            Self::Editor => EDITOR,
        }
    }
}

pub struct Command {
    pub id: &'static str,
    /// As a menu would have it.
    pub title: &'static str,
    pub place: Place,
    pub macos: &'static [&'static str],
    pub windows: &'static [&'static str],
    pub linux: &'static [&'static str],
    action: fn() -> Box<dyn Action>,
}

impl Command {
    pub fn action(&self) -> Box<dyn Action> {
        (self.action)()
    }

    /// The keys it has now.
    pub fn keys(&self, cx: &App) -> Vec<String> {
        chosen::keys(self.id, self.ours(), cx)
    }

    /// Those it has on this system when nobody says anything.
    pub fn ours(&self) -> &'static [&'static str] {
        if cfg!(target_os = "macos") {
            self.macos
        } else if cfg!(windows) {
            self.windows
        } else {
            self.linux
        }
    }

    /// The one of its keys to show: the first we give it if that is among
    /// them, else the one that counts most. The view brings keys of its own.
    pub(crate) fn main_of<'a>(&self, bound: &'a [KeyBinding], cx: &App) -> Option<&'a KeyBinding> {
        let first = self.keys(cx).first().map(|it| chosen::heard(it, cx));
        let first = first.and_then(|it| Keystroke::parse_with_os(&it, cx.platform_info().os).ok());
        let is_first = |one: &&KeyBinding| match (one.keystrokes(), &first) {
            ([only], Some(first)) => only.inner() == first,
            _ => false,
        };
        bound.iter().find(is_first).or(bound.last())
    }

    pub fn all() -> &'static [Self] {
        ALL
    }

    pub fn named(id: &str) -> Option<&'static Self> {
        ALL.iter().find(|one| one.id == id)
    }
}

/// Keys as this system's menus write them.
pub(crate) fn shown(keys: &[KeybindingKeystroke]) -> String {
    let is_mac = cfg!(target_os = "macos");
    let all = keys.iter().map(|one| written(one.modifiers(), one.key(), is_mac));
    all.collect::<Vec<_>>().join(" ")
}

/// `⌥⇧F` on a Mac, `Alt+Shift+F` elsewhere.
fn written(held: &Modifiers, key: &str, is_mac: bool) -> String {
    let platform = if cfg!(windows) { "Win+" } else { "Super+" };
    let signs = [
        (held.control, "⌃", "Ctrl+"),
        (held.alt, "⌥", "Alt+"),
        (held.shift, "⇧", "Shift+"),
        (held.platform, "⌘", platform),
    ];
    let held = signs.into_iter().filter(|(is_held, ..)| *is_held);
    let mut all: String = held.map(|(_, mac, other)| if is_mac { mac } else { other }).collect();
    let sign = match key {
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "enter" if is_mac => "↩",
        "tab" if is_mac => "⇥",
        "escape" if is_mac => "⎋",
        "backspace" if is_mac => "⌫",
        "delete" if is_mac => "⌦",
        _ => "",
    };
    all += sign;
    if sign.is_empty() {
        let mut letters = key.chars();
        all.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        all += letters.as_str();
    }
    all
}

/// The keys of every command. The app calls it again after it has cleared its
/// own: GPUI only clears all of them at once.
pub fn bind_keys(cx: &mut App) {
    let mut bindings = Vec::new();
    // Of two on one key the later is asked first.
    let (chosen, ours) = ALL.iter().partition::<Vec<_>, _>(|it| chosen::is_chosen(it.id, cx));
    for command in ours.into_iter().chain(chosen) {
        let place = KeyBindingContextPredicate::parse(command.place.predicate())
            .map(Rc::new)
            .expect("written above");
        for keys in command.keys(cx) {
            // A key named by its sign (`cmd-/`) is where the system has it on
            // the keyboard in use.
            let keys = chosen::heard(&keys, cx);
            match KeyBinding::load(&keys, command.action(), Some(place.clone()), true, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(error) => debug_assert!(false, "{keys}: {error}"),
            }
        }
    }
    cx.bind_keys(bindings);
}

macro_rules! commands {
    ($($id:literal, $title:expr, $place:ident, $action:expr,
       $macos:expr, $windows:expr, $linux:expr;)*) => {
        &[$(Command {
            id: $id,
            title: $title,
            place: Place::$place,
            macos: &$macos,
            windows: &$windows,
            linux: &$linux,
            action: || Box::new($action),
        }),*]
    };
}

#[rustfmt::skip]
const ALL: &[Command] = commands![
    "file.save", words::SAVE, Editor, Save, ["cmd-s"], ["ctrl-s"], ["ctrl-s"];
    // Elsewhere VS Code's is the window's, for the sidebar.
    "file.saveAs", "Save As…", Editor, SaveAs, ["cmd-shift-s"], [], [];
    // Where there is no text yet: Return does it as well.
    "editor.createFile", "Create File", Editor, CreateFile, [], [], [];
    "edit.undo", words::UNDO, Field, view::Undo, ["cmd-z"], ["ctrl-z"], ["ctrl-z"];
    "edit.redo", words::REDO, Field, view::Redo, ["cmd-shift-z"], ["ctrl-y", "ctrl-shift-z"], ["ctrl-y", "ctrl-shift-z"];
    "edit.cut", words::CUT, Field, view::Cut, ["cmd-x"], ["ctrl-x", "shift-delete"], ["ctrl-x", "shift-delete"];
    "edit.copy", words::COPY, Field, view::Copy, ["cmd-c"], ["ctrl-c", "ctrl-insert"], ["ctrl-c", "ctrl-insert"];
    "edit.paste", words::PASTE, Field, view::Paste, ["cmd-v"], ["ctrl-v", "shift-insert"], ["ctrl-v", "shift-insert"];
    "edit.selectAll", words::SELECT_ALL, Field, view::SelectAll, ["cmd-a"], ["ctrl-a"], ["ctrl-a"];
    "edit.find", words::FIND, Editor, Find, ["cmd-f"], ["ctrl-f"], ["ctrl-f"];
    "editor.findNext", "Find Next", Editor, FindNext, ["cmd-g", "f3"], ["f3"], ["f3"];
    "editor.findPrevious", "Find Previous", Editor, FindPrevious, ["cmd-shift-g", "shift-f3"], ["shift-f3"], ["shift-f3"];
    // On a Mac ⌥⌘F and ⇧⌘H are the app's.
    "editor.replace", "Replace…", Editor, Replace, ["cmd-shift-alt-f"], ["ctrl-h"], ["ctrl-h"];
    "editor.replaceAll", "Replace All", Editor, ReplaceAll, ["cmd-alt-enter"], ["ctrl-alt-enter"], ["ctrl-alt-enter"];
    "editor.nextChange", "Next Change", Editor, NextChange, ["alt-f5"], ["alt-f5"], ["f7"];
    "editor.previousChange", "Previous Change", Editor, PreviousChange, ["shift-alt-f5"], ["shift-alt-f5"], ["shift-f7"];
    "editor.showOldLines", "Show Old Lines", Text, ShowOldLines, [], [], [];
    "editor.revertHunk", "Revert Hunk", Text, RevertHunk, [], [], [];
    "editor.nextConflict", "Next Conflict", Editor, NextConflict, ["alt-f8"], ["alt-f8"], ["ctrl-f8"];
    "editor.previousConflict", "Previous Conflict", Editor, PreviousConflict, ["shift-alt-f8"], ["shift-alt-f8"], ["ctrl-shift-f8"];
    "editor.acceptOurs", "Accept Ours", Text, AcceptOurs, [], [], [];
    "editor.acceptTheirs", "Accept Theirs", Text, AcceptTheirs, [], [], [];
    "editor.acceptBoth", "Accept Both", Text, AcceptBoth, [], [], [];
    "editor.markResolved", "Mark Resolved", Editor, MarkResolved, [], [], [];
    "editor.toggleComment", "Toggle Line Comment", Text, ToggleComment, ["cmd-/"], ["ctrl-/"], ["ctrl-/"];
    "editor.markdownBold", "Bold (Markdown)", Text, Bold, [], [], [];
    "editor.markdownItalic", "Italic (Markdown)", Text, Italic, [], [], [];
    "editor.markdownToggleTask", "Toggle Task (Markdown)", Text, ToggleTask, [], [], [];
    "editor.moveLineUp", "Move Line Up", Text, MoveLinesUp, ["alt-up"], ["alt-up"], ["alt-up"];
    "editor.moveLineDown", "Move Line Down", Text, MoveLinesDown, ["alt-down"], ["alt-down"], ["alt-down"];
    "editor.duplicateLineUp", "Duplicate Line Up", Text, CopyLinesUp, ["shift-alt-up"], ["shift-alt-up"], [];
    "editor.duplicateLineDown", "Duplicate Line Down", Text, CopyLinesDown, ["shift-alt-down"], ["shift-alt-down"], [];
    "editor.deleteLine", "Delete Line", Text, DeleteLines, ["cmd-shift-k"], ["ctrl-shift-k"], ["ctrl-shift-k"];
    "editor.insertLineBelow", "Insert Line Below", Text, InsertLineBelow, ["cmd-enter"], ["ctrl-enter"], ["ctrl-enter"];
    "editor.insertLineAbove", "Insert Line Above", Text, InsertLineAbove, ["cmd-shift-enter"], ["ctrl-shift-enter"], ["ctrl-shift-enter"];
    "editor.joinLines", "Join Lines", Text, JoinLines, ["ctrl-j"], ["ctrl-j"], ["ctrl-j"];
    "editor.indent", "Indent", Text, view::Indent, ["cmd-]"], ["ctrl-]"], ["ctrl-]"];
    "editor.outdent", "Outdent", Text, view::Outdent, ["cmd-["], ["ctrl-["], ["ctrl-["];
    "editor.selectNext", "Add Next Match to Selection", Text, SelectNextMatch, ["cmd-d"], ["ctrl-d"], ["ctrl-d"];
    "editor.selectAll", "Select All Matches", Text, SelectAllMatches, ["cmd-shift-l"], ["ctrl-shift-l"], ["ctrl-shift-l"];
    "editor.addCaretAbove", "Add Caret Above", Text, view::AddCursorAbove, ["ctrl-shift-up"], ["ctrl-alt-up"], ["shift-alt-up"];
    "editor.addCaretBelow", "Add Caret Below", Text, view::AddCursorBelow, ["ctrl-shift-down"], ["ctrl-alt-down"], ["shift-alt-down"];
    "editor.toggleSoftWrap", "Toggle Soft Wrap", Text, ToggleWrap, ["alt-z"], ["alt-z"], ["alt-z"];
    // Ctrl-Shift-[ and ], which VS Code has as well, are the window's. On a Mac
    // those of two keys have none: ⌘K is the app's.
    "editor.fold", "Fold", Text, Fold, ["cmd-alt-["], ["ctrl-k ctrl-["], ["ctrl-k ctrl-["];
    "editor.unfold", "Unfold", Text, Unfold, ["cmd-alt-]"], ["ctrl-k ctrl-]"], ["ctrl-k ctrl-]"];
    "editor.toggleFold", "Toggle Fold", Text, ToggleFold, [], ["ctrl-k ctrl-l"], ["ctrl-k ctrl-l"];
    "editor.foldAll", "Fold All", Text, FoldAll, [], ["ctrl-k ctrl-0"], ["ctrl-k ctrl-0"];
    "editor.unfoldAll", "Unfold All", Text, UnfoldAll, [], ["ctrl-k ctrl-j"], ["ctrl-k ctrl-j"];
    "editor.foldLevel1", "Fold Level 1", Text, FoldLevel1, [], ["ctrl-k ctrl-1"], ["ctrl-k ctrl-1"];
    "editor.foldLevel2", "Fold Level 2", Text, FoldLevel2, [], ["ctrl-k ctrl-2"], ["ctrl-k ctrl-2"];
    "editor.foldLevel3", "Fold Level 3", Text, FoldLevel3, [], ["ctrl-k ctrl-3"], ["ctrl-k ctrl-3"];
    "editor.nextProblem", "Next Problem", Text, NextProblem, ["f8"], ["f8"], ["f8"];
    "editor.previousProblem", "Previous Problem", Text, PreviousProblem, ["shift-f8"], ["shift-f8"], ["shift-f8"];
    "editor.problems", "Problems in Open Files…", Editor, ListProblems, ["cmd-shift-m"], ["ctrl-shift-m"], ["ctrl-shift-m"];
    "editor.fixProblems", "Ask an Agent to Fix Problems…", Editor, FixProblems, [], [], [];
    "editor.complete", "Show Completions", Text, Complete, ["ctrl-space"], ["ctrl-space"], ["ctrl-space"];
    "editor.parameterHints", "Show Parameter Hints", Text, ShowSignature, [], ["ctrl-shift-space"], ["ctrl-shift-space"];
    "editor.showHover", "Show Hover", Text, ShowHover, ["alt-f1"], ["ctrl-f1"], ["ctrl-f1"];
    "editor.goToDefinition", "Go to Definition", Text, GoToDefinition, ["f12"], ["f12"], ["f12"];
    "editor.findReferences", "Find All References", Text, FindReferences, ["shift-f12"], ["shift-f12"], ["shift-f12"];
    "editor.renameSymbol", "Rename Symbol…", Text, RenameSymbol, ["f2"], ["f2"], ["f2"];
    "editor.format", "Format Document", Text, FormatDocument, ["shift-alt-f"], ["shift-alt-f"], ["ctrl-shift-i"];
    "editor.openElsewhere", "Open in Another Program", Editor, OpenElsewhere, [], [], [];
    "editor.openWith", "Open With…", Editor, OpenWith, [], [], [];
    "editor.run", "Run…", Editor, Run, [], [], [];
    "editor.copyNoteLink", "Copy Link for Notes", Editor, CopyNoteLink, [], [], [];
    "editor.notesMentioning", "Notes Mentioning This File", Editor, NotesMentioning, [], [], [];
    "editor.showCommit", "Show Line’s Last Commit", Editor, ShowCommit, [], [], [];
    "terraform.validate", "Validate Terraform", Editor, Validate, [], [], [];
    "editor.goBack", "Go Back", Editor, GoBack, ["ctrl--"], ["alt-left"], ["alt-left", "ctrl-alt--"];
    // With Shift the key gives another sign, and is known by that.
    "editor.goForward", "Go Forward", Editor, GoForward, ["ctrl-_"], ["alt-right"], ["alt-right", "ctrl-_"];
    "editor.goToFile", "Go to File…", Editor, GoToFile, ["cmd-p"], ["ctrl-p"], ["ctrl-p"];
    "editor.goToLine", "Go to Line…", Editor, GoToLine, ["ctrl-g"], ["ctrl-g"], ["ctrl-g"];
    "editor.showMenu", "Show Context Menu", Text, ShowMenu, ["shift-f10"], ["shift-f10", "menu"], ["shift-f10", "menu"];
    "editor.restartServer", "Restart Language Server", Editor, RestartServer, [], [], [];
    "editor.goToSymbol", "Go to Symbol in File…", Editor, GoToSymbol, ["cmd-shift-o"], ["ctrl-shift-o"], ["ctrl-shift-o"];

    "editor.newLine", "New Line", Field, Enter { secondary: false, shift: false }, ["enter"], ["enter"], ["enter"];
    "editor.newLineShifted", "New Line", Field, Enter { secondary: false, shift: true }, ["shift-enter"], ["shift-enter"], ["shift-enter"];
    "editor.tab", "Tab", Text, view::IndentInline, ["tab"], ["tab"], ["tab"];
    "editor.backTab", "Back Tab", Text, view::OutdentInline, ["shift-tab"], ["shift-tab"], ["shift-tab"];
    "editor.escape", "Leave", Field, view::Escape, ["escape"], ["escape"], ["escape"];
    "editor.characters", "Emoji & Symbols", Field, view::ShowCharacterPalette, ["ctrl-cmd-space"], [], [];

    "editor.deleteBack", "Delete Back", Field, view::Backspace, ["backspace", "shift-backspace", "ctrl-h"], ["backspace", "shift-backspace"], ["backspace", "shift-backspace"];
    "editor.deleteForward", "Delete Forward", Field, view::Delete, ["delete", "shift-delete", "ctrl-d"], ["delete"], ["delete"];
    "editor.deleteWordBack", "Delete Word Back", Field, view::DeleteToPreviousWordStart, ["alt-backspace"], ["ctrl-backspace"], ["ctrl-backspace"];
    "editor.deleteWordForward", "Delete Word Forward", Field, view::DeleteToNextWordEnd, ["alt-delete"], ["ctrl-delete"], ["ctrl-delete"];
    "editor.deleteToLineStart", "Delete to Line Start", Field, view::DeleteToBeginningOfLine, ["cmd-backspace"], [], [];
    "editor.deleteToLineEnd", "Delete to Line End", Field, view::DeleteToEndOfLine, ["cmd-delete", "ctrl-k"], [], [];

    "editor.left", "Left", Field, view::MoveLeft, ["left", "ctrl-b"], ["left"], ["left"];
    "editor.right", "Right", Field, view::MoveRight, ["right", "ctrl-f"], ["right"], ["right"];
    "editor.up", "Up", Field, view::MoveUp, ["up", "ctrl-p"], ["up"], ["up"];
    "editor.down", "Down", Field, view::MoveDown, ["down", "ctrl-n"], ["down"], ["down"];
    "editor.wordLeft", "Word Left", Field, view::MoveToPreviousWord, ["alt-left"], ["ctrl-left"], ["ctrl-left"];
    "editor.wordRight", "Word Right", Field, view::MoveToNextWord, ["alt-right"], ["ctrl-right"], ["ctrl-right"];
    "editor.lineStart", "Line Start", Field, view::MoveHome, ["home", "cmd-left", "ctrl-a"], ["home"], ["home"];
    "editor.lineEnd", "Line End", Field, view::MoveEnd, ["end", "cmd-right", "ctrl-e"], ["end"], ["end"];
    "editor.start", "Start of Text", Field, view::MoveToStart, ["cmd-up"], ["ctrl-home"], ["ctrl-home"];
    "editor.end", "End of Text", Field, view::MoveToEnd, ["cmd-down"], ["ctrl-end"], ["ctrl-end"];
    "editor.pageUp", "Page Up", Field, view::MovePageUp, ["pageup"], ["pageup"], ["pageup"];
    "editor.pageDown", "Page Down", Field, view::MovePageDown, ["pagedown"], ["pagedown"], ["pagedown"];

    "editor.selectLeft", "Select Left", Field, moves::SelectLeft, ["shift-left"], ["shift-left"], ["shift-left"];
    "editor.selectRight", "Select Right", Field, moves::SelectRight, ["shift-right"], ["shift-right"], ["shift-right"];
    "editor.selectUp", "Select Up", Field, moves::SelectUp, ["shift-up"], ["shift-up"], ["shift-up"];
    "editor.selectDown", "Select Down", Field, moves::SelectDown, ["shift-down"], ["shift-down"], ["shift-down"];
    "editor.selectWordLeft", "Select Word Left", Field, view::SelectToPreviousWordStart, ["shift-alt-left"], ["ctrl-shift-left"], ["ctrl-shift-left"];
    "editor.selectWordRight", "Select Word Right", Field, view::SelectToNextWordEnd, ["shift-alt-right"], ["ctrl-shift-right"], ["ctrl-shift-right"];
    "editor.selectToLineStart", "Select to Line Start", Field, view::SelectToStartOfLine, ["shift-home", "cmd-shift-left", "ctrl-shift-a"], ["shift-home"], ["shift-home"];
    "editor.selectToLineEnd", "Select to Line End", Field, view::SelectToEndOfLine, ["shift-end", "cmd-shift-right", "ctrl-shift-e"], ["shift-end"], ["shift-end"];
    "editor.selectToStart", "Select to Start of Text", Field, view::SelectToStart, ["cmd-shift-up"], ["ctrl-shift-home"], ["ctrl-shift-home"];
    "editor.selectToEnd", "Select to End of Text", Field, view::SelectToEnd, ["cmd-shift-down"], ["ctrl-shift-end"], ["ctrl-shift-end"];
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashMap, HashSet};

    #[gpui::test]
    fn every_key_can_be_bound(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            for command in ALL {
                for keys in [command.macos, command.windows, command.linux].concat() {
                    let bound = KeyBinding::load(keys, command.action(), None, true, None, cx);
                    assert!(bound.is_ok(), "{}: {keys}", command.id);
                }
            }
            bind_keys(cx);
        });
    }

    #[test]
    fn keys_as_a_menu_writes_them() {
        let as_written = |key: &'static str, is_mac| {
            let key = gpui::Keystroke::parse(key).unwrap();
            written(&key.modifiers, &key.key, is_mac)
        };
        for (key, mac, other) in [
            ("shift-alt-f", "⌥⇧F", "Alt+Shift+F"),
            ("ctrl-/", "⌃/", "Ctrl+/"),
            ("shift-f12", "⇧F12", "Shift+F12"),
            ("alt-left", "⌥←", "Alt+←"),
            ("ctrl-pageup", "⌃Pageup", "Ctrl+Pageup"),
        ] {
            assert_eq!((&*as_written(key, true), &*as_written(key, false)), (mac, other));
        }
        assert_eq!(as_written("cmd-x", true), "⌘X");
    }

    /// Two columns that are easily taken for one another.
    #[test]
    fn linux_differs_from_windows_where_vs_code_does() {
        let differ = ALL.iter().filter(|one| one.windows != one.linux);
        let differ: Vec<_> =
            differ.map(|one| (one.id, one.windows.join(" "), one.linux.join(" "))).collect();
        let differ: Vec<_> = differ.iter().map(|(id, of, on)| (*id, &**of, &**on)).collect();
        assert_eq!(
            differ,
            [
                ("editor.nextChange", "alt-f5", "f7"),
                ("editor.previousChange", "shift-alt-f5", "shift-f7"),
                ("editor.nextConflict", "alt-f8", "ctrl-f8"),
                ("editor.previousConflict", "shift-alt-f8", "ctrl-shift-f8"),
                // GNOME has ⌃⌥⇧↑ and ↓ for its workspaces.
                ("editor.duplicateLineUp", "shift-alt-up", ""),
                ("editor.duplicateLineDown", "shift-alt-down", ""),
                ("editor.addCaretAbove", "ctrl-alt-up", "shift-alt-up"),
                ("editor.addCaretBelow", "ctrl-alt-down", "shift-alt-down"),
                ("editor.format", "shift-alt-f", "ctrl-shift-i"),
                ("editor.goBack", "alt-left", "alt-left ctrl-alt--"),
                ("editor.goForward", "alt-right", "alt-right ctrl-_"),
            ]
        );
    }

    /// What the settings have no command for, so that `keybindings.json` can't
    /// name it. Whoever joins the two decides for each.
    #[rustfmt::skip]
    const NOT_IN_THE_SETTINGS: &[&str] = &[
        "editor.findNext", "editor.findPrevious", "editor.replace", "editor.replaceAll",
        "editor.addCaretAbove", "editor.addCaretBelow",
        "editor.showOldLines", "editor.toggleFold",
        "editor.renameSymbol", "editor.restartServer", "editor.showCommit",
        "editor.openElsewhere", "editor.openWith", "editor.run",
        "editor.showMenu", "editor.characters", "editor.createFile",
        // Keys that type, and that end something.
        "editor.newLine", "editor.newLineShifted", "editor.tab", "editor.backTab", "editor.escape",
        "editor.deleteBack", "editor.deleteForward",
        "editor.deleteWordBack", "editor.deleteWordForward",
        "editor.deleteToLineStart", "editor.deleteToLineEnd",
        // Keys that move the caret, and select.
        "editor.left", "editor.right", "editor.up", "editor.down",
        "editor.wordLeft", "editor.wordRight", "editor.lineStart", "editor.lineEnd",
        "editor.start", "editor.end", "editor.pageUp", "editor.pageDown",
        "editor.selectLeft", "editor.selectRight", "editor.selectUp", "editor.selectDown",
        "editor.selectWordLeft", "editor.selectWordRight",
        "editor.selectToLineStart", "editor.selectToLineEnd",
        "editor.selectToStart", "editor.selectToEnd",
    ];

    /// By the names that the Swift app gave them, which people's
    /// `keybindings.json` have.
    #[test]
    fn the_settings_have_our_commands() {
        let is_known = |id: &&str| overterm_settings::keybindings::command(id).is_some();
        let unknown: BTreeSet<_> =
            ALL.iter().map(|one| one.id).filter(|id| !is_known(id)).collect();
        let expected: BTreeSet<_> = NOT_IN_THE_SETTINGS.iter().copied().collect();
        let left: Vec<_> = unknown.symmetric_difference(&expected).collect();
        assert!(left.is_empty(), "in one of the two lists alone: {left:?}");
    }

    #[test]
    fn no_key_means_two_things_and_no_name_is_twice() {
        let mut ids = HashSet::new();
        assert!(ALL.iter().all(|command| ids.insert(command.id)));
        for keys_of in
            [|one: &Command| one.macos, |one: &Command| one.windows, |one: &Command| one.linux]
        {
            let mut keys = HashMap::new();
            for command in ALL {
                for key in keys_of(command) {
                    let mut parts: Vec<_> = key.split('-').collect();
                    parts.sort_unstable();
                    let other = keys.insert(parts, command.id);
                    assert_eq!(other, None, "{key} is {} too", command.id);
                }
            }
        }
    }
}
