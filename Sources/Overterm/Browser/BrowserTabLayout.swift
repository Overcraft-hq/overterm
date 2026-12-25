import Foundation

/// Where the full-size browser's pages are listed (`browser.tabLayout`,
/// daily driver): as tabs in the toolbar's row, as vertical tabs in the
/// rail's Browser panel, or both. Beside the terminal the row always has
/// them — the panel's vertical tabs are the full size's. Pure.
package enum BrowserTabLayout: String, CaseIterable, Sendable {
    /// Tabs in the row (today's way).
    case row
    /// Tabs in the sidebar: the row shows only the address.
    case sidebar
    /// Both: the row's tabs and the panel's vertical ones.
    case both

    package var label: String {
        switch self {
        case .row: "Tabs in the row"
        case .sidebar: "Tabs in the sidebar"
        case .both: "Both"
        }
    }

    /// What the row does with the pages.
    package enum RowPages: Equatable, Sendable {
        /// As `browser.tabRow` and `browser.tabFold` say.
        case asSet
        /// None: the row shows only the address.
        case none
        /// Folded into `N ▾`: the sidebar would have them, but its Browser
        /// panel isn't on screen — the pages never become unreachable.
        case folded
    }

    /// Whether the rail's Browser panel lists the pages as vertical tabs:
    /// only full size, and only where the layout asks for the sidebar.
    package func verticalTabs(fullSize: Bool) -> Bool { fullSize && self != .row }

    /// The row's pages: beside the terminal always as set; full size, none
    /// when the panel's vertical tabs are on screen and the layout is
    /// sidebar-only, folded when they aren't.
    package func rowPages(fullSize: Bool, panelOnScreen: Bool) -> RowPages {
        guard fullSize, self == .sidebar else { return .asSet }
        return panelOnScreen ? .none : .folded
    }
}

/// The vertical tabs' order (pure): a page dragged to another place stays
/// in its own run — the kept pages first, then the pinned, then the rest —
/// as Safari's pinned tabs never mix with the others.
extension BrowserPageOrder {
    /// Where the page at `from` lands when dropped at `to` (an index in the
    /// list as it is, the page counted), held within its run; nil when it
    /// doesn't move.
    package static func moved(from: Int, to: Int, pins: [Bool], kept: [Bool] = []) -> Int? {
        guard pins.indices.contains(from) else { return nil }
        func rank(_ index: Int) -> Int { kept.indices.contains(index) && kept[index] ? 0 : pins[index] ? 1 : 2 }
        let own = rank(from)
        let run = pins.indices.filter { rank($0) == own }
        guard let first = run.first, let last = run.last else { return nil }
        let place = min(max(to, first), last)
        return place == from ? nil : place
    }
}
