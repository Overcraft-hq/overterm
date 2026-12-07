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
        switch direction {
        case .toBrowserPage: tabHasAgent ? "Move to the Browser Page — agents in this tab will no longer see it" : "Move to the Browser Page"
        case .toTab: "Move to This Tab — agents in this tab will be able to see it"
        }
    }

    /// The verb's short name, for a toolbar button's first line.
    package static func shortTitle(_ direction: Direction) -> String {
        switch direction {
        case .toBrowserPage: "Move to the Browser Page"
        case .toTab: "Move to This Tab"
        }
    }

    /// ⌘K's second line.
    package static func subtitle(_ direction: Direction) -> String {
        switch direction {
        case .toBrowserPage: "The page showing, to the window's Browser Page — no agent sees it there"
        case .toTab: "The Browser Page's page, into this tab's browser — its agents can see it"
        }
    }

    /// What an agent's call in flight on a page moved out of its tab ends
    /// with, and what it reads next: the page is gone from its tools.
    package static let movedOut =
        "The person moved this page out of this tab, to the window's Browser Page: no tool reaches it now. browser_tabs lists this tab's pages."
}
