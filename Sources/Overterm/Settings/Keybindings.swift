import AppKit
import Carbon.HIToolbox
import Combine
import GhosttyKit

/// A key with its modifiers, written as keybindings.json has it:
/// "cmd+shift+d", "ctrl+alt+left", "cmd+=" — VS Code's form.
package struct KeyCombo: Hashable, Sendable {
    package var control = false
    package var option = false
    package var shift = false
    package var command = false
    /// A character ("d", "[", "=") or a named key ("enter", "up", "f5").
    package var key: String

    package static let namedKeys: [String] =
        [
            "enter", "tab", "space", "escape", "backspace", "delete", "up", "down", "left", "right", "home", "end", "pageup", "pagedown",
        ] + (1...12).map { "f\($0)" }

    package init(control: Bool = false, option: Bool = false, shift: Bool = false, command: Bool = false, key: String) {
        self.control = control
        self.option = option
        self.shift = shift
        self.command = command
        self.key = key
    }

    /// "cmd+shift+d"; nil when it isn't one key with modifiers.
    package init?(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespaces).lowercased()
        // The key may itself be "+" ("cmd++").
        var parts = trimmed.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        if trimmed.hasSuffix("++") {
            parts.removeLast(2)
            parts.append("+")
        }
        guard let last = parts.popLast(), !last.isEmpty else { return nil }
        for part in parts {
            switch part {
            case "cmd", "command", "super": command = true
            case "shift": shift = true
            case "alt", "opt", "option": option = true
            case "ctrl", "control": control = true
            default: return nil
            }
        }
        guard last.count == 1 || Self.namedKeys.contains(last) else { return nil }
        key = last
    }

    /// As keybindings.json writes it, modifiers in a fixed order.
    package var text: String {
        (control ? "ctrl+" : "") + (option ? "alt+" : "") + (shift ? "shift+" : "") + (command ? "cmd+" : "") + key
    }

    /// As menus show it: ⌃⌥⇧⌘ and the key.
    package var display: String { modifiersDisplay + Self.displayName(key) }

    /// Its modifiers alone, as menus show them: ⌃⌥⇧⌘.
    package var modifiersDisplay: String {
        (control ? "⌃" : "") + (option ? "⌥" : "") + (shift ? "⇧" : "") + (command ? "⌘" : "")
    }

    private static func displayName(_ key: String) -> String {
        switch key {
        case "enter": "↩"
        case "tab": "⇥"
        case "space": "Space"
        case "escape": "⎋"
        case "backspace": "⌫"
        case "delete": "⌦"
        case "up": "↑"
        case "down": "↓"
        case "left": "←"
        case "right": "→"
        case "home": "Home"
        case "end": "End"
        case "pageup": "Page Up"
        case "pagedown": "Page Down"
        default: key.uppercased()
        }
    }

    /// As a Ghostty keybind trigger: "super+shift+d", "super+arrow_up".
    package var ghostty: String {
        let name: String =
            switch key {
            case "up", "down", "left", "right": "arrow_" + key
            case "pageup": "page_up"
            case "pagedown": "page_down"
            default: key
            }
        return (control ? "ctrl+" : "") + (option ? "alt+" : "") + (shift ? "shift+" : "") + (command ? "super+" : "") + name
    }

    /// The menu item's key equivalent and modifiers.
    package var menuKey: (key: String, modifiers: NSEvent.ModifierFlags) {
        var modifiers: NSEvent.ModifierFlags = []
        if control { modifiers.insert(.control) }
        if option { modifiers.insert(.option) }
        if shift { modifiers.insert(.shift) }
        if command { modifiers.insert(.command) }
        func function(_ value: Int) -> String { String(UnicodeScalar(value).map(Character.init) ?? " ") }
        let equivalent: String =
            switch key {
            case "enter": "\r"
            case "tab": "\t"
            case "space": " "
            case "escape": "\u{1b}"
            case "backspace": "\u{8}"
            case "delete": function(NSDeleteFunctionKey)
            case "up": function(NSUpArrowFunctionKey)
            case "down": function(NSDownArrowFunctionKey)
            case "left": function(NSLeftArrowFunctionKey)
            case "right": function(NSRightArrowFunctionKey)
            case "home": function(NSHomeFunctionKey)
            case "end": function(NSEndFunctionKey)
            case "pageup": function(NSPageUpFunctionKey)
            case "pagedown": function(NSPageDownFunctionKey)
            default:
                if key.hasPrefix("f"), let n = Int(key.dropFirst()), (1...12).contains(n) { function(NSF1FunctionKey + n - 1) } else { key }
            }
        return (equivalent, modifiers)
    }

    /// A key pressed, by where it is on the keyboard (a US layout's name for
    /// it, as menus and Ghostty's defaults have it): ⌘, stays "cmd+," on a
    /// Turkish Q, where AppKit shows it as ⌘Ö. Nil for a key we can't name
    /// or one with no ⌘/⌃/⌥ (a plain letter isn't a shortcut).
    package init?(event: NSEvent) {
        self.init(pressed: event)
        let isFunctionKey = key.hasPrefix("f") && key.count > 1
        guard command || control || option || isFunctionKey else { return nil }
    }

    /// Any key pressed, shortcut or not: the editor's ⇧⎋ has only a shift.
    package init?(pressed event: NSEvent) {
        guard let key = Self.keyCodes[Int(event.keyCode)] else { return nil }
        let flags = event.modifierFlags
        self.init(
            control: flags.contains(.control), option: flags.contains(.option), shift: flags.contains(.shift),
            command: flags.contains(.command), key: key)
    }

    /// From a Ghostty trigger (the defaults, as its config has them).
    package init?(trigger: ghostty_input_trigger_s) {
        let key: String
        switch trigger.tag {
        case GHOSTTY_TRIGGER_UNICODE:
            guard trigger.key.unicode != 0, let scalar = UnicodeScalar(trigger.key.unicode) else { return nil }
            key = String(Character(scalar)).lowercased()
        case GHOSTTY_TRIGGER_PHYSICAL:
            guard let name = Self.physicalKeys[trigger.key.physical.rawValue] else { return nil }
            key = name
        default:
            return nil
        }
        let mods = trigger.mods.rawValue
        self.init(
            control: mods & GHOSTTY_MODS_CTRL.rawValue != 0, option: mods & GHOSTTY_MODS_ALT.rawValue != 0,
            shift: mods & GHOSTTY_MODS_SHIFT.rawValue != 0, command: mods & GHOSTTY_MODS_SUPER.rawValue != 0, key: key)
    }

    /// The key's virtual key code (a US layout's place for it), for a
    /// system-wide hot key (`ClipboardHotKeys`); nil for a key it can't name.
    package var virtualKeyCode: UInt32? {
        Self.keyCodes.first { $0.value == key }.map { UInt32($0.key) }
    }

    /// The modifiers as Carbon's `RegisterEventHotKey` takes them.
    package var carbonModifiers: UInt32 {
        (command ? UInt32(cmdKey) : 0) | (shift ? UInt32(shiftKey) : 0) | (option ? UInt32(optionKey) : 0) | (control ? UInt32(controlKey) : 0)
    }

    private static let keyCodes: [Int: String] = {
        var codes: [Int: String] = [
            kVK_ANSI_A: "a", kVK_ANSI_B: "b", kVK_ANSI_C: "c", kVK_ANSI_D: "d", kVK_ANSI_E: "e", kVK_ANSI_F: "f", kVK_ANSI_G: "g",
            kVK_ANSI_H: "h", kVK_ANSI_I: "i", kVK_ANSI_J: "j", kVK_ANSI_K: "k", kVK_ANSI_L: "l", kVK_ANSI_M: "m", kVK_ANSI_N: "n",
            kVK_ANSI_O: "o", kVK_ANSI_P: "p", kVK_ANSI_Q: "q", kVK_ANSI_R: "r", kVK_ANSI_S: "s", kVK_ANSI_T: "t", kVK_ANSI_U: "u",
            kVK_ANSI_V: "v", kVK_ANSI_W: "w", kVK_ANSI_X: "x", kVK_ANSI_Y: "y", kVK_ANSI_Z: "z",
            kVK_ANSI_0: "0", kVK_ANSI_1: "1", kVK_ANSI_2: "2", kVK_ANSI_3: "3", kVK_ANSI_4: "4", kVK_ANSI_5: "5", kVK_ANSI_6: "6",
            kVK_ANSI_7: "7", kVK_ANSI_8: "8", kVK_ANSI_9: "9",
            kVK_ANSI_Minus: "-", kVK_ANSI_Equal: "=", kVK_ANSI_LeftBracket: "[", kVK_ANSI_RightBracket: "]", kVK_ANSI_Backslash: "\\",
            kVK_ANSI_Semicolon: ";", kVK_ANSI_Quote: "'", kVK_ANSI_Comma: ",", kVK_ANSI_Period: ".", kVK_ANSI_Slash: "/",
            kVK_ANSI_Grave: "`",
            kVK_Return: "enter", kVK_Tab: "tab", kVK_Space: "space", kVK_Escape: "escape", kVK_Delete: "backspace",
            kVK_ForwardDelete: "delete", kVK_UpArrow: "up", kVK_DownArrow: "down", kVK_LeftArrow: "left", kVK_RightArrow: "right",
            kVK_Home: "home", kVK_End: "end", kVK_PageUp: "pageup", kVK_PageDown: "pagedown",
        ]
        let functions = [kVK_F1, kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8, kVK_F9, kVK_F10, kVK_F11, kVK_F12]
        for (i, code) in functions.enumerated() { codes[code] = "f\(i + 1)" }
        return codes
    }()

    private static let physicalKeys: [UInt32: String] = {
        var names: [UInt32: String] = [:]
        for (i, letter) in "abcdefghijklmnopqrstuvwxyz".enumerated() { names[GHOSTTY_KEY_A.rawValue + UInt32(i)] = String(letter) }
        for i in 0...9 { names[GHOSTTY_KEY_DIGIT_0.rawValue + UInt32(i)] = "\(i)" }
        let named: [(ghostty_input_key_e, String)] = [
            (GHOSTTY_KEY_BACKQUOTE, "`"), (GHOSTTY_KEY_BACKSLASH, "\\"), (GHOSTTY_KEY_BRACKET_LEFT, "["), (GHOSTTY_KEY_BRACKET_RIGHT, "]"),
            (GHOSTTY_KEY_COMMA, ","), (GHOSTTY_KEY_EQUAL, "="), (GHOSTTY_KEY_MINUS, "-"), (GHOSTTY_KEY_PERIOD, "."), (GHOSTTY_KEY_QUOTE, "'"),
            (GHOSTTY_KEY_SEMICOLON, ";"), (GHOSTTY_KEY_SLASH, "/"), (GHOSTTY_KEY_BACKSPACE, "backspace"), (GHOSTTY_KEY_ENTER, "enter"),
            (GHOSTTY_KEY_SPACE, "space"), (GHOSTTY_KEY_TAB, "tab"), (GHOSTTY_KEY_DELETE, "delete"), (GHOSTTY_KEY_END, "end"),
            (GHOSTTY_KEY_HOME, "home"), (GHOSTTY_KEY_PAGE_DOWN, "pagedown"), (GHOSTTY_KEY_PAGE_UP, "pageup"),
            (GHOSTTY_KEY_ARROW_DOWN, "down"), (GHOSTTY_KEY_ARROW_LEFT, "left"), (GHOSTTY_KEY_ARROW_RIGHT, "right"),
            (GHOSTTY_KEY_ARROW_UP, "up"), (GHOSTTY_KEY_ESCAPE, "escape"),
        ]
        for (key, name) in named { names[key.rawValue] = name }
        return names
    }()
}

/// Something a key can do: a menu item (by identifier), a Ghostty action
/// in the terminal, or both.
package struct KeyCommand: Identifiable, Sendable {
    package let id: String
    package let title: String
    package let group: String
    /// The default key; nil for Ghostty's own actions, whose default is
    /// what the user's Ghostty config (or Ghostty) binds.
    package let defaultKey: String?
    /// The Ghostty action that also binds the default key (or, for a
    /// terminal-only command, is the command).
    package let ghostty: String?
    /// A menu item carries it (NSMenuItem.identifier == id).
    package let menu: Bool
    /// Only while the editor has the keyboard, as Zed's `Editor` context:
    /// the editor takes the key before the menu and the terminal never sees
    /// it, so ⌘D can select the next match there and split a pane here.
    package let editor: Bool
    /// Only while the browser has the keyboard (Web Inspector's ⌥⌘I, ⌥⌘C,
    /// ⇧⌘C, Safari's): `BrowserViewController.handleKey` takes the key
    /// before the menu. Its menu item carries no key — elsewhere the key is
    /// another command's (⌥⌘C New Claude Tab, ⇧⌘C Copy Output) or Ghostty's
    /// (⌥⌘I, its own inspector), and Ghostty is never told to let go of it.
    package let browser: Bool

    package init(
        _ id: String, _ title: String, group: String, key: String? = nil, ghostty: String? = nil, menu: Bool = true,
        editor: Bool = false, browser: Bool = false
    ) {
        self.id = id
        self.title = title
        self.group = group
        self.defaultKey = key
        self.ghostty = ghostty
        self.menu = editor ? false : menu
        self.editor = editor
        self.browser = browser
    }

    /// Commands in one scope may not share a key; across scopes they do by
    /// design (⌘W: the editor's Close File, the window's Close).
    package func sharesScope(with other: KeyCommand) -> Bool { editor == other.editor && browser == other.browser }

    /// The key its menu item carries: none for a browser-scoped command.
    package func menuKey(_ key: KeyCombo?) -> KeyCombo? { browser ? nil : key }

    package func matches(_ query: String) -> Bool {
        let query = query.trimmingCharacters(in: .whitespaces).lowercased()
        return query.isEmpty || searchFields.contains { $0.contains(query) }
    }

    /// What Settings' search reads, lowercased: the title, the group, the identifier.
    package var searchFields: [String] { [title, group, id].map { $0.lowercased() } }
}

package enum KeyCommands {
    package static let all: [KeyCommand] = [
        // Overterm
        .init("app.settings", "Settings", group: "Overterm", key: "cmd+,", ghostty: "open_config"),
        // No default key since D-21 gave ⌥⌘O to opencode's tab.
        .init("app.changelog", "View Latest Changelog", group: "Overterm"),
        // CON-G6: every menu item with an action is a command, bindable;
        // none of these has a key by default.
        .init("app.about", "About Overterm", group: "Overterm"),
        .init("app.checkForUpdates", "Check for Updates…", group: "Overterm"),
        .init("help.github", "Overterm on GitHub", group: "Overterm"),
        // No key by default (DISC-N1): ⌘/ is the editor's Toggle Line Comment.
        .init("help.keysHere", "Keys Here", group: "Overterm"),
        // Help ▸ Keyboard Shortcuts: Settings, on this page. No key by default.
        .init("help.shortcuts", "Keyboard Shortcuts", group: "Overterm"),
        // Help ▸ What's New in …: Settings ▸ About at the changelog. No key by default.
        .init("help.whatsNew", "What's New", group: "Overterm"),
        // Help ▸ Getting Started: the sidebar and its Start card. No key by default.
        .init("help.gettingStarted", "Getting Started", group: "Overterm"),
        // Help ▸ Reset Tips: every tip once more, asked first. No key by default.
        .init("help.resetTips", "Reset Tips", group: "Overterm"),
        // Help ▸ Check Setup…: the Setup page, only when asked. No key by default.
        .init("help.setup", "Check Setup", group: "Overterm"),
        // TERM-N7: Overterm ▸ Secure Keyboard Entry. No key by default.
        .init("app.secureKeyboardEntry", "Secure Keyboard Entry", group: "Overterm"),
        .init("app.hide", "Hide Overterm", group: "Overterm", key: "cmd+h"),
        .init("app.hideOthers", "Hide Others", group: "Overterm", key: "alt+cmd+h"),
        // Waits for the agents' turns, then quits (QuitWait). No key by default.
        .init("app.quitWhenAgentsFinish", "Quit When Agents Finish", group: "Overterm"),
        .init("app.quit", "Quit Overterm", group: "Overterm", key: "cmd+q", ghostty: "quit"),
        // Tabs
        .init("tabs.new", "New Tab", group: "Tabs", key: "cmd+t", ghostty: "new_tab"),
        .init("tabs.newClaude", "New Claude Tab", group: "Tabs", key: "alt+cmd+c"),
        .init("tabs.newCodex", "New Codex Tab", group: "Tabs", key: "alt+cmd+x"),
        // ⌥⌘O, the changelog's until D-21 (c).
        .init("tabs.newOpencode", "New opencode Tab", group: "Tabs", key: "alt+cmd+o"),
        .init("tabs.newPi", "New pi Tab", group: "Tabs"),
        .init("tabs.newGemini", "New Gemini Tab", group: "Tabs"),
        .init("tasks.new", "New Task…", group: "Tabs", key: "shift+cmd+n"),
        // A tab in a folder picked in Finder's panel. No key by default
        // (onboarding D-10): ⌘O is free, and giving it is the owner's call.
        .init("file.openFolder", "Open Folder…", group: "Tabs"),
        // Saved layouts (TERM-N2): no key by default.
        .init("layouts.save", "Save Tabs as Layout…", group: "Tabs"),
        .init("layouts.open", "Open Layout…", group: "Tabs"),
        // A checkout's working set (FLOW-N5): no key by default.
        .init("workingSet.remember", "Remember This Checkout's Working Set", group: "Tabs"),
        .init("workingSet.restore", "Restore This Checkout's Working Set…", group: "Tabs"),
        // CON-G6: in the menu and ⌘K, bindable; no key by default.
        .init("tabs.pin", "Pin / Unpin Tab", group: "Tabs"),
        // TERM-U4: Suspend Tab and Resume Tab as one command, in the menu
        // and ⌘K, bindable; no key by default.
        .init("tabs.copyLink", "Copy Link to Tab", group: "Tabs"),
        .init("tabs.suspend", "Suspend / Resume Tab", group: "Tabs"),
        // In the menu, the tab's menu and ⌘K, bindable; no key by default.
        .init("tabs.mute", "Mute / Unmute Tab", group: "Tabs"),
        .init("tabs.markUnread", "Mark Tab as Unread", group: "Tabs"),
        .init("tabs.moveToNewWindow", "Move Tab to New Window", group: "Tabs"),
        .init("worktrees.cleanUp", "Clean Up Merged Worktrees…", group: "Tabs"),
        .init("tabs.close", "Close (the pane, or the tab)", group: "Tabs", key: "cmd+w", ghostty: "close_surface"),
        // The last tab closed in the window, its text printed again (TERM-G4).
        .init("tabs.reopenClosed", "Reopen Closed Tab", group: "Tabs", key: "shift+cmd+t"),
        .init("tabs.next", "Show Next Tab", group: "Tabs", key: "shift+cmd+]", ghostty: "next_tab"),
        .init("tabs.previous", "Show Previous Tab", group: "Tabs", key: "shift+cmd+[", ghostty: "previous_tab"),
        // Where you were, across tabs and panes (`TabHistory`): the editor's
        // Go Back is ⌃-, its files' own. ⌃⌘[ and ⌃⌘] are Linux's alone in
        // Ghostty v1.4.0 (below), and nobody else's here.
        .init("tabs.back", "Back to the Last Tab or Pane", group: "Tabs", key: "ctrl+cmd+["),
        .init("tabs.forward", "Forward to the Next Tab or Pane", group: "Tabs", key: "ctrl+cmd+]"),
        // ⌘I is the inbox, as the designs have it; Tab Info moves to ⌃⌘I
        // (⌥⌘I is Ghostty's inspector, which it eats before the menu).
        .init("tabs.info", "Tab Info", group: "Tabs", key: "ctrl+cmd+i"),
        .init("inbox.show", "Inbox", group: "Tabs", key: "cmd+i"),
        .init("tabs.nextAttention", "Next Failure or Tab That Needs You", group: "Tabs", key: "alt+cmd+down"),
        .init("tabs.peek", "Tab Peek", group: "Tabs", key: "shift+cmd+e"),
        .init("agents.overview", "Agent Overview", group: "Tabs", key: "shift+cmd+a"),
        // ⇧⌃⌘P since D-21 (c) gave ⌃⌘P to Docker's switcher, as Kubernetes',
        // Activity's and Terraform's are ⌃⌘J, ⌃⌘A and ⌃⌘E.
        .init("view.presentation", "Presentation Mode", group: "Window", key: "shift+ctrl+cmd+p"),
        // The columns, left to right, and the next and previous open one
        // (A11Y-U3, D-21): ⌃⌥⌘ and F6 are none of Ghostty v1.4.0's defaults.
        .init("columns.sidebar", "Focus the Sidebar", group: "Window", key: "ctrl+alt+cmd+1"),
        // No key by default (D-21): with Files showing, Focus the Sidebar's ⌃⌥⌘1 goes there.
        .init("files.focus", "Focus the File Tree", group: "Window"),
        .init("columns.terminal", "Focus the Terminal", group: "Window", key: "ctrl+alt+cmd+2"),
        .init("columns.editor", "Focus the Editor", group: "Window", key: "ctrl+alt+cmd+3"),
        .init("columns.right", "Focus the Right Pane", group: "Window", key: "ctrl+alt+cmd+4"),
        .init("columns.inbox", "Focus the Inbox", group: "Window", key: "ctrl+alt+cmd+5"),
        .init("columns.next", "Next Column", group: "Window", key: "f6"),
        .init("columns.previous", "Previous Column", group: "Window", key: "shift+f6"),
        // Groups. The designs asked for ⇧⌘G and ⌥⌘I; Ghostty binds both
        // (navigate_search, inspector) and eats them before the menu, so
        // these went to ⌃⌘ — which isn't free. Ghostty v1.4.0's macOS ⌃⌘
        // defaults are the arrows (resize_split), = (equalize_splits) and
        // F (toggle_fullscreen), and ⌃⇧⌘J; its ⌃⌘[ and ⌃⌘] are Linux's only
        // (src/config/Config.zig), so Back and Forward have them. ⌃⌘F is taken over from Ghostty's
        // fullscreen for Focus on This Group: a menu command with no Ghostty
        // action, so `ghosttyLines` writes ⌃⌘F's unbind. ⌃⌘= stays Ghostty's
        // action (`splits.equalize`, equalize_splits on its own key), and
        // the arrows stay Ghostty's resize_split. A new ⌃⌘ shortcut takes
        // none of those without saying so here.
        .init("groups.new", "Group Selected Tabs", group: "Groups", key: "ctrl+cmd+n"),
        .init("groups.switcher", "Group Switcher", group: "Groups", key: "ctrl+cmd+g"),
        .init("groups.focus", "Focus on This Group", group: "Groups", key: "ctrl+cmd+f"),
        .init("groups.stash", "Stash Group", group: "Groups", key: "ctrl+cmd+s"),
        .init("groups.broadcast", "Broadcast Input to Group…", group: "Groups", key: "ctrl+cmd+b"),
        .init("groups.moveToNewWindow", "Move Group to New Window", group: "Groups"),
        // ⌃⌘1…9, not the ⌃1…9 the designs drew: ⌃2 and ⌃6 are real control
        // characters a terminal has to pass through.
        .init("groups.goto1", "Go to Group 1", group: "Groups", key: "ctrl+cmd+1"),
        .init("groups.goto2", "Go to Group 2", group: "Groups", key: "ctrl+cmd+2"),
        .init("groups.goto3", "Go to Group 3", group: "Groups", key: "ctrl+cmd+3"),
        .init("groups.goto4", "Go to Group 4", group: "Groups", key: "ctrl+cmd+4"),
        .init("groups.goto5", "Go to Group 5", group: "Groups", key: "ctrl+cmd+5"),
        .init("groups.goto6", "Go to Group 6", group: "Groups", key: "ctrl+cmd+6"),
        .init("groups.goto7", "Go to Group 7", group: "Groups", key: "ctrl+cmd+7"),
        .init("groups.goto8", "Go to Group 8", group: "Groups", key: "ctrl+cmd+8"),
        .init("groups.goto9", "Go to Group 9", group: "Groups", key: "ctrl+cmd+9"),
        // Panes
        .init("splits.right", "Split Right", group: "Panes", key: "cmd+d", ghostty: "new_split:right"),
        .init("splits.down", "Split Down", group: "Panes", key: "shift+cmd+d", ghostty: "new_split:down"),
        .init("splits.bestFit", "Split Best Fit", group: "Panes"),
        .init("splits.next", "Next Pane", group: "Panes", key: "cmd+]", ghostty: "goto_split:next"),
        .init("splits.previous", "Previous Pane", group: "Panes", key: "cmd+[", ghostty: "goto_split:previous"),
        .init("splits.zoom", "Zoom Pane", group: "Panes", key: "shift+cmd+enter", ghostty: "toggle_split_zoom"),
        .init("splits.equalize", "Equalize Panes", group: "Panes", key: "ctrl+cmd+=", ghostty: "equalize_splits"),
        // A split's layout changed after it is made (TERM-G7): no default keys.
        .init("splits.swap", "Swap with Next Pane", group: "Panes"),
        .init("splits.rotate", "Rotate Split", group: "Panes"),
        .init("splits.moveToNewTab", "Move Pane to New Tab", group: "Panes"),
        .init("splits.rename", "Rename Pane", group: "Panes"),
        .init("splits.lockInput", "Lock Pane Input", group: "Panes"),
        // ACT-U9: the focused pane's server, or a choice of them; no key by default.
        .init("splits.openPort", "Open This Pane's Server", group: "Panes"),
        // Mirror Keys (TERM-N8): on and off with one key. ⌃⌘M is none of
        // Ghostty v1.4.0's macOS defaults (the Groups note above).
        .init("splits.mirrorKeys", "Mirror Keys", group: "Panes", key: "ctrl+cmd+m"),
        .init("splits.left", "Pane to the Left", group: "Panes", ghostty: "goto_split:left", menu: false),
        .init("splits.rightPane", "Pane to the Right", group: "Panes", ghostty: "goto_split:right", menu: false),
        .init("splits.up", "Pane Above", group: "Panes", ghostty: "goto_split:up", menu: false),
        .init("splits.below", "Pane Below", group: "Panes", ghostty: "goto_split:down", menu: false),
        // Panels
        // ⌘K as the designs have it. Ghostty binds it to clear_screen and
        // takes it before the menu, so `terminal.clear` moves to ⇧⌘K and
        // `ghosttyLines` then writes the unbind for it.
        .init("palette.show", "Command Palette", group: "Panels", key: "cmd+k"),
        .init("sidebar.toggle", "Toggle Sidebar", group: "Panels", key: "cmd+b"),
        .init("overgit.show", "Overgit", group: "Panels", key: "alt+cmd+g"),
        // Git (GIT-U2): ⌃⌥⌘ and a letter, which neither Ghostty nor the
        // shell binds (D-21) — so they work from the terminal too.
        .init("git.fetch", "Fetch", group: "Git", key: "ctrl+alt+cmd+f"),
        .init("git.pull", "Pull", group: "Git", key: "ctrl+alt+cmd+p"),
        .init("git.pullRebase", "Pull with Rebase", group: "Git", key: "shift+ctrl+alt+cmd+p"),
        .init("git.push", "Push", group: "Git", key: "ctrl+alt+cmd+u"),
        .init("git.commit", "Commit…", group: "Git", key: "ctrl+alt+cmd+c"),
        .init("git.stash", "Stash Changes…", group: "Git", key: "ctrl+alt+cmd+s"),
        .init("git.newBranch", "New Branch…", group: "Git", key: "ctrl+alt+cmd+b"),
        .init("git.checkOut", "Check Out Branch…", group: "Git"),
        // The pull request inbox (issue-tracker#62): ⌃⌥⌘ and a letter, as
        // Git's (D-21) — neither Ghostty v1.4.0 nor the shell binds ⌃⌥⌘I.
        .init("pullRequests.inbox", "Pull Requests (Every Repository)", group: "Git", key: "ctrl+alt+cmd+i"),
        .init("api.show", "API Client", group: "Panels", key: "alt+cmd+r"),
        .init("notes.show", "Notes", group: "Panels", key: "alt+cmd+n"),
        .init("database.show", "Database", group: "Panels", key: "alt+cmd+b"),
        // No key by default: in the menu and ⌘K, for the person to bind.
        .init("database.goToTable", "Go to Table…", group: "Panels"),
        // No key by default (DISC-U8): in the menu, ⌘K and the shortcuts
        // page, for the person to bind.
        .init("files.show", "Files", group: "Panels"),
        .init("sessions.show", "Sessions", group: "Panels"),
        .init("snippets.show", "Snippets", group: "Panels"),
        .init("tabs.list", "Tab List", group: "Panels"),
        .init("simulator.toggle", "Simulator", group: "Panels"),
        // CON-G6: the rail's Docker and Kubernetes panels, and the pull
        // request in the right slot. No key by default.
        .init("docker.panel", "Docker Panel", group: "Panels"),
        .init("kubernetes.panel", "Kubernetes Panel", group: "Panels"),
        .init("pullRequest.show", "Pull Request", group: "Panels"),
        .init("docker.page", "Docker", group: "Panels", key: "alt+cmd+p"),
        .init("docker.switch", "Docker Switcher", group: "Panels", key: "ctrl+cmd+p"),
        .init("docker.composeUp", "Compose Up (the checkout's stack)", group: "Panels"),
        .init("docker.composeDown", "Compose Down… (the checkout's stack)", group: "Panels"),
        .init("docker.composeRestart", "Compose Restart (the checkout's stack)", group: "Panels"),
        .init("docker.composeWatch", "Compose Watch (the checkout's stack)", group: "Panels"),
        .init("kubernetes.page", "Kubernetes", group: "Panels", key: "alt+cmd+j"),
        // Not ⇧⌥⌘J, as Docker's old ⇧⌥⌘P would have had it: Ghostty v1.4.0 binds
        // that (write_screen_file:open), and ⌘J, ⇧⌘J and ⌃⇧⌘J. ⌃⌘J is
        // free: its macOS ⌃⌘ defaults are the arrows, = and F.
        .init("kubernetes.switch", "Kubernetes Switcher", group: "Panels", key: "ctrl+cmd+j"),
        // No key by default (the design's Section 7): the user can bind it.
        .init("kubernetes.terminal", "Terminal in Kubernetes Context…", group: "Panels"),
        // No key by default: ⇧⌘E is Tab Peek's.
        // The shown page's list (Docker, Kubernetes, Activity); its id kept
        // from when only Kubernetes had it, so keys bound to it stay.
        .init("kubernetes.exportCSV", "Export List as CSV…", group: "Panels"),
        // ⌥⌘A and ⌃⌘A (docs/design/activity/analysis.md, 6.3): bound by
        // neither KeyCommands nor Ghostty v1.4.0's macOS defaults (⌥⌘ only
        // W, I and the arrows; ⌃⌘ the arrows, = and F).
        .init("activity.page", "Activity", group: "Panels", key: "alt+cmd+a"),
        .init("disk.page", "Disk", group: "Panels", key: "alt+cmd+v"),
        .init("activity.switch", "Activity Switcher", group: "Panels", key: "ctrl+cmd+a"),
        // No key by default (6.3): the user can bind it.
        .init("activity.listening", "Activity: Listening", group: "Panels"),
        .init("activity.freePort", "Free a Port…", group: "Panels"),
        // ⌥⌘E and ⌃⌘E: bound by neither KeyCommands nor Ghostty v1.4.0's
        // defaults (src/config/Config.zig: ⌘E is search_selection, ⇧⌘E Tab Peek's here).
        .init("terraform.show", "Terraform", group: "Panels", key: "alt+cmd+e"),
        .init("terraform.switch", "Terraform Switcher", group: "Panels", key: "ctrl+cmd+e"),
        // No key by default (the design's Section 7): the user can bind it.
        .init("terraform.terminal", "Terminal in Terraform Root…", group: "Panels"),
        // No keys by default either (Section 7): bindable.
        .init("terraform.plan", "Plan Terraform Root", group: "Panels"),
        .init("terraform.copySummary", "Copy Terraform Plan Summary", group: "Panels"),
        // TF-N9: no key by default either; bindable.
        .init("terraform.page", "Terraform: Every Checkout's Roots", group: "Panels"),
        .init("notes.daily", "Today’s Note", group: "Panels", key: "alt+cmd+t"),
        .init("notes.graph", "Graph View", group: "Panels", key: "alt+cmd+k"),
        // NOTE-G8: no key by default (D-21); bindable.
        .init("notes.previousDaily", "Previous Daily Note", group: "Panels"),
        .init("notes.nextDaily", "Next Daily Note", group: "Panels"),
        // NOTE-U5: the notes' commands that were only ⌘K's rows, in the
        // menu and bindable; no key by default (D-21).
        .init("notes.new", "New Note…", group: "Panels"),
        .init("notes.branchNote", "Note for This Branch", group: "Panels"),
        .init("notes.outputToDaily", "Last Command’s Output to Today’s Note", group: "Panels"),
        .init("notes.askAgent", "Ask an Agent About This Note…", group: "Panels"),
        .init("notes.livePreview", "Live Preview", group: "Panels"),
        // NOTE-N4: no key by default; bindable.
        .init("notes.quickNote", "Quick Note…", group: "Panels"),
        // NOTE-N8: no key by default; bindable.
        .init("notes.revertLastChange", "Undo Overterm’s Last Note Change…", group: "Panels"),
        .init("notes.gitHistory", "This Note’s Git History", group: "Panels"),
        // NOTE-N7: no keys by default; bindable.
        .init("notes.reviewNote", "Review Note for This Pull Request", group: "Panels"),
        .init("notes.postReviewNote", "Post Review Note as a Comment…", group: "Panels"),
        // NOTE-N9: no key by default; bindable.
        .init("notes.drawCompose", "Draw This Compose Stack", group: "Panels"),
        .init("notes.drawPlan", "Draw This Terraform Plan", group: "Panels"),
        .init("notes.drawKubeTree", "Draw This Kubernetes Tree", group: "Panels"),
        // NOTE-G12: a drawing as a picture; no key by default (D-21), bindable.
        .init("notes.copyDrawingPNG", "Copy Drawing as PNG", group: "Panels"),
        .init("notes.copyDrawingSVG", "Copy Drawing as SVG", group: "Panels"),
        .init("notes.exportDrawing", "Export Drawing…", group: "Panels"),
        // NOTE-G13: no key by default (⌘P is Go to File); bindable.
        .init("notes.print", "Print Note…", group: "Panels"),
        .init("notes.exportPDF", "Export Note as PDF…", group: "Panels"),
        .init("changes.toggle", "Changes", group: "Panels", key: "alt+cmd+d"),
        .init("review.branch", "Review Branch", group: "Panels", key: "shift+cmd+r"),
        // No key by default: it opens a pull request (asked), bindable.
        .init("pullRequest.create", "Create Pull Request…", group: "Panels"),
        // View ▸ Develop (browser analysis, Stage 7): no key by default —
        // Safari's ⌥⌘E (Empty Caches) is Terraform's here; bindable.
        .init("browser.userAgent.default", "User Agent: Default (Automatically Chosen)", group: "Panels"),
        .init("browser.userAgent.safariMac", "User Agent: Safari — macOS", group: "Panels"),
        .init("browser.userAgent.safariIPhone", "User Agent: Safari — iOS — iPhone", group: "Panels"),
        .init("browser.userAgent.safariIPad", "User Agent: Safari — iPadOS — iPad", group: "Panels"),
        .init("browser.userAgent.edgeMac", "User Agent: Microsoft Edge — macOS", group: "Panels"),
        .init("browser.userAgent.edgeWindows", "User Agent: Microsoft Edge — Windows", group: "Panels"),
        .init("browser.userAgent.chromeMac", "User Agent: Google Chrome — macOS", group: "Panels"),
        .init("browser.userAgent.chromeWindows", "User Agent: Google Chrome — Windows", group: "Panels"),
        .init("browser.userAgent.firefoxMac", "User Agent: Firefox — macOS", group: "Panels"),
        .init("browser.userAgent.firefoxWindows", "User Agent: Firefox — Windows", group: "Panels"),
        .init("browser.userAgentOther", "User Agent: Other…", group: "Panels"),
        // Device Mode (#149): no key by default — Safari's ⌥⌘R is the API
        // client's here; bindable.
        .init("browser.deviceMode", "Device Mode", group: "Panels"),
        // Light or dark for the page, and Capture All Sizes (BROW-N4): no key by default; bindable.
        .init("browser.appearance.auto", "Page Appearance: Follow Overterm", group: "Panels"),
        .init("browser.appearance.light", "Page Appearance: Light", group: "Panels"),
        .init("browser.appearance.dark", "Page Appearance: Dark", group: "Panels"),
        .init("browser.captureSizes", "Capture All Sizes for an Agent", group: "Panels"),
        // The element picker (BROW-N2): no key by default; bindable.
        .init("browser.pickElement", "Pick an Element for an Agent", group: "Panels"),
        .init("browser.disableJavaScript", "Disable JavaScript", group: "Panels"),
        .init("browser.disableImages", "Disable Images", group: "Panels"),
        .init("browser.emptyCaches", "Empty Caches…", group: "Panels"),
        .init("browser.saveWebArchive", "Save Page as Web Archive…", group: "Panels"),
        .init("browser.savePDF", "Save Page as PDF…", group: "Panels"),
        .init("browser.print", "Print Page…", group: "Panels"),
        .init("browser.openInSafari", "Open in Safari", group: "Panels"),
        .init("browser.openInTechnologyPreview", "Open in Safari Technology Preview", group: "Panels"),
        .init("browser.openInSimulator", "Open in Simulator", group: "Panels"),
        .init("browser.toggle", "Browser Beside the Terminal", group: "Panels", key: "shift+cmd+b"),
        // Browser Stage 3 (analysis 4.7): the window's Browser Page, ⌥⌘L, and
        // a Private Page, ⇧⌥⌘N — neither bound by KeyCommands nor by Ghostty
        // v1.4.0's macOS defaults (⌥⌘ only W, I and the arrows; ⇧⌥⌘ only W
        // and J). Safari's ⇧⌘N is New Task's here.
        // Browser UX: the same browser full size; ⌥⌘L again — or ⤢ — beside the terminal.
        .init("browser.page", "Browser Full Size", group: "Panels", key: "alt+cmd+l"),
        .init("browser.panel", "Browser Panel", group: "Panels"),
        // Safari's and Chrome's ⌘Y: the Browser panel on its History. None of
        // KeyCommands' nor Ghostty v1.4.0's macOS defaults.
        .init("browser.history", "Browser History", group: "Panels", key: "cmd+y"),
        // Browser Stage 5 (analysis 4.4, 4.7): a page moved between the
        // column and the Browser Page. No key by default; in ⌘K.
        // The page's lock (browser UX): its id kept from Move's.
        .init("browser.movePage", "Lock or Unlock the Page for Agents", group: "Panels"),
        .init("browser.privatePage", "New Private Page", group: "Panels", key: "shift+alt+cmd+n"),
        // BROW-U3: the address field from anywhere, the column opened if it
        // isn't. Browser UX: ⌃⌘L by default — ⌥⌘O, the one proposed, is New
        // opencode Tab's; ⌃⌘L is none of KeyCommands' nor Ghostty v1.4.0's
        // macOS defaults, and sits by ⌘L, the address inside the browser.
        .init("browser.focusAddress", "Focus the Browser's Address", group: "Panels", key: "ctrl+cmd+l"),
        // Web Inspector (docs/design/browser/analysis.md, 4.7): Safari's
        // keys, only while a browser has the keyboard — ⌥⌘I stays Ghostty's
        // inspector in the terminal, ⌥⌘C New Claude Tab and ⇧⌘C Copy Output
        // everywhere else.
        .init("browser.inspector", "Show Web Inspector", group: "Panels", key: "alt+cmd+i", browser: true),
        .init("browser.console", "Show JavaScript Console", group: "Panels", key: "alt+cmd+c", browser: true),
        .init("browser.selectElement", "Start Element Selection", group: "Panels", key: "shift+cmd+c", browser: true),
        // Develop's other inspector rows, Safari's keys as well and only in
        // the browser: ⌥⌘U stays Usage everywhere else; ⇧⌥⌘T is none of
        // KeyCommands' nor Ghostty v1.4.0's macOS defaults.
        .init("browser.pageSource", "Show Page Source", group: "Panels", key: "alt+cmd+u", browser: true),
        .init("browser.timeline", "Start Timeline Recording", group: "Panels", key: "shift+alt+cmd+t", browser: true),
        // Browser UX: ⌘. in the browser stops an agent driving the page (the
        // band's Stop), else the page's load, as Safari's ⌘. does. None of
        // KeyCommands' nor Ghostty v1.4.0's macOS defaults; no menu item.
        .init("browser.stop", "Stop the Agent or the Page's Load", group: "Panels", key: "cmd+.", menu: false, browser: true),
        // Daily driver: Safari's page keys, browser-scoped — while the full
        // size is the strip's selected chip, whatever has the keyboard in
        // the window; beside the terminal, while the browser has it. With a
        // terminal tab selected, ⌘T, ⌘W, ⌘R, ⌘[ … keep their meaning.
        .init("browser.newPage", "New Page", group: "Panels", key: "cmd+t", menu: false, browser: true),
        .init("browser.closePage", "Close Page", group: "Panels", key: "cmd+w", menu: false, browser: true),
        .init("browser.reopenPage", "Reopen Closed Page", group: "Panels", key: "shift+cmd+t", menu: false, browser: true),
        .init("browser.openLocation", "Open Location", group: "Panels", key: "cmd+l", menu: false, browser: true),
        .init("browser.reload", "Reload Page", group: "Panels", key: "cmd+r", menu: false, browser: true),
        .init("browser.reloadFromOrigin", "Reload Page from Origin", group: "Panels", key: "shift+cmd+r", menu: false, browser: true),
        .init("browser.back", "Back", group: "Panels", key: "cmd+[", menu: false, browser: true),
        .init("browser.forward", "Forward", group: "Panels", key: "cmd+]", menu: false, browser: true),
        .init("browser.printKey", "Print the Page", group: "Panels", key: "cmd+p", menu: false, browser: true),
        .init("browser.saveAddress", "Save the Address", group: "Panels", key: "cmd+d", menu: false, browser: true),
        .init("browser.find", "Find in Page", group: "Panels", key: "cmd+f", menu: false, browser: true),
        .init("usage.show", "Usage", group: "Panels", key: "alt+cmd+u"),
        // ⌘F in the terminal: Ghostty's start_search, which only the terminal hears.
        .init("search.terminal", "Search Terminal & Files, in the Terminal", group: "Panels", ghostty: "start_search", menu: false),
        // Editing
        // Undo and Redo are Ghostty's own actions on its own keys, so the
        // terminal keeps what it did with them; the menu items reach the
        // editor (and any text field) through the responder chain.
        .init("edit.undo", "Undo", group: "Editing", key: "cmd+z", ghostty: "undo"),
        .init("edit.redo", "Redo", group: "Editing", key: "shift+cmd+z", ghostty: "redo"),
        .init("edit.cut", "Cut", group: "Editing", key: "cmd+x"),
        .init("edit.copy", "Copy", group: "Editing", key: "cmd+c", ghostty: "copy_to_clipboard"),
        .init("edit.paste", "Paste", group: "Editing", key: "cmd+v", ghostty: "paste_from_clipboard"),
        .init("edit.selectAll", "Select All", group: "Editing", key: "cmd+a", ghostty: "select_all"),
        // No default key: the history's own is system-wide (Settings ▸
        // Clipboard), and the same key here would be answered twice.
        .init("clipboard.history", "Clipboard History", group: "Editing"),
        .init("agents.askSelection", "Ask an Agent About the Selection", group: "Editing", key: "cmd+l"),
        // ERA-N4: no default key — the person binds one if wanted.
        .init("agents.queuePrompt", "Queue a Prompt for This Agent…", group: "Editing"),
        .init("edit.find", "Find in the Editor", group: "Editing", key: "cmd+f"),
        // EDIT-U4: the same search from any focus — the editor's ⌘F is its
        // find bar. Not ⇧⌘F: Ghostty v1.4.0 binds it (end_search, a
        // performable binding that takes it while a terminal search runs),
        // and D-21 gives a new default only a free key. ⌥⌘F is none of
        // KeyCommands' and none of Ghostty's macOS defaults (⌥⌘ only W, I
        // and the arrows).
        .init("search.files", "Search Terminal & Files", group: "Editing", key: "alt+cmd+f"),
        .init("file.save", "Save (the editor)", group: "Editing", key: "cmd+s"),
        // EDIT-G8. ⌥⌘S is free here and among Ghostty's macOS defaults (⌥⌘
        // only W, I and the arrows), VS Code's Save All; Save As… gets no
        // key (D-21: ⇧⌘S is not checked free), bindable.
        .init("file.saveAll", "Save All (the editor)", group: "Editing", key: "alt+cmd+s"),
        .init("file.saveAs", "Save As… (the editor)", group: "Editing"),
        // Terminal
        .init("terminal.clear", "Clear the Screen", group: "Terminal", key: "shift+cmd+k", ghostty: "clear_screen", menu: false),
        .init("terminal.fontBigger", "Bigger Text", group: "Terminal", ghostty: "increase_font_size:1", menu: false),
        .init("terminal.fontSmaller", "Smaller Text", group: "Terminal", ghostty: "decrease_font_size:1", menu: false),
        .init("terminal.fontReset", "Text Size Back", group: "Terminal", ghostty: "reset_font_size", menu: false),
        .init("terminal.promptPrevious", "Previous Prompt", group: "Terminal", key: "cmd+up", ghostty: "jump_to_prompt:-1", menu: false),
        .init("terminal.promptNext", "Next Prompt", group: "Terminal", key: "cmd+down", ghostty: "jump_to_prompt:1", menu: false),
        .init("terminal.copyOutput", "Copy the Last Command's Output", group: "Terminal", key: "shift+cmd+c"),
        .init("terminal.rerun", "Run the Last Command Again", group: "Terminal", key: "cmd+r"),
        .init("terminal.commands", "Commands Run in This Pane…", group: "Terminal", key: "shift+cmd+h"),
        // ⇧⌘X: none of KeyCommands' nor Ghostty v1.4.0's macOS defaults, and
        // with ⌘ in it no shell, vim or agent ever gets it (D-21).
        .init("terminal.copyMode", "Copy Mode", group: "Terminal", key: "shift+cmd+x"),
        // TERM-N5: the pane's whole output, read only in the editor or to a file. No keys by default.
        .init("terminal.openOutput", "Open Output in Editor", group: "Terminal"),
        .init("terminal.saveOutput", "Save Output As…", group: "Terminal"),
        .init("terminal.scrollTop", "Scroll to the Top", group: "Terminal", ghostty: "scroll_to_top", menu: false),
        .init("terminal.scrollBottom", "Scroll to the Bottom", group: "Terminal", ghostty: "scroll_to_bottom", menu: false),
        // Window
        // TERM-G3: ⌘N, Ghostty's new_window too (`GhosttyRuntime` asks the app).
        .init("window.new", "New Window", group: "Window", key: "cmd+n", ghostty: "new_window"),
        .init("window.close", "Close Window", group: "Window", key: "shift+cmd+w", ghostty: "close_window"),
        .init("window.minimize", "Minimize", group: "Window", key: "cmd+m"),
        // Editor — Zed's keys (its VS Code keymap), only while editing.
        // ⌘P, D-21's: Presentation Mode moved to ⇧⌃⌘P for it.
        .init("editor.goToFile", "Go to File…", group: "Editor", key: "cmd+p", editor: true),
        .init("editor.goToLine", "Go to Line…", group: "Editor", key: "ctrl+g", editor: true),
        .init("editor.goToSymbol", "Go to Symbol in File…", group: "Editor", key: "shift+cmd+o", editor: true),
        .init("editor.goToDefinition", "Go to Definition", group: "Editor", key: "f12", editor: true),
        .init("editor.findReferences", "Find All References", group: "Editor", key: "shift+f12", editor: true),
        .init("editor.goBack", "Go Back", group: "Editor", key: "ctrl+-", editor: true),
        .init("editor.goForward", "Go Forward", group: "Editor", key: "ctrl+shift+-", editor: true),
        .init("editor.nextProblem", "Next Problem", group: "Editor", key: "f8", editor: true),
        .init("editor.previousProblem", "Previous Problem", group: "Editor", key: "shift+f8", editor: true),
        // EDIT-N9: every open file's problems in one list — ⇧⌘M, Zed's and VS Code's.
        .init("editor.problems", "Problems in Open Files", group: "Editor", key: "shift+cmd+m", editor: true),
        .init("editor.fixProblems", "Ask an Agent to Fix Problems…", group: "Editor", editor: true),
        // GIT-N5: a merge's conflicts in the file; accepting has no key by default (bindable).
        .init("editor.nextConflict", "Next Conflict", group: "Editor", key: "alt+f8", editor: true),
        .init("editor.previousConflict", "Previous Conflict", group: "Editor", key: "shift+alt+f8", editor: true),
        .init("editor.acceptOurs", "Accept Ours", group: "Editor", editor: true),
        .init("editor.acceptTheirs", "Accept Theirs", group: "Editor", editor: true),
        .init("editor.acceptBoth", "Accept Both", group: "Editor", editor: true),
        .init("editor.markResolved", "Mark Resolved", group: "Editor", editor: true),
        .init("editor.conflictPanes", "Toggle Three-Pane Conflict View", group: "Editor", editor: true),
        .init("editor.showHover", "Show Hover", group: "Editor", key: "alt+f1", editor: true),
        .init("editor.complete", "Show Completions", group: "Editor", key: "ctrl+space", editor: true),
        // EDIT-G4: they come up as a call is typed; no default key (D-21), bindable.
        .init("editor.parameterHints", "Show Parameter Hints", group: "Editor", editor: true),
        .init("editor.format", "Format Document", group: "Editor", key: "shift+alt+f", editor: true),
        .init("editor.toggleComment", "Toggle Line Comment", group: "Editor", key: "cmd+/", editor: true),
        .init("editor.moveLineUp", "Move Line Up", group: "Editor", key: "alt+up", editor: true),
        .init("editor.moveLineDown", "Move Line Down", group: "Editor", key: "alt+down", editor: true),
        .init("editor.duplicateLineUp", "Duplicate Line Up", group: "Editor", key: "shift+alt+up", editor: true),
        .init("editor.duplicateLineDown", "Duplicate Line Down", group: "Editor", key: "shift+alt+down", editor: true),
        .init("editor.deleteLine", "Delete Line", group: "Editor", key: "shift+cmd+k", editor: true),
        .init("editor.insertLineBelow", "Insert Line Below", group: "Editor", key: "cmd+enter", editor: true),
        .init("editor.insertLineAbove", "Insert Line Above", group: "Editor", key: "shift+cmd+enter", editor: true),
        .init("editor.selectNext", "Add Next Match to Selection", group: "Editor", key: "cmd+d", editor: true),
        .init("editor.selectAll", "Select All Matches", group: "Editor", key: "shift+cmd+l", editor: true),
        .init("editor.joinLines", "Join Lines", group: "Editor", key: "ctrl+j", editor: true),
        .init("editor.indent", "Indent", group: "Editor", key: "cmd+]", editor: true),
        .init("editor.outdent", "Outdent", group: "Editor", key: "cmd+[", editor: true),
        .init("editor.toggleSoftWrap", "Toggle Soft Wrap", group: "Editor", key: "alt+z", editor: true),
        // EDIT-N10: Zed's and VS Code's ⌥⌘[ and ⌥⌘]; the rest are chords
        // there (⌘K ⌘0…), so no default key here — bindable.
        .init("editor.fold", "Fold", group: "Editor", key: "alt+cmd+[", editor: true),
        .init("editor.unfold", "Unfold", group: "Editor", key: "alt+cmd+]", editor: true),
        .init("editor.foldAll", "Fold All", group: "Editor", editor: true),
        .init("editor.unfoldAll", "Unfold All", group: "Editor", editor: true),
        .init("editor.foldLevel1", "Fold Level 1", group: "Editor", editor: true),
        .init("editor.foldLevel2", "Fold Level 2", group: "Editor", editor: true),
        .init("editor.foldLevel3", "Fold Level 3", group: "Editor", editor: true),
        .init("editor.toggleZoom", "Zoom Editor", group: "Editor", key: "shift+escape", editor: true),
        .init("editor.markdownPreview", "Toggle Markdown Preview", group: "Editor", key: "shift+cmd+v", editor: true),
        // NOTE-G3: Markdown's writing aids, the editor's alone. No key by
        // default (D-21): ⌘B is Toggle Sidebar; bound, an editor key takes
        // it only while the editor has the keyboard.
        .init("editor.markdownBold", "Bold (Markdown)", group: "Editor", editor: true),
        .init("editor.markdownItalic", "Italic (Markdown)", group: "Editor", editor: true),
        .init("editor.markdownToggleTask", "Toggle Task (Markdown)", group: "Editor", editor: true),
        // No default keys: bindable in Settings ▸ Keyboard Shortcuts.
        .init("editor.inlineDiff", "Toggle Inline Diff", group: "Editor", editor: true),
        .init("editor.nextChange", "Next Change", group: "Editor", editor: true),
        .init("editor.previousChange", "Previous Change", group: "Editor", editor: true),
        .init("editor.revertHunk", "Revert Hunk", group: "Editor", editor: true),
        // NOTE-N6: code and notes, both ways; no default keys, bindable.
        .init("editor.copyNoteLink", "Copy Link for Notes", group: "Editor", editor: true),
        .init("editor.notesMentioning", "Notes Mentioning This File", group: "Editor", editor: true),
        // No default key (analysis 7: bindable); ⌥⌘E and ⌃⌘E are the panel's and the switcher's.
        .init("terraform.validate", "Validate Terraform", group: "Editor", editor: true),
        // A SQL console's (DB-U1): no default keys, bindable.
        .init("database.runAll", "Run All Statements", group: "Editor", editor: true),
        .init("database.nextResult", "Next Result Tab", group: "Editor", editor: true),
        .init("database.previousResult", "Previous Result Tab", group: "Editor", editor: true),
        .init("database.focusResults", "Focus Results", group: "Editor", editor: true),
        .init("database.filterRows", "Filter Result's Rows", group: "Editor", editor: true),
        .init("database.columns", "Result's Columns", group: "Editor", editor: true),
        .init("database.record", "Show or Hide Row as a Record", group: "Editor", editor: true),
        .init("database.goToError", "Go to the Statement's Error", group: "Editor", editor: true),
        .init("editor.closeFile", "Close File", group: "Editor", key: "cmd+w", editor: true),
        .init("editor.nextFile", "Next File", group: "Editor", key: "alt+cmd+right", editor: true),
        .init("editor.previousFile", "Previous File", group: "Editor", key: "alt+cmd+left", editor: true),
        // EDIT-N3: the open files in the order last used, held as ⌃Tab is
        // elsewhere — ⌃Tab is Ghostty's next_tab (the terminal tabs') and
        // AppKit's way out of a text view; ⌃` is neither's.
        .init("editor.recentFile", "Recent File (Last Used Order)", group: "Editor", key: "ctrl+`", editor: true),
    ]

    package static let byID: [String: KeyCommand] = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })
    package static let groups = ["Overterm", "Tabs", "Groups", "Panes", "Panels", "Git", "Editing", "Terminal", "Window", "Editor"]
}

/// keybindings.json, VS Code's way: a list of { "key", "command" }, each
/// adding a binding; "-command" removes the default one with that key. One
/// key per command — a menu item holds one — so the last entry wins.
@MainActor
package final class Keybindings: ObservableObject {
    package static let shared = Keybindings(
        url: AppEnvironment.supportDirectory.appendingPathComponent("keybindings.json"),
        ghosttyDefault: { GhosttyRuntime.shared.defaultTrigger(for: $0).flatMap(KeyCombo.init(trigger:)) })

    package struct Entry: Equatable {
        package let key: String
        package let command: String

        package init(key: String, command: String) {
            self.key = key
            self.command = command
        }
    }

    package let url: URL
    @Published package private(set) var entries: [Entry] = []
    @Published package private(set) var problems: [String] = []
    package let changes = PassthroughSubject<Void, Never>()

    /// Ghostty's own binding for an action, without Settings' overrides.
    private let ghosttyDefault: (String) -> KeyCombo?
    private var knownText: String?
    private var watcher: DirectoryWatcher?
    private var parses = true
    /// The menus' own keys no command has (⌘Q, ⌘C), by `menuSignature`.
    package private(set) var fixedMenuKeys: [String: String] = [:]

    package init(url: URL, ghosttyDefault: @escaping (String) -> KeyCombo?, watch: Bool = true) {
        self.url = url
        self.ghosttyDefault = ghosttyDefault
        load()
        if watch {
            watcher = DirectoryWatcher(root: url.deletingLastPathComponent(), latency: 0.2) { [weak self] _ in self?.reloadIfChanged() }
        }
    }

    // MARK: Reading

    package func defaultKey(_ command: KeyCommand) -> KeyCombo? {
        if let text = command.defaultKey { return KeyCombo(text) }
        guard let action = command.ghostty else { return nil }
        return ghosttyDefault(action) ?? Self.performableDefaults[action].flatMap(KeyCombo.init)
    }

    /// Ghostty's defaults for the actions it binds as "performable", which
    /// `ghostty_config_trigger` doesn't report (v1.3.1, src/config/Config.zig).
    /// Not knowing ⌘F was the terminal's search, the menu's Find… had Ghostty
    /// let go of it — and ⌘F did nothing in the terminal.
    package static let performableDefaults: [String: String] = [
        "start_search": "cmd+f", "search_selection": "cmd+e", "end_search": "shift+cmd+f",
    ]

    /// The key that does it now: the file's last word on it, else the default.
    package func key(for command: KeyCommand) -> KeyCombo? { key(for: command, in: entries) }

    /// The key `entries` would give it.
    private func key(for command: KeyCommand, in entries: [Entry]) -> KeyCombo? {
        var key = defaultKey(command)
        // A two-step key is beside the single one, never instead of it.
        for entry in entries where KeySequence(entry.key) == nil {
            if entry.command == command.id {
                key = KeyCombo(entry.key)
            } else if entry.command == "-" + command.id, KeyCombo(entry.key) == key {
                key = nil
            }
        }
        return key
    }

    package func isChanged(_ command: KeyCommand) -> Bool { key(for: command) != defaultKey(command) }

    /// Other commands on the same key. Two defaults sharing one is by
    /// design (⌘F: the editor's find, the terminal's search) — only a key
    /// someone chose is a clash.
    package func conflicts(for command: KeyCommand) -> [KeyCommand] {
        guard let key = key(for: command) else { return [] }
        return KeyCommands.all.filter { other in
            other.id != command.id && other.sharesScope(with: command) && self.key(for: other) == key
                && (isChanged(command) || isChanged(other))
        }
    }

    package var fileText: String { (try? String(contentsOf: url, encoding: .utf8)) ?? Self.text(of: []) }

    // MARK: Writing

    /// The commands on `key` now besides `command`, in its scope (the
    /// editor's keys are their own): who a key being recorded is taken
    /// from (SET-U8).
    package func holders(of key: KeyCombo, besides command: KeyCommand) -> [KeyCommand] {
        KeyCommands.all.filter { $0.id != command.id && $0.sharesScope(with: command) && self.key(for: $0) == key }
    }

    /// Binds `key` to `command`; nil leaves it without one.
    package func set(_ command: KeyCommand, to key: KeyCombo?) {
        guard parses else { return }
        save(text: Self.text(of: binding(command, to: key, in: entries)))
    }

    /// Binds `key` to `command` and takes it from `others`, in one write:
    /// each of them keeps its other key — its default, when the key taken
    /// was one it was given — and only loses this one (Reassign, SET-U8).
    package func reassign(_ command: KeyCommand, to key: KeyCombo, from others: [KeyCommand]) {
        guard parses else { return }
        var kept = binding(command, to: key, in: entries)
        for other in others where other.id != command.id {
            kept.removeAll { $0.command == other.id && KeyCombo($0.key) == key }
            if self.key(for: other, in: kept) == key { kept.append(Entry(key: key.text, command: "-" + other.id)) }
        }
        save(text: Self.text(of: kept))
    }

    /// `entries` with `command` on `key` (nil: none), as few lines as say it.
    private func binding(_ command: KeyCommand, to key: KeyCombo?, in entries: [Entry]) -> [Entry] {
        var kept = entries.filter { ($0.command != command.id && $0.command != "-" + command.id) || KeySequence($0.key) != nil }
        let fallback = defaultKey(command)
        if key != fallback {
            if let key {
                kept.append(Entry(key: key.text, command: command.id))
            } else if let fallback {
                kept.append(Entry(key: fallback.text, command: "-" + command.id))
            }
        }
        return kept
    }

    package func reset(_ command: KeyCommand) {
        guard parses else { return }
        save(text: Self.text(of: entries.filter { $0.command != command.id && $0.command != "-" + command.id }))
    }

    package func resetAll() { save(text: Self.text(of: [])) }

    /// The JSON view's Save. False when the file couldn't be written:
    /// nothing applied.
    @discardableResult
    package func save(text: String) -> Bool {
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        do {
            try text.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            return false
        }
        knownText = text
        apply(text)
        return true
    }

    package static func text(of entries: [Entry]) -> String {
        let header = """
            // Overterm keybindings (Settings ▸ Keyboard Shortcuts writes this file; editing it by hand works too).
            // { "key": "cmd+shift+d", "command": "splits.down" } binds a key; "-splits.down" removes that key from it.
            // Two keys, one after the other: { "key": "cmd+j d", "command": "splits.down" }.
            """
        guard !entries.isEmpty else { return header + "\n[\n]\n" }
        let lines = entries.map { "  { \"key\": \(SettingValue.string($0.key).json), \"command\": \(SettingValue.string($0.command).json) }" }
        return header + "\n[\n" + lines.joined(separator: ",\n") + "\n]\n"
    }

    private func load() {
        let text = try? String(contentsOf: url, encoding: .utf8)
        knownText = text
        apply(text ?? "")
    }

    private func reloadIfChanged() {
        let text = try? String(contentsOf: url, encoding: .utf8)
        guard text != knownText else { return }
        knownText = text
        apply(text ?? "")
    }

    private func apply(_ text: String) {
        let list: [Any]
        do {
            list = try SettingsJSON.array(from: text)
        } catch {
            parses = false
            problems = ["keybindings.json doesn't parse, so the shortcuts stay as they were until it does: \(error.message)"]
            return
        }
        parses = true
        var parsed: [Entry] = []
        var found: [String] = []
        for (index, item) in list.enumerated() {
            guard let object = item as? [String: Any], let key = object["key"] as? String, let command = object["command"] as? String else {
                found.append("Entry \(index + 1) needs a \"key\" and a \"command\".")
                continue
            }
            guard KeyCombo(key) != nil || KeySequence(key) != nil else {
                found.append("\"\(key)\" isn't a key Overterm can bind (entry \(index + 1)).")
                continue
            }
            let id = command.hasPrefix("-") ? String(command.dropFirst()) : command
            guard KeyCommands.byID[id] != nil else {
                found.append("\"\(command)\" isn't a command Overterm knows (entry \(index + 1)).")
                continue
            }
            parsed.append(Entry(key: key, command: command))
        }
        problems = found
        guard parsed != entries else { return }
        entries = parsed
        changes.send()
    }

    // MARK: Applying

    /// Ghostty lines for what differs from the defaults. A menu command's
    /// key is the menu's: Ghostty lets go of its old key and of the new one
    /// (else it would take the key first, in the terminal). A terminal
    /// command is Ghostty's: the old key is let go, the new one bound.
    /// Every unbind comes before every bind: Ghostty applies its lines in
    /// order, and a key reassigned from a command later in the list
    /// (⌘↑ from Previous Prompt to Clear the Screen) was bound, then let go.
    package var ghosttyLines: [String] {
        // Keys a terminal command of ours deliberately holds. ⌘F is the
        // editor's find *and* the terminal's search, by design — unbinding
        // it for the menu would take the terminal's search away.
        let terminalKeys = Set(
            KeyCommands.all.filter { !$0.menu && $0.ghostty != nil }.compactMap { key(for: $0)?.ghostty })
        var lines: [String] = []
        var binds: [String] = []
        // A browser-scoped key is neither the menu's nor Ghostty's.
        for command in KeyCommands.all where !command.browser {
            let new = key(for: command)
            // Ghostty lets go of its own key for an action we have moved.
            // Asked of Ghostty directly rather than through `isChanged`:
            // `defaultKey` prefers the key written in `KeyCommands`, so a
            // command Overterm always wanted elsewhere never looked
            // changed, and the unbind was never written (⌘K).
            if let action = command.ghostty, let mine = ghosttyDefault(action), mine != new {
                lines.append("keybind = \(mine.ghostty)=unbind")
            }
            guard let new else { continue }
            if command.menu {
                // Ghostty answers a key in performKeyEquivalent, before the
                // menu sees it, so a key it holds is a menu item that
                // silently does nothing. Only where it would actually hold
                // one: a menu command that *is* a Ghostty action on
                // Ghostty's own key already does the same thing either way.
                if command.ghostty == nil || isChanged(command), !terminalKeys.contains(new.ghostty) {
                    lines.append("keybind = \(new.ghostty)=unbind")
                }
            } else if let action = command.ghostty, isChanged(command) || ghosttyDefault(action) != new {
                binds.append("keybind = \(new.ghostty)=\(action)")
            }
        }
        return lines + binds
    }

    /// Puts each command's key on its menu item (found by identifier).
    package func apply(to menu: NSMenu?) {
        guard let menu else { return }
        for item in menu.items {
            apply(to: item.submenu)
            guard let id = item.identifier?.rawValue, let command = KeyCommands.byID[id] else {
                if !item.keyEquivalent.isEmpty {
                    fixedMenuKeys[KeyCombo.menuSignature(key: item.keyEquivalent, modifiers: item.keyEquivalentModifierMask)] = item.title
                }
                continue
            }
            if let key = command.menuKey(key(for: command)) {
                let (equivalent, modifiers) = key.menuKey
                item.keyEquivalent = equivalent
                item.keyEquivalentModifierMask = modifiers
            } else {
                item.keyEquivalent = ""
                item.keyEquivalentModifierMask = []
            }
        }
    }
}
