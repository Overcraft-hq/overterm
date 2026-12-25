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

    package static let panelHiddenKey = "sidebarPanelHidden"

    /// The panel beside the rail is put away by a press on its own icon,
    /// the rail left standing — VS Code's activity bar (the owner's call).
    /// Kept across launches, as the column's own open or shut is; the
    /// window narrows the column to the rail and tells every panel it is
    /// not on screen.
    @Published package var panelHidden: Bool {
        didSet {
            guard panelHidden != oldValue else { return }
            AppEnvironment.defaults.set(panelHidden, forKey: Self.panelHiddenKey)
        }
    }

    /// A press on `item`'s icon in the rail: what `SidebarRailPress`
    /// decides, with `general.railTogglesPanel`.
    package func press(_ item: SidebarPanel) {
        let next = SidebarRailPress.next(
            pressed: item, showing: panel, hidden: panelHidden, togglesPanel: Settings.shared.bool("general.railTogglesPanel"))
        if panel != next.panel { panel = next.panel }
        if panelHidden != next.hidden { panelHidden = next.hidden }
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
        panelHidden = AppEnvironment.defaults.bool(forKey: Self.panelHiddenKey)
    }
}

/// What a press on a panel's icon in the rail does (or its own key, with
/// the panel on screen and the keyboard in it): the panel already shown
/// is put away, the rail staying; pressed again, or another icon, the
/// panel is back — VS Code's activity bar. With the setting off a press
/// always shows its panel, as before.
package enum SidebarRailPress {
    package struct Outcome: Equatable {
        package var panel: SidebarPanel
        package var hidden: Bool
        package init(panel: SidebarPanel, hidden: Bool) {
            self.panel = panel
            self.hidden = hidden
        }
    }

    package static func next(pressed: SidebarPanel, showing: SidebarPanel, hidden: Bool, togglesPanel: Bool) -> Outcome {
        guard togglesPanel, pressed == showing else { return Outcome(panel: pressed, hidden: false) }
        return Outcome(panel: pressed, hidden: !hidden)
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
