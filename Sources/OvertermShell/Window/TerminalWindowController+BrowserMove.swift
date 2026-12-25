import AppKit

/// Moving a page between the selected tab's browser and the window's
/// Browser Page (browser Stage 5; docs/design/browser/analysis.md, 4.4):
/// the `BrowserSession` itself taken out of one workspace and adopted by the
/// other, its one web view re-parented — never a second web view, never a
/// load. Its inspector, closed as it leaves its place and remembered
/// (`BrowserViewController`'s parking), opens again docked in the new one.
///
/// Agents: a tab's agents reach only their tab's workspace
/// (`agentBrowser(forPane:)`), so a page moved to the Browser Page leaves
/// their reach — a call in flight on it ends with `BrowserMove.movedOut`,
/// the guard lets go — and a page moved into a tab enters it, behind the
/// host gate's next check. No agent tool moves a page either way.
extension TerminalWindowController {
    /// Where `page` lives now and the verb that moves it, with its words; nil
    /// when it can't move (no tab to move into, another tab's page).
    package func browserMove(for page: BrowserSession) -> (direction: BrowserMove.Direction, title: String)? {
        guard Settings.shared.browserEnabled, let tab = store.selected else { return nil }
        if let workspace = browserPageHost.workspace, workspace.pages.contains(where: { $0 === page }) {
            return (.toTab, BrowserMove.title(.toTab, tabHasAgent: tab.askableAgent != nil))
        }
        // Browser UX stage 5: a tab's page is locked or unlocked where it is
        // — the lock is a kept page's isolation (`BrowserKeptPage`): no tool
        // of any tab reaches it, and it stays when you switch tabs.
        if let owner = self.tab(owningPage: page), let workspace = browserWorkspaces[owner.id], workspace.pages.contains(where: { $0 === page }) {
            let direction: BrowserMove.Direction = page.isKept ? .toTab : .toBrowserPage
            return (direction, BrowserMove.title(direction, tabHasAgent: tab.askableAgent != nil))
        }
        return nil
    }

    /// The verb for `page`, wherever it is: to the other place.
    @discardableResult
    package func moveBrowserPage(_ page: BrowserSession) -> Bool {
        // The retired Browser Page's own pages, from a session of before:
        // into this tab, as before. Any other page: its lock switched.
        if let workspace = browserPageHost.workspace, workspace.pages.contains(where: { $0 === page }) { return movePageToTab(page) }
        guard browserMove(for: page) != nil else { return false }
        return setBrowserPageKept(page, !page.isKept)
    }

    /// The selected tab's page to the Browser Page, shown there: out of the
    /// tab's agents' reach, a call of theirs on it ended.
    @discardableResult
    package func movePageToBrowserPage(_ page: BrowserSession) -> Bool {
        // Browser UX stage 5: "to the Browser Page" is the page locked where it is.
        guard Settings.shared.browserEnabled, !page.isKept else { return false }
        return setBrowserPageKept(page, true)
    }

    @discardableResult
    package func movePageToTab(_ page: BrowserSession) -> Bool {
        guard Settings.shared.browserEnabled, let tab = store.selected, let source = browserPageHost.workspace,
            source.pages.contains(where: { $0 === page }), let target = browserWorkspace(for: tab)
        else { return false }
        let wasShown = browserPageHost.controller?.workspace === source
        guard source.take(page) else { return false }
        if wasShown { browserPageHost.controller?.show(source, ports: tab.ports + tab.containerPorts + tab.forwardPorts) }
        target.adopt(page)
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        browserColumn?.show(.web)
        showBrowserColumn()
        if browser?.workspace === target { browser?.show(target, ports: tab.ports + tab.containerPorts + tab.forwardPorts) }
        return true
    }

    /// View ▸ Move Page (`browser.movePage`, no key by default; ⌘K): the
    /// page that has the person's attention, to the other place — the
    /// Browser Page's into this tab while it shows, else the column's out.
    @objc package func moveShownBrowserPage(_ sender: Any?) {
        guard let page = shownMovablePage else { return NSSound.beep() }
        moveBrowserPage(page)
    }

    /// The page `browser.movePage` would move now.
    package var shownMovablePage: BrowserSession? {
        guard Settings.shared.browserEnabled else { return nil }
        if store.showingOverlay == .browser { return browser?.session }
        guard store.showingOverlay == nil, isBrowserPageShowing else { return nil }
        return browser?.session
    }

    /// ⌘K's row for it, when there is a page to move.
    package func browserMovePaletteItems() -> [PaletteItem] {
        guard let page = shownMovablePage, let move = browserMove(for: page) else { return [] }
        return [
            PaletteItem(
                id: "a.browserMovePage", group: .action, title: move.title, subtitle: BrowserMove.subtitle(move.direction),
                symbol: page.isKept ? "lock.open" : "lock", command: "browser.movePage"
            ) { [weak self, weak page] _, _ in
                guard let self, let page else { return }
                self.moveBrowserPage(page)
            }
        ]
    }
}
