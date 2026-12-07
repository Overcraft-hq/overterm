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
        if let workspace = browserWorkspaces[tab.id], workspace.pages.contains(where: { $0 === page }) {
            return (.toBrowserPage, BrowserMove.title(.toBrowserPage, tabHasAgent: tab.askableAgent != nil))
        }
        return nil
    }

    /// The verb for `page`, wherever it is: to the other place.
    @discardableResult
    package func moveBrowserPage(_ page: BrowserSession) -> Bool {
        switch browserMove(for: page)?.direction {
        case .toBrowserPage: movePageToBrowserPage(page)
        case .toTab: movePageToTab(page)
        case nil: false
        }
    }

    /// The selected tab's page to the Browser Page, shown there: out of the
    /// tab's agents' reach, a call of theirs on it ended.
    @discardableResult
    package func movePageToBrowserPage(_ page: BrowserSession) -> Bool {
        guard Settings.shared.browserEnabled, let tab = store.selected, let source = browserWorkspaces[tab.id] else { return false }
        guard source.take(page, endingCalls: BrowserError.moved) else { return false }
        // The column lets go now, not on its sink's next turn — which would
        // park the web view after the page put it in its own view.
        if browser?.workspace === source { browser?.show(source, ports: tab.ports + tab.containerPorts + tab.forwardPorts) }
        let target = windowBrowserWorkspace()
        target.adopt(page)
        showBrowserPage()
        if store.showingOverlay == .browser {
            browserPageHost.setShowing(true, ports: tab.ports + tab.containerPorts + tab.forwardPorts)
        }
        return true
    }

    /// The Browser Page's page into the selected tab — the tab it once came
    /// from may be gone — and its column opened on it. Its agents can see it
    /// now; the host gate asks at their next read if its host isn't theirs.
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
        if store.showingOverlay == .browser { return browserPageHost.workspace?.active }
        guard store.showingOverlay == nil, isBrowserPageShowing else { return nil }
        return browser?.session
    }

    /// ⌘K's row for it, when there is a page to move.
    package func browserMovePaletteItems() -> [PaletteItem] {
        guard let page = shownMovablePage, let move = browserMove(for: page) else { return [] }
        return [
            PaletteItem(
                id: "a.browserMovePage", group: .action, title: move.title, subtitle: BrowserMove.subtitle(move.direction),
                symbol: "rectangle.2.swap", command: "browser.movePage"
            ) { [weak self, weak page] _, _ in
                guard let self, let page else { return }
                self.moveBrowserPage(page)
            }
        ]
    }
}
