import AppKit

/// The Browser Page (browser Stage 3; docs/design/browser/analysis.md, 4.1,
/// 4.2, 4.6): a page over the body like Docker's, holding the window's own
/// browser (`BrowserPageHost`) — not a tab's, so no agent reaches it: no
/// pane's bridge path resolves to it (`agentBrowser(forPane:)` looks only
/// in `browserWorkspaces`). The right slot and the columns are untouched.
extension TerminalWindowController {
    package func browserWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.browser)
        page.makeView = { [weak self] in self?.makeBrowserPageView() }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.browserPageVisibilityChanged(visible) }
        // Its ✕ asks nothing — no terminal is closing — and its pages stay
        // behind it, parked, until closed one by one or with the window.
        page.windowClosing = { [weak self] in self?.browserPageHost.closeAll() }
        page.paletteItems = { [weak self] in self?.browserPagePaletteItems() ?? [] }
        // Its tab in the strip, right-clicked: its pages' verbs, then Close
        // Browser Page — which hides it, its pages kept, so it asks nothing.
        page.chipMenuItems = { [weak self] in self?.browserPageChipItems() ?? [] }
        page.closeName = "Browser Page"
        // ⌘L while it shows: its address, never the terminal under it.
        page.askAboutSelection = { [weak self] in
            guard let controller = self?.browserPageHost.controller else { return false }
            controller.focusAddress()
            return true
        }
        return page
    }

    /// The page's view: a second `BrowserViewController`, on the window's
    /// workspace — made with it — and never on a tab's.
    private func makeBrowserPageView() -> NSView? {
        guard Settings.shared.browserEnabled, let theme else { return nil }
        let controller = BrowserViewController(chrome: theme, background: GhosttyRuntime.shared.backgroundColor)
        _ = controller.view
        // The whole body: no column to widen, the inspector has room.
        controller.setZoomed(true)
        controller.zoomButton.isHidden = true
        // No × of its own: the strip's chip and its key close it.
        controller.showsClose = false
        controller.onClose = { [weak self] in self?.closeOverlay(.browser) }
        // No agent reaches the window's pages: no Agent tab, no count.
        controller.agentsReach = { _ in false }
        controller.developMenu = { MainMenu.browserDevelopMenu() }
        controller.onAskAgent = { [weak self] page in self?.askAboutPage(page) }
        controller.onCaptureSizes = { [weak self] page in Task { @MainActor [weak self] in _ = await self?.captureSizes(of: page) } }
        controller.onClearAllData = { [weak self] in self?.askClearAllBrowserData() }
        // Move to This Tab (Stage 5): the tab menu's and the toolbar's.
        controller.moveVerb = { [weak self] page in self?.browserMove(for: page)?.title }
        controller.onMovePage = { [weak self] page in self?.moveBrowserPage(page) }
        controller.onOpenExternally = { NSWorkspace.shared.open($0) }
        controller.makeWorkspace = { [weak self] in self?.windowBrowserWorkspace() }
        controller.view.setAccessibilityIdentifier("browserPage")
        browserPageHost.setController(controller)
        return controller.view
    }

    /// The window's workspace, made now if it isn't (with the session's pages).
    @discardableResult
    package func windowBrowserWorkspace() -> BrowserWorkspace {
        browserPageHost.makeWorkspace { workspace in
            workspace.onOpenExternally = { NSWorkspace.shared.open($0) }
            self.wireElementPicker(workspace)
            // The shared profile (decision 6): the page is no checkout's.
            workspace.dataStore = { BrowserDataStores.shared }
            workspace.onVisited = { url, title in BrowserAddressStore.shared.visited(url, title: title) }
            workspace.onPageClosed = { url, title in BrowserAddressStore.shared.closed(url, title: title, place: .browserPage) }
            // Its ✦ hands a page to the selected tab's agent: masked by that tab's secrets.
            workspace.secretValues = { [weak self] () -> [String] in
                guard let tab = self?.store.selected else { return [] }
                return ScreenshotMask.secretValues(of: tab)
            }
        }
    }

    /// Shown: the workspace made (its session's pages loaded now), its page
    /// put in the view and given the keyboard. Hidden: parked off screen.
    private func browserPageVisibilityChanged(_ visible: Bool) {
        guard visible else { return browserPageHost.setShowing(false) }
        let workspace = windowBrowserWorkspace()
        let tab = store.selected
        browserPageHost.setShowing(true, ports: tab.map { $0.ports + $0.containerPorts + $0.forwardPorts } ?? [])
        // After `showOverlay` gave the page's view the keyboard.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.store.showingOverlay == .browser, let controller = self.browserPageHost.controller else { return }
            if let web = workspace.active?.webView, workspace.active?.url != nil {
                self.window?.makeFirstResponder(web)
            } else {
                controller.focusAddress()
            }
        }
    }

    /// View ▸ Browser Page (`browser.page`): the page, or back to the
    /// terminal from it.
    @objc package func toggleBrowserPage(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        togglePage(.browser)
    }

    /// The page shown (never toggled away), on `url` in a new page if given.
    package func showBrowserPage(_ url: URL? = nil, isPrivate: Bool = false) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if store.showingOverlay != .browser { showOverlay(.browser) }
        guard store.showingOverlay == .browser else { return }
        let workspace = windowBrowserWorkspace()
        if isPrivate {
            browserPageHost.controller?.newPrivatePage(url)
        } else if let url {
            workspace.newPage(url)
        }
    }

    /// File ▸ New Private Page (`browser.privatePage`): on the Browser Page
    /// while it shows, else in the selected tab's column (opened on the
    /// browser if it is shut) — a store of its own, in memory, kept nowhere.
    @objc package func newPrivateBrowserPage(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if store.showingOverlay == .browser { return showBrowserPage(isPrivate: true) }
        if browserItem?.isCollapsed != false || browserColumn?.mode != .web { toggleBrowser(nil) }
        browser?.newPrivatePage()
    }

    /// The browser that has the person's attention: the Browser Page's
    /// while it shows, else the column's. Develop and Web Inspector act on it.
    package var activeBrowser: BrowserViewController? {
        store.showingOverlay == .browser ? browserPageHost.controller : browser
    }

    /// Whether the Browser Page is over the body with a page in it.
    package var isBrowserPageOverlayShowing: Bool {
        Settings.shared.browserEnabled && store.showingOverlay == .browser && browserPageHost.controller?.session != nil
    }

    /// The workspace `page` is in: the window's or a tab's.
    package func browserWorkspace(holding page: BrowserSession) -> BrowserWorkspace? {
        if let workspace = browserPageHost.workspace, workspace.pages.contains(where: { $0 === page }) { return workspace }
        return browserWorkspaces.values.first { $0.pages.contains { $0 === page } }
    }

    /// What the session file keeps of the Browser Page.
    package var browserPageSession: BrowserPageSession? {
        guard Settings.shared.browserEnabled else { return nil }
        return browserPageHost.session(open: store.openOverlays.contains(.browser))
    }

    /// The session's Browser Page: its pages wait until it shows; it is in
    /// the strip again if it was.
    package func restoreBrowserPage(_ saved: BrowserPageSession) {
        guard Settings.shared.browserEnabled else { return }
        browserPageHost.restore(saved)
        if saved.open { store.addOverlay(.browser) }
    }

    /// The Browser Page's tab, right-clicked: New Page, New Private Page,
    /// Reopen Closed Tab, Suspend Background Pages — each on the page,
    /// shown first where it opens one.
    package func browserPageChipItems() -> [NSMenuItem] {
        guard Settings.shared.browserEnabled else { return [] }
        let workspace = browserPageHost.workspace
        func item(_ title: String, enabled: Bool = true, id: String, _ action: @escaping () -> Void) -> NSMenuItem {
            let item = ClosureMenuItem(title, enabled: enabled, handler: action)
            item.identifier = NSUserInterfaceItemIdentifier(id)
            return item
        }
        let newPage = item("New Page", id: "browserChipNewPage") { [weak self] in
            guard let self else { return }
            self.showBrowserPage()
            self.browserPageHost.controller?.newPage()
        }
        let newPrivate = item("New Private Page", id: "browserChipNewPrivatePage") { [weak self] in self?.showBrowserPage(isPrivate: true) }
        // The page closed last, open again — the pages' own ⇧⌘T.
        let reopen = item("Reopen Closed Tab", enabled: workspace?.closedPages.isEmpty == false, id: "browserChipReopen") { [weak self] in
            guard let self else { return }
            self.showBrowserPage()
            self.browserPageHost.controller?.reopenClosedPage()
        }
        // Every page but the one showing that may be suspended, each asked first.
        let background = workspace.map { workspace in workspace.pages.indices.filter { workspace.suspensionRefusal($0) == nil }.map { workspace.pages[$0] } } ?? []
        let suspend = item("Suspend Background Pages", enabled: !background.isEmpty && browserPageHost.controller != nil, id: "browserChipSuspend") {
            [weak self] in
            guard let self, let workspace = self.browserPageHost.workspace else { return }
            let now = workspace.pages.indices.filter { workspace.suspensionRefusal($0) == nil }.map { workspace.pages[$0] }
            self.browserPageHost.controller?.suspend(now)
        }
        if background.isEmpty { suspend.toolTip = "No background page can be suspended now." }
        return [newPage, newPrivate, reopen, .separator(), suspend]
    }

    /// ⌘K's rows: the page, a Private Page, an address on the page.
    package func browserPagePaletteItems() -> [PaletteItem] {
        guard Settings.shared.browserEnabled else { return [] }
        return [
            PaletteItem(
                id: "a.browserPage", group: .action, title: "Browser Page", subtitle: "The window's own browser, over the body — no agent sees it",
                symbol: "globe", command: "browser.page"
            ) { [weak self] _, _ in self?.toggleBrowserPage(nil) },
            PaletteItem(
                id: "a.browserPrivatePage", group: .action, title: "New Private Page", subtitle: "Cookies and storage in memory, gone when it closes",
                symbol: "hand.raised", command: "browser.privatePage"
            ) { [weak self] _, _ in self?.newPrivateBrowserPage(nil) },
            PaletteItem(
                id: "a.openInBrowserPage", group: .action, title: "Open in the Browser Page…", subtitle: "An address, on the window's Browser Page",
                symbol: "globe", placeholders: ["address"]
            ) { [weak self] _, values in
                guard let self else { return }
                guard let typed = values["address"], let url = BrowserLinks.url(fromTyped: typed) else {
                    self.showBrowserPage()
                    self.browserPageHost.controller?.focusAddress()
                    return
                }
                self.showBrowserPage(url)
            },
        ]
    }
}
