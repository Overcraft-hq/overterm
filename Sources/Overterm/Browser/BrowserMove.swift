import Foundation

/// Moving a page between a terminal tab's browser and the window's Browser
/// Page (browser Stage 5; docs/design/browser/analysis.md, 4.4): the verbs'
/// words, which say what the move means for the tab's agents, and the
/// sentence an agent's call on a page moved away ends with. Pure.
///
/// What moves is the `BrowserSession` itself — `BrowserWorkspace.take` then
/// `adopt` — its one web view re-parented: history, console, network log,
/// zoom, a Private Page's store come with it, and nothing loads again.
package enum BrowserMove {
    package enum Direction: Equatable, Sendable {
        /// A tab's page to the window's Browser Page: out of the tab's agents' reach.
        case toBrowserPage
        /// A Browser Page's page into the selected tab: into its agents' reach.
        case toTab
    }

    /// The verb, as a menu item or a ⌘K row says it. Out of a tab with an
    /// agent, it says the agents lose the page; into a tab, always that they
    /// get it — an agent may start there later.
    package static func title(_ direction: Direction, tabHasAgent: Bool) -> String {
        // Browser UX stage 5: the move is the page's lock (`BrowserAccess`).
        BrowserAccess.toggleTitle(locked: direction == .toTab, tabHasAgent: tabHasAgent)
    }

    /// The verb's short name, for a toolbar button's first line.
    package static func shortTitle(_ direction: Direction) -> String {
        switch direction {
        case .toBrowserPage: "Lock"
        case .toTab: "Unlock"
        }
    }

    /// ⌘K's second line.
    package static func subtitle(_ direction: Direction) -> String {
        switch direction {
        case .toBrowserPage: "The page showing, locked — no agent sees it, and it stays when you switch tabs"
        case .toTab: "The page showing, unlocked — this tab's agents can see it"
        }
    }

    /// What an agent's call in flight on a page moved out of its tab ends
    /// with, and what it reads next: the page is gone from its tools.
    package static let movedOut =
        "The person locked this page: no tool of this tab reaches it now. browser_tabs lists this tab's pages."
}
