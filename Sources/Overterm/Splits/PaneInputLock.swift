import Foundation

/// A pane locked by hand against typing into it by accident (TERM-N3,
/// D-19): a long migration, a shell on a production database. Until it is
/// unlocked, nothing is written into it — keys, a paste, a drop, a
/// broadcast, a snippet, Ask Agent, an Interrupt — while its output keeps
/// coming. Nothing locks a pane by itself: the person does, from the
/// pane's header or Panes ▸ Lock Pane Input. Pure: what is refused, and
/// what the pane's header says when it is.
package enum PaneInputLock {
    /// What tried to write into a locked pane.
    package enum Attempt: Equatable, Sendable {
        /// A key typed in it.
        case key
        /// A paste: the paste key, Edit ▸ Paste, the middle button.
        case paste
        /// Something dropped on it.
        case drop
        /// Text Overterm would type for something else — a snippet, a
        /// broadcast, Ask Agent, Rerun, an Interrupt.
        case typed
    }

    /// The bound commands a locked pane refuses though they are Overterm's
    /// own: they write into it (the paste, Clear the Screen's form feed).
    /// Every other command bound to a key — copy, select all, text size,
    /// zoom, splits, search — still works: it writes nothing into the pane.
    package static let refusedCommands: Set<String> = ["edit.paste", "terminal.clear"]

    /// Whether a key Ghostty has a binding for passes a locked pane: only
    /// when it is the key of one of Overterm's commands that writes
    /// nothing. Ghostty's own defaults without a command (⌘← and ⌘⌫ send
    /// text to the shell) are refused with it.
    package static func passes(_ pressed: KeyCombo?, bound: [(id: String, key: KeyCombo?)]) -> Bool {
        guard let pressed else { return false }
        return bound.contains { $0.key == pressed && !refusedCommands.contains($0.id) }
    }

    /// The header's line when something was refused.
    package static func refusal(_ attempt: Attempt) -> String {
        let what =
            switch attempt {
            case .key: "Nothing typed"
            case .paste: "Nothing pasted"
            case .drop: "Nothing dropped"
            case .typed: "Nothing typed for you"
            }
        return "Locked: \(what). Unlock the pane to type here"
    }

    /// The lock's help in the header, and its accessibility label.
    package static let lockedHelp = "Input locked: keys, pastes, drops, broadcasts and snippets are refused here — click to unlock"
    package static let unlockedHelp = "Lock this pane against typing by accident"
}
