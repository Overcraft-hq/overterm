import AppKit
import Combine

/// A column zoomed to fill the window beside the sidebar.
package enum ZoomedColumn: Equatable {
    case editor, browser
}

/// The two things that open on the right of the window: the browser column
/// (the simulator with it) and the pane the changes, the pull request and
/// the usage share. They are one slot — open together they pushed the
/// browser into the middle of the window and left all four columns too
/// narrow to work in — so one opening closes the other, and closing it
/// gives the slot back.
package enum RightSlot: Equatable {
    case browser, pane

    /// What comes back when `closed` closes, having taken the slot from
    /// `displaced`: the other one, never itself, nothing if it took it
    /// from nobody.
    package static func giveBack(after closed: RightSlot, displaced: RightSlot?) -> RightSlot? {
        guard let displaced, displaced != closed else { return nil }
        return displaced
    }
}

/// The browser column: each terminal tab's own browser (its pages), shown
/// while that tab is selected; links and ports routed into it; agents
/// given it (BrowserBridge).
extension TerminalWindowController {
    package func wireBrowser() {
        guard let browser else { return }
        browserButton.isEnabled = Settings.shared.browserEnabled
        browserButton.isSimulatorEnabled = Settings.shared.simulatorEnabled
        browser.onClose = { [weak self] in self?.closeBrowser() }
        // ⤢ (browser UX): beside the terminal ↔ full size, the same pages.
        browser.onToggleZoom = { [weak self] in self?.toggleBrowserSize() }
        // ⋯ ▸ Browser Opens: the setting, and this browser moved with it.
        browser.onChooseSize = { [weak self] size in self?.chooseBrowserSize(size) }
        // ⌘W on the last page full size: the chip closes, unasked; ⌘P prints.
        browser.onCloseLastPage = { [weak self] in self?.closeOverlay(.browser) }
        browser.onPrint = { [weak self] in self?.printBrowserPage(nil) }
        browser.onStartItemOpened = { [weak self] size, other in self?.browserStartItemOpened(size: size, other: other) }
        browser.onWiden = { [weak self] in self?.setZoomed(.browser) }
        browser.onAskAgent = { [weak self] page in self?.askAboutPage(page) }
        browser.onCaptureSizes = { [weak self] page in Task { @MainActor [weak self] in _ = await self?.captureSizes(of: page) } }
        browser.onClearAllData = { [weak self] in self?.askClearAllBrowserData() }
        browser.onOpenSiteSettings = { [weak self] in self?.openSettings(.browser, focus: BrowserSitePermissionsSettingsAnchor.id) }
        // The full size's controller is the column's, whether it shows or
        // not: its chip's menu and the idle suspension act on its pages.
        browserPageHost.setController(browser)
        // ⋯: View ▸ Develop's items, validated by the window as the menu bar's are.
        browser.developMenu = { MainMenu.browserDevelopMenu() }
        palette.typedItem = { [weak self] query in self?.browserTypedPaletteItem(query) }
        // Move to the Browser Page (Stage 5): the tab menu's and the toolbar's.
        browser.moveVerb = { [weak self] page in self?.browserMove(for: page)?.title }
        browser.onMovePage = { [weak self] page in self?.moveBrowserPage(page) }
        // Keep While Switching Tabs and Move to Tab ▸ (BROW-N8): the column's pages.
        wireBrowserKeep(browser)
        wireBrowserLinks()
        if let simulator = browserColumn?.simulator {
            simulator.onClose = { [weak self] in self?.closeBrowser() }
            simulator.secretValues = { [weak self] () -> [String] in
                guard let tab = self?.store.selected else { return [] }
                return ScreenshotMask.secretValues(of: tab)
            }
            simulator.onAskAgent = { [weak self] in self?.askAboutSimulator() }
            // Push…'s `.apns` files are the selected tab's checkout's.
            simulator.checkout = { [weak self] () -> URL? in self?.store.selected?.checkoutSource?.root }
            simulator.onToggleZoom = { [weak self] in
                guard let self else { return }
                self.setZoomed(self.zoomedColumn == .browser ? nil : .browser)
            }
        }
        browser.onOpenExternally = { NSWorkspace.shared.open($0) }
        browser.makeWorkspace = { [weak self] in
            guard let self, let tab = self.store.selected else { return nil }
            return self.browserWorkspace(for: tab)
        }
        // The window holding the pane, whichever set this last (TERM-G3).
        BrowserBridge.shared.resolve = { tag in Self.locate(pane: tag)?.0.agentBrowser(forPane: tag) }
        store.$selectedID
            .sink { [weak self] _ in
                // @Published fires before the value lands.
                DispatchQueue.main.async { self?.showSelectedBrowser() }
            }
            .store(in: &browserObservers)
        editor?.onSaved = { [weak self] in
            guard let self else { return }
            self.reloadAfterSave(changed: self.editor?.lastSaved.map { [$0.path] } ?? [])
        }
        // What moved in the changes since the last read: the files a reload's patterns are asked about (BROW-G10).
        var previousFiles = diff.files
        diff.$files
            .dropFirst()
            .debounce(for: .milliseconds(600), scheduler: DispatchQueue.main)
            .sink { [weak self] files in
                let changed = BrowserReload.changedPaths(from: previousFiles, to: files)
                previousFiles = files
                self?.reloadAfterSave(changed: changed)
            }
            .store(in: &browserObservers)
    }

    /// The tab's browser, made on first use — with its restored pages.
    package func browserWorkspace(for tab: Tab, create: Bool = true) -> BrowserWorkspace? {
        if let workspace = browserWorkspaces[tab.id] { return workspace }
        guard create, Settings.shared.browserEnabled else { return nil }
        let workspace = BrowserWorkspace()
        workspace.onOpenExternally = { NSWorkspace.shared.open($0) }
        workspace.secretValues = { [weak tab] () -> [String] in
            guard let tab else { return [] }
            return ScreenshotMask.secretValues(of: tab)
        }
        workspace.productionPinned = { [weak tab] in tab?.kubeBadge?.alert == true }
        // The address book: visits, and pages closed here (never a private page's).
        workspace.onVisited = { url, title, profile in BrowserAddressStore.shared.visited(url, title: title, profile: profile) }
        workspace.onPageClosed = { url, title, profile in
            BrowserAddressStore.shared.closed(url, title: title, place: .tab, profile: profile)
        }
        // What a new page starts as, ✦ or 🔒 (`browser.newPageAccess`).
        workspace.onNewPage = { [weak workspace] page, origin in
            guard let workspace else { return }
            switch BrowserAccess.start(Settings.shared.browserNewPageAccess, origin: origin) {
            case .open: break
            case .locked: workspace.setKept(page, true)
            case .askFirst: page.needsAgentAsk = true
            }
        }
        wireBrowserLinks(workspace, of: tab)
        workspace.fileFolder = { [weak tab] () -> URL? in
            guard let tab else { return nil }
            return tab.checkoutSource?.root ?? tab.workingDirectory.map { URL(fileURLWithPath: $0, isDirectory: true) }
        }
        workspace.dataStore = { [weak tab] in
            BrowserDataStores.store(forCheckout: tab.flatMap(Self.browserCheckout), isolation: Settings.shared.browserIsolation)
        }
        Self.wireBrowserProfiles(workspace)
        // Shields' lists, compiled once in the background, before pages need them.
        if Settings.shared.browserShields { Task { await BrowserShields.load() } }
        browserWorkspaces[tab.id] = workspace
        if let saved = pendingBrowserPages.removeValue(forKey: tab.id) {
            workspace.restore(saved.urls, active: saved.active, marks: saved.marks)
        }
        return workspace
    }

    /// Which profile a workspace's new pages open in: the person's choice
    /// (`BrowserProfileState`); an agent's as `browser.agentProfile` says.
    package static func wireBrowserProfiles(_ workspace: BrowserWorkspace) {
        workspace.newPageProfile = { BrowserProfileState.shared.currentNewPageProfile }
        workspace.agentProfile = { showing in
            let state = BrowserProfileState.shared
            return BrowserProfiles.agentProfile(
                setting: Settings.shared.browserAgentProfile, showingPage: showing, newPages: state.currentNewPageProfile, in: state.profiles)
        }
    }

    /// The checkout whose store a tab's new pages use (BROW-G8): the one
    /// the sidebar and the changes show for it, its real path — so two
    /// worktrees of one repository are two stores, and a link to one is
    /// the same store. A folder in no git checkout has none: the shared
    /// store.
    package static func browserCheckout(of tab: Tab) -> String? {
        guard let root = tab.checkoutSource?.root,
            FileManager.default.fileExists(atPath: root.appendingPathComponent(".git").path)
        else { return nil }
        return FileTreeModel.realPath(root)
    }

    /// Clear All Browser Data: asked first, naming whose store it is —
    /// the shared one, or this checkout's — then every site's data in it.
    package func askClearAllBrowserData() {
        guard let window, let workspace = activeBrowser?.workspace else { return }
        // The page's profile's store; with two or more, every profile's offered too.
        let profiles = Settings.shared.browserProfiles
        let showsProfiles = BrowserProfiles.showsProfiles(profiles)
        let profile = BrowserDataStores.profile(of: workspace.activeDataStore).map { BrowserProfiles.profile($0, in: profiles).name }
        let question = BrowserDataStores.clearAllQuestion(checkout: BrowserDataStores.checkout(of: workspace.activeDataStore), profile: profile)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = question.title
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Clear All Data").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        if showsProfiles { alert.addButton(withTitle: "Clear Every Profile's Data").hasDestructiveAction = true }
        alert.beginSheetModal(for: window) { response in
            MainActor.assumeIsolated {
                switch response {
                case .alertFirstButtonReturn:
                    Task { await workspace.clearAllData() }
                case .alertThirdButtonReturn:
                    Task {
                        await BrowserDataStores.clearEveryProfile(profiles)
                        for page in BrowserWorkspace.every.allObjects.flatMap(\.pages) where page.url != nil { page.reload() }
                    }
                default:
                    break
                }
            }
        }
    }

    /// What the column shows: the selected tab's browser — made now if it
    /// has pages waiting from the last session, or there are kept pages to
    /// show in it (BROW-N8), and the column is open. The kept pages come
    /// into it before it shows.
    package func showSelectedBrowser() {
        guard let browser, let tab = store.selected else { return }
        let open = browserItem?.isCollapsed == false || browserColumn?.isLent == true
        let create = open && (pendingBrowserPages[tab.id] != nil || hasKeptBrowserPages)
        let workspace = browserWorkspace(for: tab, create: create)
        if open, let workspace { gatherKeptPages(into: workspace) }
        browser.show(workspace, ports: tab.ports + tab.containerPorts + tab.forwardPorts)
        followPorts(of: tab)
        // Move to This Tab names the tab selected now.
        browserPageHost.controller?.updateMoveButton()
    }

    /// The empty column's list follows the tab's servers while it shows
    /// (BROW-U4): one started with the column open is offered at once, not
    /// after a tab switch. `@Published` emits before the value lands, so
    /// the emitted values are the ones used; the first, today's, is the
    /// one `show` was just given.
    private func followPorts(of tab: Tab) {
        browserPortsObserver = tab.$ports.combineLatest(tab.$containerPorts, tab.$forwardPorts)
            .map { $0 + $1 + $2 }
            .dropFirst()
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak tab] ports in
                guard let self, let tab, self.store.selected === tab else { return }
                self.browser?.updatePorts(ports)
            }
    }

    /// The title bar's globe: the browser where `browser.opensIn` says it
    /// opens — full size, or beside the terminal as ⇧⌘B shows it.
    package func toggleBrowserFromGlobe() {
        switch Settings.shared.browserOpenSize(for: .globe, fullOpen: isBrowserFullOpen) {
        case .full: toggleBrowserPage(nil)
        case .beside: toggleBrowser(nil)
        }
    }

    /// ⇧⌘B: the browser beside the terminal — always, whatever
    /// `browser.opensIn` says —, or shut.
    @objc package func toggleBrowser(_ sender: Any?) {
        guard let browserItem, Settings.shared.browserEnabled else { return }
        // Full size: ⇧⌘B puts it beside the terminal again.
        if store.showingOverlay == .browser { return toggleBrowserSize() }
        // Open on the simulator, the globe takes the column back rather
        // than shutting it.
        if browserItem.isCollapsed || browserColumn?.mode != .web {
            browserColumn?.show(.web)
            showBrowserColumn()
            if browser?.workspace?.active == nil { browser?.focusAddress() }
        } else {
            closeBrowser()
        }
    }

    /// View ▸ Develop's inspector rows: the showing page's inspector (the keys
    /// act only while the browser has the keyboard, `KeyCommand.browser`).
    /// The Browser Page's while it shows (`activeBrowser`).
    @objc package func toggleWebInspector(_ sender: Any?) { activeBrowser?.performBrowserCommand("browser.inspector") }
    @objc package func showWebConsole(_ sender: Any?) { activeBrowser?.performBrowserCommand("browser.console") }
    @objc package func startElementSelection(_ sender: Any?) { activeBrowser?.performBrowserCommand("browser.selectElement") }
    @objc package func showPageSource(_ sender: Any?) { activeBrowser?.performBrowserCommand("browser.pageSource") }
    @objc package func toggleTimelineRecording(_ sender: Any?) { activeBrowser?.performBrowserCommand("browser.timeline") }

    /// The column is up, on the browser, with a page in it.
    package var isBrowserPageShowing: Bool {
        Settings.shared.browserEnabled && browserItem?.isCollapsed == false && browserColumn?.mode == .web && browser?.session != nil
    }

    /// Focus the Browser's Address (BROW-U3): the keyboard in the address
    /// field from anywhere — the terminal too — the column opened on the
    /// browser first if it is shut or on the simulator. Unlike ⇧⌘B it never
    /// closes the column.
    @objc package func focusBrowserAddress(_ sender: Any?) {
        guard let browserItem, Settings.shared.browserEnabled else { return NSSound.beep() }
        if browserItem.isCollapsed || browserColumn?.mode != .web {
            browserColumn?.show(.web)
            showBrowserColumn()
        }
        browser?.focusAddress()
        // A column that was collapsed is laid out on the next pass: asked
        // again there, in case the field couldn't take the keyboard yet.
        DispatchQueue.main.async { [weak self] in
            guard let self, let browser = self.browser, browser.address.currentEditor() == nil else { return }
            browser.focusAddress()
        }
    }

    /// ⌘K's browser rows (BROW-U3): Open in Browser… — the address typed in
    /// its field, or the address bar when none is — and a row for each port
    /// the selected tab serves.
    package func browserPaletteItems() -> [PaletteItem] {
        guard Settings.shared.browserEnabled else { return [] }
        var items = [
            PaletteItem(
                id: "a.openInBrowser", group: .action, title: "Open in Browser…", subtitle: "An address, where the browser opens", symbol: "globe",
                placeholders: ["address"]
            ) { [weak self] _, values in
                guard let self else { return }
                guard let typed = values["address"], let url = self.browserURL(fromTyped: typed) else { return self.focusBrowserAddress(nil) }
                self.openBrowserAddress(url, from: .palette)
            }
        ]
        // The saved addresses (browser UX): each a row.
        for entry in BrowserAddressStore.shared.book.pinned {
            guard let url = URL(string: entry.url) else { continue }
            items.append(
                PaletteItem(
                    id: "b.saved.\(entry.url)", group: .action, title: "Open \(entry.title.isEmpty ? BrowserPanel.display(url) : entry.title) in Browser",
                    subtitle: BrowserPanel.display(url), symbol: BrowserPanel.savedSymbol
                ) { [weak self] _, _ in self?.openBrowserAddress(url, from: .palette) })
        }
        guard let tab = store.selected else { return items }
        var seen: Set<String> = []
        let showAgents = Settings.shared.browserServersShowAgents
        for port in tab.ports + tab.containerPorts + tab.forwardPorts {
            guard let url = port.url, seen.insert(url.absoluteString).inserted else { continue }
            // The agents' own listeners aren't servers to open.
            if !showAgents, BrowserServers.server(of: port)?.isAgents == true { continue }
            items.append(
                PaletteItem(
                    id: "b.port.\(url.absoluteString)", group: .action,
                    title: "Open \(BrowserServers.server(of: port).map { "\($0.named.name) " } ?? "")\(port.endpoint) in Browser", subtitle: port.process,
                    symbol: "network"
                ) { [weak self] _, _ in self?.openBrowserAddress(url, from: .palette) })
        }
        return items
    }

    /// ⌘K's Web History: the pages visited that the query finds, by
    /// frecency, in the profile the panel lists — read off the main thread,
    /// then the palette restocked if the query is still the one typed.
    func readPaletteWebHistory(_ query: String) {
        let text = query.trimmingCharacters(in: .whitespaces)
        guard Settings.shared.browserEnabled, text.count >= 2 else {
            paletteWebHistory = []
            return
        }
        BrowserHistoryService.shared.suggestions(for: text, profile: BrowserProfileState.shared.currentFilter, limit: 8) { [weak self] found in
            guard let self, self.palette.query == query else { return }
            self.paletteWebHistory = found.compactMap { entry in
                guard let url = URL(string: entry.url) else { return nil }
                return PaletteItem(
                    id: "web.\(entry.id)", group: .webHistory, title: entry.title.isEmpty ? entry.bare : entry.title, subtitle: entry.bare,
                    symbol: "clock"
                ) { [weak self] _, _ in
                    guard let self else { return }
                    let size = Settings.shared.browserOpenSize(for: .palette, fullOpen: self.isBrowserFullOpen)
                    self.openBrowser(url, size: size, profile: BrowserProfiles.resolve(entry.profile, in: Settings.shared.browserProfiles))
                }
            }
            self.palette.restock(self.paletteItemsNow(matching: query))
        }
    }

    /// ⌘K's first row for a query that is an address or a bare port
    /// (browser UX): Open it, where `browser.opensIn` says.
    package func browserTypedPaletteItem(_ query: String) -> PaletteItem? {
        guard Settings.shared.browserEnabled, BrowserStartView.looksLikeAddress(query), let url = browserURL(fromTyped: query) else { return nil }
        return PaletteItem(
            id: "a.openTyped", group: .action, title: "Open \(BrowserPanel.display(url)) in Browser", subtitle: url.absoluteString, symbol: "globe"
        ) { [weak self] _, _ in self?.openBrowserAddress(url, from: .palette) }
    }

    /// The title bar's phone, beside the globe: the same column, showing
    /// the simulator — read only while it is up.
    @objc package func toggleSimulator(_ sender: Any?) {
        guard let browserItem, Settings.shared.simulatorEnabled else { return }
        if browserItem.isCollapsed || browserColumn?.mode != .simulator {
            showSimulator()
        } else {
            closeBrowser()
        }
    }

    package func showSimulator() {
        guard Settings.shared.simulatorEnabled else { return }
        // Full size: the browser given back first, the column then the simulator's.
        if store.showingOverlay == .browser || browserColumn?.isLent == true {
            browserPageHost.columnBefore = nil
            closeOverlay(.browser)
        }
        browserColumn?.show(.simulator)
        showBrowserColumn()
    }

    func showBrowserColumn() {
        guard let browserItem else { return }
        takeRightSlot(.browser)
        if browserItem.isCollapsed { Motion.shared.setCollapsed(browserItem, false) }
        browserButton.isOpen = true
        browserButton.isSimulator = browserColumn?.mode == .simulator
        browserColumn?.setColumnOpen(true)
        if let tab = store.selected, pendingBrowserPages[tab.id] != nil { _ = browserWorkspace(for: tab) }
        showSelectedBrowser()
    }

    /// Presentation Mode's (BROW-U2): the column shut, whatever it shows,
    /// without giving the slot to what it took it from; what it showed is
    /// the answer, nil when it was shut already.
    package func shutBrowserColumn() -> BrowserColumnController.Mode? {
        guard browserItem?.isCollapsed == false else { return nil }
        let mode = browserColumn?.mode ?? .web
        hideBrowserColumn()
        return mode
    }

    /// …and opened again on what it showed, if that is still switched on.
    package func reopenBrowserColumn(_ mode: BrowserColumnController.Mode) {
        switch mode {
        case .web:
            guard Settings.shared.browserEnabled else { return }
            browserColumn?.show(.web)
            showBrowserColumn()
        case .simulator:
            showSimulator()
        }
    }

    package func closeBrowser() {
        hideBrowserColumn()
        focusSelectedTerminal()
        restoreRightSlot(after: .browser)
    }

    /// The column goes, without saying what takes its place.
    private func hideBrowserColumn() {
        // Its page's inspector closed first, opened again with the column.
        browser?.inspectorPlaceWillChange()
        if zoomedColumn == .browser { setZoomed(nil) }
        browserItem.map { Motion.shared.setCollapsed($0, true) }
        browserButton.isOpen = false
        browserButton.isSimulator = false
        browserColumn?.setColumnOpen(false)
    }

    /// Clears the right-hand slot for `slot`, remembering who had it.
    package func takeRightSlot(_ slot: RightSlot) {
        switch slot {
        case .browser:
            guard diffItem?.isCollapsed == false else { return }
            setRightPaneShown(false, remember: false)
            displacedSlot = .pane
        case .pane:
            guard browserItem?.isCollapsed == false else { return }
            hideBrowserColumn()
            displacedSlot = .browser
        }
    }

    /// `slot` has closed: what it took the slot from comes back.
    package func restoreRightSlot(after slot: RightSlot) {
        let displaced = displacedSlot
        displacedSlot = nil
        switch RightSlot.giveBack(after: slot, displaced: displaced) {
        case .pane: setRightPaneShown(true, remember: false)
        case .browser: showBrowserColumn()
        case nil: break
        }
    }

    /// Opens `url` in `tab`'s browser — the page showing when it is on the
    /// link's site, else that site's page if one is open, else a new one
    /// (`BrowserLinks.placement`, BROW-U5) — and the column comes up when
    /// that tab is the one on screen.
    package func openInBrowser(_ url: URL, for tab: Tab?, newPage: Bool = false, profile: String? = nil) {
        guard Settings.shared.browserEnabled, let tab = tab ?? store.selected, let workspace = browserWorkspace(for: tab) else {
            NSWorkspace.shared.open(url)
            return
        }
        // A profile named: a new page of its own in it.
        let placement: BrowserLinks.Placement =
            newPage || profile != nil ? .new : BrowserLinks.placement(for: url, pages: workspace.pages.map(\.url), active: workspace.activeIndex)
        switch placement {
        case .load(let index):
            workspace.select(index)
            workspace.pages[index].load(url)
        case .show(let index):
            workspace.select(index)
        case .new:
            workspace.newPage(url, profile: profile)
        }
        if tab.id == store.selectedID {
            // A page to look at: the column comes back from the simulator.
            browserColumn?.show(.web)
            showBrowserColumn()
        }
    }

    /// A link from Tab Info or a pane header's port: here or the system's,
    /// as Settings ▸ Browser says.
    package func openLink(_ url: URL, for tab: Tab?) {
        let inside = BrowserLinks.opensInside(url, policy: Settings.shared.browserLinks)
        if let linkRecorder { return linkRecorder(url, inside) }
        if inside {
            openLinkInBrowser(url, for: tab)
        } else {
            NSWorkspace.shared.open(url)
        }
    }

    /// A link in the Pull Request pane — its description, a check's page:
    /// as a port pill's, the browser column or the system's (GIT-U12).
    package func openPullRequestLink(_ url: URL) { openLink(url, for: store.selected) }

    /// What the session file keeps of a tab's browser.
    package func browserPages(of tab: Tab) -> BrowserSavedPages? {
        guard Settings.shared.browserEnabled else { return nil }
        return browserWorkspaces[tab.id]?.savedPages ?? pendingBrowserPages[tab.id]
    }

    /// The tab is closing: its browser and its agents' doors go with it.
    package func forgetBrowser(of tab: Tab) {
        pendingBrowserPages[tab.id] = nil
        tab.terminals.forEach { BrowserBridge.shared.removeConfig(forPane: $0.processTag) }
        guard let workspace = browserWorkspaces.removeValue(forKey: tab.id) else { return }
        // Its kept pages are the window's: they stay, in another tab's browser.
        rehomeKeptPages(from: workspace, leaving: tab)
        if browser?.workspace === workspace { browser?.show(nil, ports: []) }
        workspace.closeAll()
    }

    package func browserSettingsChanged() {
        BrowserBridge.shared.update()
        browserPanelSettingsChanged()
        browserButton.isEnabled = Settings.shared.browserEnabled
        browserButton.isSimulatorEnabled = Settings.shared.simulatorEnabled
        let open = browserItem?.isCollapsed == false
        // The simulator off: the column goes if it was showing it.
        if !Settings.shared.simulatorEnabled, open, browserColumn?.mode == .simulator { closeBrowser() }
        guard !Settings.shared.browserEnabled else { return }
        // Off: the column goes (unless it is the simulator's), and every
        // tab's pages with it.
        if browserItem?.isCollapsed == false, browserColumn?.mode != .simulator { closeBrowser() }
        browser?.show(nil, ports: [])
        // The Browser Page and its pages too.
        closeOverlay(.browser)
        browserPageHost.closeAll()
        pendingKeptBrowserPages = nil
        for (id, workspace) in browserWorkspaces {
            workspace.closeAll()
            browserWorkspaces[id] = nil
        }
    }

    /// Settings ▸ Browser ▸ Reload on save: a save in the editor, or the
    /// checkout changing under an agent, reloads the page showing in the
    /// selected tab's browser — a local one only.
    /// The showing page reloads after a save: its own switch, else the
    /// setting (BROW-G10); only for the files the setting's patterns name.
    package func reloadAfterSave(changed: [String] = []) {
        guard Settings.shared.browserEnabled, let tab = store.selected, let page = browserWorkspaces[tab.id]?.active,
            BrowserReload.reloads(page: page.reloadsOnSave, setting: Settings.shared.browserReloadOnSave),
            BrowserReload.shouldReload(changed: changed, patterns: Settings.shared.browserReloadPatterns),
            let url = page.url, BrowserLinks.isLocal(url) || url.isFileURL, !page.isLoading
        else { return }
        page.reload()
    }

    /// The browser of the tab a pane is in, for an agent in that pane: made
    /// if the tab has none, and the column shown when that tab is the one
    /// on screen — you watch what the agent does.
    package func agentBrowser(forPane tag: String) -> AgentBrowser? {
        guard let tab = store.liveTabs.first(where: { $0.terminals.contains { $0.processTag == tag } }),
            let workspace = browserWorkspace(for: tab)
        else { return nil }
        if tab.id == store.selectedID {
            if browserItem?.isCollapsed == true {
                browserColumn?.show(.web)
                showBrowserColumn()
            }
            if browser?.workspace !== workspace { showSelectedBrowser() }
        }
        return workspace
    }

    /// The toolbar's ✦: the page — address, title, its errors, a screenshot
    /// — to an agent, the selected tab's first.
    package func askAboutPage(_ page: BrowserSession) {
        guard !refusesKeptPage(page) else { return }
        Task { @MainActor [weak self] in
            guard let self else { return }
            var lines = ["Page: \(page.title)", "URL: \(page.url?.absoluteString ?? "(none)")"]
            let problems = page.consoleText(onlyErrors: true, limit: 30)
            if !problems.isEmpty { lines.append("Console errors:\n\(problems)") }
            // For an agent: masked as its own browser_screenshot is.
            // The Browser Page's page masked by the selected tab's, whose agent it goes to.
            let values = Settings.shared.browserAgentScreenshotMasking ? (self.browserWorkspace(holding: page)?.secretValues() ?? []) : nil
            if let shot = try? await page.screenshot(masking: values) {
                let png = shot.png
                if shot.masked { lines.append("Screenshot masking: \(shot.caption); it may miss some.") }
                let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-browser", isDirectory: true)
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let file = folder.appendingPathComponent("page-\(Int(Date().timeIntervalSince1970)).png")
                if (try? png.write(to: file)) != nil { lines.append("Screenshot: \(file.path)") }
            }
            let selected = self.store.selected
            let agents = self.store.tabs.filter { $0.askableAgent != nil }
            let ordered = agents.filter { $0.id == selected?.id } + agents.filter { $0.id != selected?.id }
            self.presentAskAgent(text: lines.joined(separator: "\n\n"), command: nil, folder: selected?.workingDirectory, targets: ordered)
        }
    }

    /// The simulator's ✦: the device, its OS and its screen — masked as
    /// `sim_screenshot` masks — to an agent, the selected tab's first.
    package func askAboutSimulator() {
        Task { @MainActor [weak self] in
            guard let self else { return }
            let selected = self.store.selected
            let scene = SimulatorAgentScene(
                screen: self.browserColumn?.simulator, secretValues: selected.map { ScreenshotMask.secretValues(of: $0) } ?? [],
                production: selected?.kubeBadge?.alert == true)
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-simulator", isDirectory: true)
            guard let text = await SimulatorMCP.brief(scene: scene, masking: Settings.shared.browserAgentScreenshotMasking, folder: folder) else {
                return NSSound.beep()
            }
            let agents = self.store.tabs.filter { $0.askableAgent != nil }
            let ordered = agents.filter { $0.id == selected?.id } + agents.filter { $0.id != selected?.id }
            self.presentAskAgent(text: text, command: nil, folder: selected?.workingDirectory, targets: ordered)
        }
    }

    /// The pane's window's simulator, as an agent's `sim_` tool sees it;
    /// nothing for a pane no window has.
    package static func simulatorAgentScene(pane tag: String?) -> SimulatorAgentScene {
        guard let tag, let (controller, tab) = locate(pane: tag) else { return SimulatorAgentScene() }
        return SimulatorAgentScene(
            screen: controller.browserColumn?.simulator, secretValues: ScreenshotMask.secretValues(of: tab), production: tab.kubeBadge?.alert == true)
    }

    /// Every window's simulator pane.
    package static func simulatorScreens() -> [SimulatorAgentScreen] {
        ((NSApp as NSApplication?)?.windows ?? []).compactMap { ($0.windowController as? TerminalWindowController)?.browserColumn?.simulator }
    }
}
