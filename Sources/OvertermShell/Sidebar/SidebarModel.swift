import Combine
import Foundation

/// Which panel the sidebar is showing.
///
/// It was `@AppStorage` inside the view, which was enough while every
/// panel read what it needed anyway. Overgit does not: it runs git, and
/// only while it is the panel on screen — so the window has to be able to
/// see the choice, not just the view.
@MainActor
package final class SidebarModel: ObservableObject {
    package static let panelKey = "sidebarPanel"

    @Published package var panel: SidebarPanel {
        didSet {
            guard panel != oldValue else { return }
            AppEnvironment.defaults.set(panel.rawValue, forKey: Self.panelKey)
        }
    }

    /// The sidebar's column is open — what may read only while on screen
    /// and has no panel of its own (the Start card's probe) asks this.
    /// Set by the window wherever it opens or collapses the column.
    @Published package var columnOpen = false

    /// Some tab of this window needs you — the badge's own test, set by the
    /// window: its Start card offers Open Inbox, for this window's Inbox.
    @Published package var needsYou = false

    /// The row the keyboard stands on in Sessions (a session's id) and in
    /// Snippets (a snippet's), while the sidebar has it (A11Y-U2).
    @Published package var sessionKey: String?
    @Published package var snippetKey: UUID?

    /// What the Snippets panel shows: the snippets, or the commands this
    /// folder has run (EDIT-N7). The history is already in memory; its
    /// list is built only while this says so and the panel is on screen.
    @Published package var snippetsSection: SnippetsSection = .snippets
    @Published package var historyFilter = HistoryFilter()
    /// The History row the keyboard stands on (a command).
    @Published package var historyKey: String?

    /// The view behind the row the keyboard stands on in Files, Sessions or
    /// Snippets: where `m` opens its menu.
    package let keyAnchor = RowMenuAnchor.Holder()

    package init() {
        let last = SidebarPanel(stored: AppEnvironment.defaults.string(forKey: Self.panelKey))
        // Settings' "A new window opens on": a panel, or the last one open.
        let stored = SidebarPanel(rawValue: Settings.shared.string("general.sidebarStartPanel")) ?? last
        // Left on the API panel or the notes, then switched off in Settings: Files.
        panel = stored.isEnabled ? stored : .files
    }
}

/// The Snippets panel's two lists (EDIT-N7).
package enum SnippetsSection: String, CaseIterable, Sendable {
    case snippets, history

    package var title: String {
        switch self {
        case .snippets: "Snippets"
        case .history: "History"
        }
    }
}
