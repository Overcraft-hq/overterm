import AppKit

/// The browser's full size (browser UX, stage 5; was the Browser Page,
/// browser Stage 3): a page over the body like Docker's, holding the
/// column's own browser — its `BrowserViewController` lent to it
/// (`BrowserColumnController.lend`), so the same pages and web views show
/// and nothing moves. ⇧⌘B shows it beside the terminal, ⌥⌘L full size, ⤢
/// switches. Which agents see a page is the page's own lock (✦ / 🔒,
/// `BrowserAccess`), never where it shows: no pane's bridge path resolves to
/// anything but its tab's workspace (`agentBrowser(forPane:)`).
extension TerminalWindowController {
    package func browserWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.browser)
        page.makeView = { [weak self] in self?.makeBrowserFullView() }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.browserPageVisibilityChanged(visible) }
        // Its ✕ asks nothing — no terminal is closing — and the pages stay
        // where they are, in their tabs; the retired page's go with the window.
        page.windowClosing = { [weak self] in self?.browserPageHost.closeAll() }
        page.paletteItems = { [weak self] in self?.browserPagePaletteItems() ?? [] }
        page.chipMenuItems = { [weak self] in self?.browserPageChipItems() ?? [] }
        page.closeName = "Browser"
        // ⌘L while it shows: its address, never the terminal under it.
        page.askAboutSelection = { [weak self] in
            guard let controller = self?.browserPageHost.controller else { return false }
            controller.focusAddress()
            return true
        }
        return page
    }

    /// The full size's view: an empty container the column's browser is put in.
    private func makeBrowserFullView() -> NSView? {
        guard Settings.shared.browserEnabled else { return nil }
        let container = NSView()
        container.setAccessibilityIdentifier("browserPage")
        browserPageHost.container = container
        return container
    }

    /// The window's workspace, made now if it isn't (with the session's pages).
    @discardableResult
    package func windowBrowserWorkspace() -> BrowserWorkspace {
        browserPageHost.makeWorkspace { workspace in
            workspace.onOpenExternally = { NSWorkspace.shared.open($0) }
            self.wireElementPicker(workspace)
            // The shared profile (decision 6): the page is no checkout's.
            workspace.dataStore = { BrowserDataStores.shared }
            Self.wireBrowserProfiles(workspace)
            workspace.onVisited = { url, title, profile in BrowserAddressStore.shared.visited(url, title: title, profile: profile) }
            workspace.onPageClosed = { url, title, profile in
                BrowserAddressStore.shared.closed(url, title: title, place: .browserPage, profile: profile)
            }
            // Its ✦ hands a page to the selected tab's agent: masked by that tab's secrets.
            workspace.secretValues = { [weak self] () -> [String] in
                guard let tab = self?.store.selected else { return [] }
                return ScreenshotMask.secretValues(of: tab)
            }
        }
    }

    /// Shown: the column's browser lent to it — the column shut first,
    /// remembered — on the selected tab's pages, the retired page's pages
    /// locked into them; the keyboard to the page or the address. Hidden:
    /// the browser given back, and the column opened again if it was.
    private func browserPageVisibilityChanged(_ visible: Bool) {
        guard visible else { return leaveBrowserFullSize() }
        guard let column = browserColumn, let browser, let container = browserPageHost.container else { return }
        if !column.isLent {
            // Shut first (its page's inspector put away), then lent.
            browserPageHost.columnBefore = shutBrowserColumn()
            column.lend(to: container)
            browser.setZoomed(true)
            browser.showsClose = false
            browser.opensFullSize = true
        }
        browserPageHost.setShowing(true)
        adoptRetiredBrowserPages()
        showSelectedBrowser()
        browser.inspectorPlaceDidChange()
        browserSizeChangedForPanel()
        // After `showOverlay` gave the page's view the keyboard.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.store.showingOverlay == .browser, let controller = self.browserPageHost.controller else { return }
            if let web = controller.session?.webView, controller.session?.url != nil {
                self.window?.makeFirstResponder(web)
            } else {
                controller.focusAddress()
            }
        }
    }

    /// The full size going: the browser back in the column, which opens
    /// again if the full size took it from there.
    private func leaveBrowserFullSize() {
        browserPageHost.setShowing(false)
        guard let column = browserColumn, column.isLent, let browser else { return }
        browser.inspectorPlaceWillChange()
        column.takeBack()
        browser.showsClose = true
        browser.opensFullSize = false
        browser.setZoomed(zoomedColumn == .browser)
        let before = browserPageHost.columnBefore
        browserPageHost.columnBefore = nil
        if let before { reopenBrowserColumn(before) } else { showSelectedBrowser() }
        browserSizeChangedForPanel()
    }

    /// Keys follow the chip (daily driver): while the full size is the
    /// strip's selected chip, Safari's page keys act on it wherever the
    /// keyboard is in this window — not over a sheet or the palette. With
    /// a terminal tab selected nothing here runs.
    package func handleBrowserChipKey(_ event: NSEvent) -> Bool {
        guard store.showingOverlay == .browser, isBrowserFullSize, event.window ?? window === window, window?.attachedSheet == nil,
            paletteView?.isHidden != false, let controller = browserPageHost.controller
        else { return false }
        return controller.handleChipKey(event)
    }

    /// Whether the browser shows full size now.
    package var isBrowserFullSize: Bool { browserColumn?.isLent == true && store.showingOverlay == .browser }

    /// The pages a session of before left on the Browser Page, made now:
    /// locked into the selected tab's browser — the window's, as they were.
    private func adoptRetiredBrowserPages() {
        guard let old = browserPageHost.workspace, !old.pages.isEmpty, let tab = store.selected, let target = browserWorkspace(for: tab) else { return }
        for page in old.pages {
            guard old.take(page) else { continue }
            target.adopt(page)
            target.setKept(page, true)
        }
    }

    /// View ▸ Browser Full Size (`browser.page`, ⌥⌘L): the browser full size,
    /// or beside the terminal again from it.
    @objc package func toggleBrowserPage(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        togglePage(.browser)
    }

    /// ⤢: beside ↔ full size, the same pages.
    package func toggleBrowserSize() {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if store.showingOverlay == .browser {
            let wasShut = browserPageHost.columnBefore == nil
            if wasShut { browserPageHost.columnBefore = .web }
            closeOverlay(.browser)
        } else {
            showOverlay(.browser)
        }
    }

    /// The full size shown (never toggled away), on `url` in a new page if
    /// given — a page opened there starts as `browser.newPageAccess` says.
    package func showBrowserPage(_ url: URL? = nil, isPrivate: Bool = false, profile: String? = nil) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if store.showingOverlay != .browser { showOverlay(.browser) }
        guard store.showingOverlay == .browser, let tab = store.selected, let workspace = browserWorkspace(for: tab) else { return }
        if isPrivate {
            browserPageHost.controller?.newPrivatePage(url)
        } else if let url {
            workspace.newPage(url, origin: .full, profile: profile)
        }
    }

    /// A web link from another app (Overterm the default browser): full
    /// size, a new page in the profile new pages open in, locked — no agent
    /// sees it, and it never lands in a page an agent drives —, the window
    /// brought forward. With the browser off, Safari has it.
    package func openOutsideLink(_ url: URL) {
        guard Settings.shared.browserEnabled else {
            Task { _ = await BrowserOpenIn.open(url, in: .safari) }
            return
        }
        showBrowserPage()
        guard let tab = store.selected, let workspace = browserWorkspace(for: tab) else { return }
        let page = workspace.newPage(url, origin: .full, profile: BrowserProfileState.shared.currentNewPageProfile)
        if !page.isKept { workspace.setKept(page, true) }
        window?.makeKeyAndOrderFront(nil)
        if !AppEnvironment.isIsolated { NSApp.activate(ignoringOtherApps: true) }
    }

    /// File ▸ New Private Page (`browser.privatePage`): in the browser as it
    /// shows — full size or beside the terminal (opened on the browser if
    /// it is shut) — a store of its own, in memory, kept nowhere.
    @objc package func newPrivateBrowserPage(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if store.showingOverlay == .browser { return showBrowserPage(isPrivate: true) }
        if browserItem?.isCollapsed != false || browserColumn?.mode != .web { toggleBrowser(nil) }
        browser?.newPrivatePage()
    }

    /// The browser that has the person's attention: the column's controller,
    /// full size or beside the terminal. Develop and Web Inspector act on it.
    package var activeBrowser: BrowserViewController? { browser }

    /// Whether the browser shows full size with a page in it.
    package var isBrowserPageOverlayShowing: Bool {
        Settings.shared.browserEnabled && store.showingOverlay == .browser && browserPageHost.controller?.session != nil
    }

    /// The workspace `page` is in: the window's or a tab's.
    package func browserWorkspace(holding page: BrowserSession) -> BrowserWorkspace? {
        if let workspace = browserPageHost.workspace, workspace.pages.contains(where: { $0 === page }) { return workspace }
        return browserWorkspaces.values.first { $0.pages.contains { $0 === page } }
    }

    /// What the session file keeps of the full size: whether it is in the
    /// strip; the retired page's own pages if any are still unmade there.
    package var browserPageSession: BrowserPageSession? {
        guard Settings.shared.browserEnabled else { return nil }
        return browserPageHost.session(open: store.openOverlays.contains(.browser))
    }

    /// The session's Browser Page, from a version of before: its pages
    /// locked into the browser beside the kept ones (`BrowserAccess.migrate`),
    /// nothing lost; the full size in the strip again if it was.
    package func restoreBrowserPage(_ saved: BrowserPageSession, kept: BrowserPageSession? = nil) {
        guard Settings.shared.browserEnabled else { return }
        let migrated = BrowserAccess.migrate(browserPage: saved, kept: kept)
        if let locked = migrated.locked { restoreKeptBrowserPages(locked) }
        if migrated.fullSize { store.addOverlay(.browser) }
    }

    /// The Browser Page's tab, right-clicked: New Page, New Private Page,
    /// Reopen Closed Tab, Suspend Background Pages — each on the page,
    /// shown first where it opens one.
    package func browserPageChipItems() -> [NSMenuItem] {
        guard Settings.shared.browserEnabled else { return [] }
        let workspace = browserPageHost.controller?.workspace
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
            guard let self, let workspace = self.browserPageHost.controller?.workspace else { return }
            let now = workspace.pages.indices.filter { workspace.suspensionRefusal($0) == nil }.map { workspace.pages[$0] }
            self.browserPageHost.controller?.suspend(now)
        }
        if background.isEmpty { suspend.toolTip = "No background page can be suspended now." }
        return [newPage, newPrivate, reopen, .separator(), suspend]
    }

    /// ⌘K's rows: the full size, a Private Page, an address full size.
    package func browserPagePaletteItems() -> [PaletteItem] {
        guard Settings.shared.browserEnabled else { return [] }
        return [
            PaletteItem(
                id: "a.browserPage", group: .action, title: "Browser Full Size", subtitle: "The same browser and pages, over the terminal",
                symbol: "globe", command: "browser.page"
            ) { [weak self] _, _ in self?.toggleBrowserPage(nil) },
            PaletteItem(
                id: "a.browserPrivatePage", group: .action, title: "New Private Page", subtitle: "Cookies and storage in memory, gone when it closes",
                symbol: BrowserPanel.privateSymbol, command: "browser.privatePage"
            ) { [weak self] _, _ in self?.newPrivateBrowserPage(nil) },
            PaletteItem(
                id: "a.openInBrowserPage", group: .action, title: "Open Full Size…", subtitle: "An address, in the browser full size",
                symbol: "globe", placeholders: ["address"]
            ) { [weak self] _, values in
                guard let self else { return }
                guard let typed = values["address"], let url = self.browserURL(fromTyped: typed) else {
                    self.showBrowserPage()
                    self.browserPageHost.controller?.focusAddress()
                    return
                }
                self.showBrowserPage(url)
            },
        ]
    }
}
