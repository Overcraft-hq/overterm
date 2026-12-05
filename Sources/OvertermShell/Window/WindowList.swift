import AppKit

/// The app's terminal windows (TERM-G3), in the order they were opened:
/// the first is the session file's first window — the one an older
/// Overterm reads. A controller is listed from its `init` and taken off
/// when its window closes while another stays open; the last one stays
/// listed, as the app quits after it.
///
/// Anything that used to mean "the window" asks here: the window in front
/// for an action aimed at the app (Settings, a file opened from Finder), the
/// window holding a tab for anything about that tab (a notification, an
/// Inbox card), every window for what the app shows once (the Dock badge,
/// the menu bar item, the session).
@MainActor
package enum WindowList {
    package private(set) static var controllers: [TerminalWindowController] = []

    package static func add(_ controller: TerminalWindowController) {
        guard !controllers.contains(where: { $0 === controller }) else { return }
        controllers.append(controller)
    }

    package static func remove(_ controller: TerminalWindowController) {
        controllers.removeAll { $0 === controller }
    }

    /// The window in front: the key window's, else the frontmost of ours on
    /// screen, else the first listed.
    package static var front: TerminalWindowController? {
        if let key = NSApp.keyWindow?.windowController as? TerminalWindowController, listed(key) { return key }
        for window in NSApp.orderedWindows {
            if let controller = window.windowController as? TerminalWindowController, listed(controller) { return controller }
        }
        return controllers.first
    }

    /// The window holding tab `id`.
    package static func owner(ofTab id: Tab.ID) -> TerminalWindowController? {
        controllers.first { $0.store.tabs.contains { $0.id == id } }
    }

    /// Every window's tabs, `first`'s before the others'.
    package static func tabs(first: TerminalWindowController? = nil) -> [Tab] {
        let ordered = first.map { first in [first] + controllers.filter { $0 !== first } } ?? controllers
        return ordered.flatMap(\.store.tabs)
    }

    private static func listed(_ controller: TerminalWindowController) -> Bool {
        controllers.contains { $0 === controller }
    }

    /// The slot a new window takes: the lowest not held by an open one.
    package static func freeSlot() -> Int {
        Self.freeSlot(used: Set(controllers.map(\.slot)))
    }

    // MARK: Pure

    /// The lowest slot from 1 not in `used`.
    package nonisolated static func freeSlot(used: Set<Int>) -> Int {
        var slot = 1
        while used.contains(slot) { slot += 1 }
        return slot
    }

    /// Where macOS keeps a window's frame: the first slot keeps the name the
    /// one window always had, so its size survives the update.
    package nonisolated static func frameAutosaveName(slot: Int) -> String {
        slot <= 1 ? "OvertermMainWindow" : "OvertermWindow\(slot)"
    }

    /// Where the columns' widths are kept, a key a slot: two windows sharing
    /// one moved each other's dividers. The first keeps the key it had.
    package nonisolated static func columnsAutosaveName(slot: Int) -> String {
        slot <= 1 ? "OvertermColumns.v5" : "OvertermColumns.v5.window\(slot)"
    }
}
