import AppKit

/// The Dock icon's menu: every window's tabs that need you, in the order
/// the strip's "N need you" lists them. Made as it opens — nothing is kept
/// up for a menu nobody has open.
@MainActor
package enum DockMenu {
    package struct Entry: Equatable {
        package let id: Tab.ID
        package let title: String
    }

    /// What the Dock shows without scrolling on a small screen.
    static let limit = 12

    package static func entries(_ tabs: [Tab]) -> [Entry] {
        AttentionWatch.waiting(in: tabs).map { tab in
            Entry(id: tab.id, title: title(tab.title, said: tab.activity.note ?? GroupFocus.describe(tab.activity.mark)))
        }
    }

    /// One line: an agent's note can be a paragraph.
    package nonisolated static func title(_ name: String, said: String) -> String {
        func line(_ text: String, _ limit: Int) -> String {
            let one = text.split(whereSeparator: \.isNewline).joined(separator: " ").trimmingCharacters(in: .whitespaces)
            return one.count > limit ? one.prefix(limit - 1).trimmingCharacters(in: .whitespaces) + "…" : one
        }
        let said = line(said, 60)
        return said.isEmpty ? line(name, 40) : line(name, 40) + " — " + said
    }

    /// Nil with nothing waiting: the Dock's own menu alone.
    package static func menu(tabs: [Tab], go: @escaping @MainActor (Tab.ID) -> Void) -> NSMenu? {
        let entries = entries(tabs)
        guard !entries.isEmpty else { return nil }
        let menu = NSMenu()
        menu.autoenablesItems = false
        let header = NSMenuItem(title: entries.count == 1 ? "1 needs you" : "\(entries.count) need you", action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for entry in entries.prefix(limit) {
            menu.addItem(ClosureMenuItem(entry.title) { MainActor.assumeIsolated { go(entry.id) } })
        }
        if entries.count > limit {
            let more = NSMenuItem(title: "and \(entries.count - limit) more", action: nil, keyEquivalent: "")
            more.isEnabled = false
            menu.addItem(more)
        }
        return menu
    }
}
