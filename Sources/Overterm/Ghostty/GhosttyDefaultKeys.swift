/// Ghostty's macOS default keybinds and what Overterm does with each
/// (TERM-U9).
///
/// A Ghostty binding is taken in `performKeyEquivalent`, before the menu
/// sees the key, and an action the app then leaves unhandled does nothing
/// at all: ⌘N was swallowed that way. Every default the app is asked to
/// carry out is listed here with its answer, so a new one (a Ghostty
/// upgrade) is a decision rather than a dead key. Bindings libghostty
/// carries out itself (copy, paste, font size, scrolling, select all…) and
/// "performable" ones (which go on to the terminal when nothing handles
/// them) are not the app's, and are left out.
///
/// Checked against Ghostty v1.4.0's `src/config/Config.zig`
/// (`Keybinds.init`, macOS). Bump this list with Ghostty (CLAUDE.md).
package enum GhosttyDefaultKeys {
    package static let ghosttyVersion = "1.4.0"

    /// What Overterm does when a default binding reaches it.
    package enum Answer: Equatable {
        /// Carried out by `GhosttyRuntime.perform` (tabs, splits, palette…).
        case handled
        /// Unbound in the config Overterm writes, so the key goes to the
        /// menu command named (`Keybindings.ghosttyLines`).
        case unbound(menuCommand: String)
        /// Not something Overterm has: the pane's header says so rather
        /// than the key doing nothing.
        case unavailable
    }

    package struct Binding: Equatable {
        /// Ghostty's trigger, as `keybind =` spells it.
        package let key: String
        /// The action's name, without its parameter.
        package let action: String
        package let answer: Answer
    }

    package static let macOS: [Binding] = [
        .init(key: "super+shift+comma", action: "reload_config", answer: .handled),
        .init(key: "super+comma", action: "open_config", answer: .handled),
        .init(key: "ctrl+shift+tab", action: "previous_tab", answer: .handled),
        .init(key: "ctrl+tab", action: "next_tab", answer: .handled),
        .init(key: "super+digit_1…8", action: "goto_tab", answer: .handled),
        .init(key: "super+9", action: "last_tab", answer: .handled),
        .init(key: "super+enter", action: "toggle_fullscreen", answer: .handled),
        // ⌃⌘F is Focus on This Group (Keybindings' Groups note).
        .init(key: "ctrl+super+f", action: "toggle_fullscreen", answer: .unbound(menuCommand: "groups.focus")),
        .init(key: "super+shift+enter", action: "toggle_split_zoom", answer: .handled),
        .init(key: "super+shift+p", action: "toggle_command_palette", answer: .handled),
        .init(key: "super+q", action: "quit", answer: .handled),
        // ⌘N: a second window is decision D-10, still open.
        .init(key: "super+n", action: "new_window", answer: .unavailable),
        .init(key: "super+w", action: "close_surface", answer: .handled),
        .init(key: "super+alt+w", action: "close_tab", answer: .handled),
        .init(key: "super+shift+w", action: "close_window", answer: .handled),
        .init(key: "super+shift+alt+w", action: "close_all_windows", answer: .handled),
        .init(key: "super+t", action: "new_tab", answer: .handled),
        .init(key: "super+shift+[", action: "previous_tab", answer: .handled),
        .init(key: "super+shift+]", action: "next_tab", answer: .handled),
        .init(key: "super+d", action: "new_split", answer: .handled),
        .init(key: "super+shift+d", action: "new_split", answer: .handled),
        .init(key: "super+[", action: "goto_split", answer: .handled),
        .init(key: "super+]", action: "goto_split", answer: .handled),
        .init(key: "super+alt+arrows", action: "goto_split", answer: .handled),
        .init(key: "super+ctrl+arrows", action: "resize_split", answer: .handled),
        .init(key: "super+ctrl+=", action: "equalize_splits", answer: .handled),
        // ⌥⌘I: Ghostty's terminal inspector, which Overterm doesn't embed.
        .init(key: "super+alt+i", action: "inspector", answer: .unavailable),
    ]

    /// The header's words for an action Overterm doesn't have, by action;
    /// New Tab's key as it is bound now.
    @MainActor
    package static func unavailable(_ action: String, keys: Keybindings = .shared) -> String? {
        switch action {
        case "new_window":
            KeyHints.text("New Window isn't available: Overterm has one window. %@ opens a tab", command: "tabs.new", keys: keys)
                ?? "New Window isn't available: Overterm has one window"
        case "inspector": "The terminal inspector isn't part of Overterm"
        default: nil
        }
    }

    /// What the header says after a reload of the config.
    package static let reloaded = "Reloaded the terminal's configuration"
}
