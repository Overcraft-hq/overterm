import Foundation

/// Whether a tab's agents can see a page (browser UX, stage 5): shown on
/// the page's own tab as ✦ (they can) or 🔒 (no agent can), switched there.
/// A locked page is the window's — it stays when you switch tabs, as a kept
/// page did (`BrowserKeptPage`: the tools skip it and refuse while it
/// shows); unlocked, it is its tab's. Which a new page starts as is
/// `browser.newPageAccess`. Pure.
package enum BrowserAccess {
    /// `browser.newPageAccess`: what a new page starts as.
    package enum NewPage: String, CaseIterable, Sendable {
        /// Today's rule: a page a tab opens (a link, a server, the panel, the
        /// column's + and ⌘T) agents can see; one opened in the full size, locked.
        case tab
        /// Every new page locked, but an agent's own.
        case locked
        /// Every new page open to the tab's agents.
        case open
        /// Open, but an agent's first call on it is asked first.
        case ask

        package var label: String {
            switch self {
            case .tab: "Agents can see pages a tab opens; one opened full size is locked"
            case .locked: "Every new page starts locked"
            case .open: "Every new page starts open to the tab's agents"
            case .ask: "Ask at an agent's first call on a page"
            }
        }
    }

    /// Where a new page came from.
    package enum Origin: Sendable {
        /// A tab's: a link from its terminal, a server, the column's + or ⌘T.
        case tab
        /// Opened in the full size: its + or ⌘T, an address typed there.
        case full
        /// An agent's own `browser_tab_new`: always its tab's, or the agent
        /// couldn't use the page it just made.
        case agent
    }

    /// What a new page starts as.
    package enum Start: Equatable, Sendable {
        case open
        case locked
        /// Open, its first agent call asked.
        case askFirst
    }

    package static func start(_ setting: NewPage, origin: Origin) -> Start {
        if origin == .agent { return .open }
        switch setting {
        case .tab: return origin == .full ? .locked : .open
        case .locked: return .locked
        case .open: return .open
        case .ask: return .askFirst
        }
    }

    /// The chip's tooltip.
    package static func chipTip(locked: Bool) -> String {
        locked
            ? "Locked: no agent can see this page, and it stays when you switch tabs. Click to let this tab's agents see it."
            : "This tab's agents can see this page. Click to lock it: no agent sees it, and it stays when you switch tabs."
    }

    /// The verb that switches it, as a menu item or ⌘K row says it: out of
    /// a tab with an agent, that its agents lose it; into one, that they get it.
    package static func toggleTitle(locked: Bool, tabHasAgent: Bool) -> String {
        if locked { return "Unlock — agents in this tab will be able to see it" }
        return tabHasAgent ? "Lock — agents in this tab will no longer see it" : "Lock — no agent can see it"
    }

    /// The question at an agent's first call on a page that asks first.
    package static func askTitle() -> String { "Let the agent use this page?" }

    /// What the question says.
    package static func askDetail(asker: String) -> String {
        "\(asker) wants to use this page: read it, click, type, run scripts. Allow to let this tab's agents see it; Lock to keep every agent off it."
    }

    /// What a call reads when its page changed while it waited (a question,
    /// the gate): nothing is done on another page at that index.
    package static let pagesChanged = "The pages changed while the call waited: nothing was done. browser_tabs lists them as they are now."

    /// What a call reads when the person locked the page at the question.
    package static let lockedAtAsk = "The person locked this page: no agent can see it. browser_tabs lists this tab's other pages."

    // MARK: The session

    /// A saved session's window pages — the retired Browser Page's — and its
    /// kept pages as one list of locked pages: the kept ones first, then
    /// the Browser Page's, nothing lost; the page that showed is the
    /// Browser Page's if it was open, else the kept one that showed. And
    /// whether the full size was open.
    package static func migrate(browserPage: BrowserPageSession?, kept: BrowserPageSession?) -> (locked: BrowserPageSession?, fullSize: Bool) {
        let fullSize = browserPage?.open ?? false
        let keptPages = kept?.restorable
        let windowPages = browserPage?.restorable
        guard let windowPages else { return (kept, fullSize) }
        guard let keptPages else {
            return (
                BrowserPageSession(pages: windowPages.urls.map(\.absoluteString), active: windowPages.active, open: fullSize, marks: windowPages.savedMarks),
                fullSize
            )
        }
        let urls = keptPages.urls + windowPages.urls
        let marks = keptPages.urls.indices.map(keptPages.mark(at:)) + windowPages.urls.indices.map(windowPages.mark(at:))
        let active = fullSize ? keptPages.urls.count + windowPages.active : keptPages.active
        let open = fullSize || (kept?.open ?? false)
        return (
            BrowserPageSession(
                pages: urls.map(\.absoluteString), active: active, open: open, marks: marks.allSatisfy(\.isEmpty) ? nil : marks), fullSize
        )
    }
}
