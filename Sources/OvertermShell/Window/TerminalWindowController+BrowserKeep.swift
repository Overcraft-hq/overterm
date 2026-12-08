import AppKit

/// Keep While Switching Tabs and Move to Tab (BROW-N8; `BrowserKeptPage`):
/// the page menu's two verbs on a tab's page in the column.
///
/// A kept page is the window's: it lives in the browser the column shows,
/// first in the strip, and is handed to the next tab's browser as the
/// selection changes (`gatherKeptPages`) — the same `BrowserSession`, its one
/// web view, never a load; if it was the page showing, it keeps showing.
/// Turned off, it stays in the tab showing it. No agent reaches it: the
/// tools skip it, and refuse while it shows (`BrowserWorkspace.agentActive`,
/// `BrowserMCP`'s check); the person's own Ask an Agent paths refuse it too
/// (`refusesKeptPage`). Move to Tab takes a page out of its tab's browser
/// and into another's — `take`/`adopt`, as Stage 5's move — where that
/// tab's agents reach it from then on.
extension TerminalWindowController {
    func wireBrowserKeep(_ browser: BrowserViewController) {
        browser.keepState = { [weak self] page in self?.keepState(of: page) }
        browser.onToggleKeep = { [weak self] page in
            guard let self else { return }
            self.setBrowserPageKept(page, !page.isKept)
        }
        browser.moveTargets = { [weak self] page in self?.browserMoveTargets(for: page) }
        browser.onMoveToTab = { [weak self] page, id in
            guard let self, let tab = self.store.tabs.first(where: { $0.id == id }) else { return }
            self.movePage(page, toTab: tab)
        }
    }

    /// Whether `page` is kept; nil when it is no tab's page (the Browser
    /// Page's are the window's already).
    package func keepState(of page: BrowserSession) -> Bool? {
        guard Settings.shared.browserEnabled, tab(owningPage: page) != nil else { return nil }
        return page.isKept
    }

    /// Keep While Switching Tabs, on or off, for a tab's page.
    @discardableResult
    package func setBrowserPageKept(_ page: BrowserSession, _ kept: Bool) -> Bool {
        guard Settings.shared.browserEnabled, let tab = tab(owningPage: page), let workspace = browserWorkspaces[tab.id] else { return false }
        workspace.setKept(page, kept)
        return true
    }

    /// Every kept page of this window, wherever it sits now.
    package var keptBrowserPages: [BrowserSession] { browserWorkspaces.values.flatMap { $0.pages.filter(\.isKept) } }

    /// Some page is kept, or waits from the last session to be.
    var hasKeptBrowserPages: Bool { pendingKeptBrowserPages != nil || browserWorkspaces.values.contains { $0.keptCount > 0 } }

    /// The column is about to show `workspace`: every kept page comes into
    /// it from the browser it was in, and the session's wait no more.
    func gatherKeptPages(into workspace: BrowserWorkspace) {
        for other in browserWorkspaces.values where other !== workspace && other.keptCount > 0 { other.handKeptPages(to: workspace) }
        if let waiting = pendingKeptBrowserPages {
            pendingKeptBrowserPages = nil
            workspace.restoreKept(waiting.pages, showing: waiting.showing)
        }
    }

    /// `workspace`'s tab is going (closed, or to another window): its kept
    /// pages go to another tab's browser of this window — the selected one,
    /// else the first — never with it. None left: they go with it.
    func rehomeKeptPages(from workspace: BrowserWorkspace, leaving tab: Tab) {
        guard workspace.keptCount > 0 else { return }
        let next = store.selected.flatMap { $0 !== tab ? $0 : nil } ?? store.tabs.first { $0 !== tab }
        guard let next, let target = browserWorkspace(for: next), target !== workspace else { return }
        workspace.handKeptPages(to: target)
    }

    /// Move to Tab ▸'s rows: every other tab of the window, by its title;
    /// nil when `page` is no tab's.
    package func browserMoveTargets(for page: BrowserSession) -> [(id: UUID, title: String)]? {
        guard Settings.shared.browserEnabled, let owner = tab(owningPage: page) else { return nil }
        return store.tabs.filter { $0 !== owner }.map { (id: $0.id, title: $0.title) }
    }

    /// `page` into `target`'s browser, showing there: the same object and
    /// web view (history, script state, console come with it), no longer
    /// kept; a call of its old tab's agents on it ended, saying so.
    @discardableResult
    package func movePage(_ page: BrowserSession, toTab target: Tab) -> Bool {
        guard Settings.shared.browserEnabled, let owner = tab(owningPage: page), owner !== target, let source = browserWorkspaces[owner.id],
            let destination = browserWorkspace(for: target)
        else { return false }
        guard source.take(page, endingCalls: BrowserError.movedToTab) else { return false }
        // The column lets go now, before the page is anyone else's.
        if browser?.workspace === source { browser?.show(source, ports: owner.ports + owner.containerPorts + owner.forwardPorts) }
        destination.adopt(page)
        if browser?.workspace === destination { browser?.show(destination, ports: target.ports + target.containerPorts + target.forwardPorts) }
        browser?.say(BrowserKeptPage.moved(to: target.title))
        return true
    }

    /// The person's own Ask an Agent on a kept page (✦, Ask Why, an element,
    /// a pick, Capture All Sizes): refused, said over the page.
    package func refusesKeptPage(_ page: BrowserSession) -> Bool {
        guard page.isKept else { return false }
        browser?.say(BrowserKeptPage.notForAgents)
        NSSound.beep()
        return true
    }

    /// What the session file keeps of the kept pages: their addresses, which
    /// of them showed, and whether one was the page showing.
    package var keptBrowserSession: BrowserPageSession? {
        guard Settings.shared.browserEnabled else { return nil }
        let kept = keptBrowserPages
        guard !kept.isEmpty else { return pendingKeptBrowserPages.flatMap { BrowserPageSession(saved: $0.pages, open: $0.showing) } }
        let shown = browser?.workspace?.active
        let saved = BrowserPageSession.kept(
            kept.map { .init(url: $0.url, isPrivate: $0.isPrivate, mark: BrowserWorkspace.mark(of: $0)) }, active: kept.firstIndex { $0 === shown } ?? 0)
        guard let saved else { return nil }
        return BrowserPageSession(saved: saved, open: kept.contains { $0 === shown })
    }

    /// The session's kept pages back: they wait for the first browser the
    /// column shows.
    package func restoreKeptBrowserPages(_ saved: BrowserPageSession) {
        guard Settings.shared.browserEnabled, let pages = saved.restorable else { return }
        pendingKeptBrowserPages = (pages, saved.open)
        showSelectedBrowser()
    }
}
