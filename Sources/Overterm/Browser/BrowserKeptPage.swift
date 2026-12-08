import Foundation

/// Keep While Switching Tabs and Move to Tab (BROW-N8): a page the window
/// keeps — docs you read beside every tab — and a page sent to another
/// terminal tab's browser. Pure: the words, and which agent tools may run
/// while a kept page shows.
///
/// A kept page is the window's, not a tab's. It lives in the browser the
/// column shows — first in its strip, before the pinned pages — and moves to
/// the next tab's as the selection changes (`BrowserWorkspace.handKeptPages`),
/// the same object and web view each time. No agent reaches it: a tab's tools
/// list, pick and act on that tab's own pages only, and a call while the kept
/// page shows ends with `agentRefusal` — otherwise every tab's agent would
/// drive one page in turn. Turned off, it stays in the tab showing it, whose
/// agents see it from then on.
package enum BrowserKeptPage {
    /// The tab menu's item, ticked while the page is kept.
    package static let keepTitle = "Keep While Switching Tabs"

    /// The item's tooltip: what keeping does, or what turning it off does.
    package static func keepTip(kept: Bool) -> String {
        kept
            ? "Kept: it shows first in every tab's browser. Turned off, it stays in this tab, and this tab's agents can see it."
            : "Show this page first in every tab's browser, whichever tab is selected. No agent can see a kept page."
    }

    /// The submenu that sends a page to another terminal tab's browser.
    package static let moveToTabTitle = "Move to Tab"

    /// Each tab's row's tooltip in it.
    package static let moveToTabTip = "The page — its history and state — goes to that tab's browser; that tab's agents can see it."

    /// Said when the window has no other tab to send it to.
    package static let noOtherTab = "No other tab in this window."

    /// What a strip's kept tab's tooltip begins with.
    package static let stripTip = "Kept while switching tabs — no agent can see it. "

    /// What an agent's call reads while the page showing is a kept one.
    package static let agentRefusal =
        "That page is kept across tabs and isn't available to agents. The person is looking at it now; browser_tabs lists this tab's own pages, browser_tab_select shows one of them and browser_tab_new opens one."

    /// What `browser_tabs` adds while the kept page shows: its own pages are
    /// listed, the kept one never.
    package static let tabsNote = "The page showing is kept across tabs and isn't available to agents: these are this tab's own pages."

    /// Said over the page when the person asks an agent about a kept page
    /// (✦, Ask Why, an element, a pick, Capture All Sizes).
    package static let notForAgents = "This page is kept across tabs and isn't available to agents — turn off Keep While Switching Tabs first."

    /// What an agent's call in flight on a page the person sent to another
    /// tab ends with.
    package static let movedToOtherTab =
        "The person moved this page into another terminal tab: no tool of this tab reaches it now. browser_tabs lists this tab's pages."

    /// Said over the page after Move to Tab.
    package static func moved(to tab: String) -> String { "Moved to “\(tab)”." }

    /// The tools an agent may still call while a kept page shows: they list,
    /// open, pick or close this tab's own pages, never the kept one —
    /// `browser_network` only when it names one of them.
    package static func allowsWhileShowing(_ tool: String, arguments: [String: Any]) -> Bool {
        switch tool {
        case "browser_tabs", "browser_tab_new", "browser_tab_select", "browser_tab_close": true
        case "browser_network": arguments["tab"] is Int
        default: false
        }
    }
}
