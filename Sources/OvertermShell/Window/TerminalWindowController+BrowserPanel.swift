import AppKit
import Combine

/// The rail's Browser panel (browser Stage 4; docs/design/browser/analysis.md,
/// 4.3, 4.5): one list of everything this window can show in a browser. Its
/// rows come from what the window already holds — the Browser Page's and the
/// tabs' workspaces, the selected tab's ports, containers' and forwards'
/// (`Tab.ports`, `containerPorts`, `forwardPorts`), the simulator's device,
/// the address book — and are built only while it is the panel on screen:
/// nothing asks git, `docker` or a cluster for it.
extension TerminalWindowController {
    package func wireBrowserPanel() {
        browserPanel.gather = { [weak self] in self?.browserPanelInputs() ?? BrowserPanel.Inputs() }
        sidebarPanel.$panel
            .sink { [weak self] panel in DispatchQueue.main.async { self?.updateBrowserPanelVisibility(panel: panel) } }
            .store(in: &cancellables)
        // Any page anywhere opened, closed, loaded or renamed; a tab came or
        // went; the address book changed: built again, if it shows.
        BrowserWorkspace.anyChanged
            .sink { [weak self] in self?.browserPanel.setNeedsRebuild() }
            .store(in: &cancellables)
        store.$tabs
            .sink { [weak self] _ in self?.browserPanel.setNeedsRebuild() }
            .store(in: &cancellables)
        BrowserAddressStore.shared.$book
            .dropFirst()
            .sink { [weak self] _ in self?.browserPanel.setNeedsRebuild() }
            .store(in: &cancellables)
        // A profile chosen, added or deleted: listed again.
        BrowserProfileState.shared.objectWillChange
            .sink { [weak self] _ in DispatchQueue.main.async { self?.browserPanel.setNeedsRebuild() } }
            .store(in: &cancellables)
        store.$selectedID
            .sink { [weak self] _ in
                // @Published fires before the value lands.
                DispatchQueue.main.async { self?.followBrowserPanelTab() }
            }
            .store(in: &cancellables)
        // History in the tabs' place: the row has the pages again.
        browserPanel.$showingHistory
            .dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.updateBrowserPanelVisibility() } }
            .store(in: &cancellables)
        updateBrowserPanelVisibility()
    }

    /// The selected tab's servers, followed while it is selected.
    private func followBrowserPanelTab() {
        browserPanel.setNeedsRebuild()
        guard let tab = store.selected else {
            browserPanelTabObserver = nil
            return
        }
        browserPanelTabObserver = tab.$ports.combineLatest(tab.$containerPorts, tab.$forwardPorts)
            .dropFirst()
            .sink { [weak self] _, _, _ in self?.browserPanel.setNeedsRebuild() }
    }

    /// On screen: the sidebar open on the panel, the browser on.
    package func updateBrowserPanelVisibility(panel: SidebarPanel? = nil) {
        let shown = sidebarPanelOnScreen && (panel ?? sidebarPanel.panel) == .browser && Settings.shared.browserEnabled
        if browserPanel.panelVisible != shown { browserPanel.panelVisible = shown }
        // The vertical tabs on screen: full size, the row may leave the pages to them.
        browser?.tabsPanelOnScreen = shown && !browserPanel.showingHistory
    }

    /// The full size came or went (daily driver): the panel's vertical
    /// tabs listed or not (`browser.tabLayout`).
    package func browserSizeChangedForPanel() {
        browserPanel.setNeedsRebuild()
        updateBrowserPanelVisibility()
    }

    /// View ▸ Browser Panel (`browser.panel`, no key by default): the sidebar, on it.
    @objc package func showBrowserPanel(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if hidesShownPanel(.browser, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .browser
        updateBrowserPanelVisibility(panel: .browser)
    }

    /// View ▸ Browser History (`browser.history`, ⌘Y): the panel, on its History.
    @objc package func showBrowserHistory(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        openSidebarPanel()
        sidebarPanel.panel = .browser
        browserPanel.showingHistory = true
        updateBrowserPanelVisibility(panel: .browser)
    }

    /// Browser off: the panel gives way to Files.
    package func browserPanelSettingsChanged() {
        if !Settings.shared.browserEnabled, sidebarPanel.panel == .browser { sidebarPanel.panel = .files }
        sidebarPanel.objectWillChange.send()
        updateBrowserPanelVisibility()
        browserPanel.setNeedsRebuild()
    }

    // MARK: The rows' facts

    /// What the window holds now, for the panel's rows. Reads nothing.
    package func browserPanelInputs() -> BrowserPanel.Inputs {
        var inputs = BrowserPanel.Inputs()
        inputs.book = BrowserAddressStore.shared.book
        if let workspace = browserPageHost.workspace {
            inputs.windowPages = workspace.pages.map(Self.panelPage)
            inputs.windowActive = workspace.activeIndex
        } else if let waiting = browserPageHost.pending?.restorable {
            inputs.windowPages = waiting.urls.map { BrowserPanel.Page(title: "", url: $0) }
            inputs.windowActive = waiting.active
        }
        let selected = store.selected
        inputs.thisTab = selected.flatMap(browserPanelPages)
        if let selected, let root = selected.checkoutSource?.root.standardizedFileURL {
            inputs.otherTabs = store.tabs.filter { $0 !== selected && $0.checkoutSource?.root.standardizedFileURL == root }
                .compactMap(browserPanelPages)
        }
        if let selected {
            inputs.servers = Self.browserServers(of: selected)
            inputs.checkout = selected.checkoutSource?.root.lastPathComponent
        }
        inputs.showAgentServers = Settings.shared.browserServersShowAgents
        inputs.profileFilter = BrowserProfileState.shared.currentFilter
        inputs.newPageProfile = BrowserProfileState.shared.currentNewPageProfile
        inputs.verticalTabs = Settings.shared.browserTabLayout.verticalTabs(fullSize: isBrowserFullSize)
        if Settings.shared.simulatorEnabled {
            let device = browserColumn?.simulator.selected
            inputs.simulator = .init(device: device?.name, booted: device?.isBooted ?? false)
        }
        return inputs
    }

    /// A tab's listeners, its containers' and its forwards' as servers.
    package static func browserServers(of tab: Tab) -> [BrowserPanel.Server] {
        (tab.ports + tab.containerPorts + tab.forwardPorts).compactMap(BrowserServers.server(of:))
    }

    private static func panelPage(_ page: BrowserSession) -> BrowserPanel.Page {
        BrowserPanel.Page(
            title: page.shownTitle, url: page.url, isPrivate: page.isPrivate, problems: page.unseenProblems, isLocked: page.isKept, profile: page.profile,
            isTabPinned: page.isPinned, isSuspended: page.isSuspended)
    }

    /// A tab's pages: its workspace's, or those waiting from the session; nil when none.
    private func browserPanelPages(of tab: Tab) -> BrowserPanel.TabPages? {
        if let workspace = browserWorkspaces[tab.id] {
            guard !workspace.pages.isEmpty else { return tab === store.selected ? .init(id: tab.id, title: tab.title, pages: [], active: 0) : nil }
            return .init(id: tab.id, title: tab.title, pages: workspace.pages.map(Self.panelPage), active: workspace.activeIndex)
        }
        if let waiting = pendingBrowserPages[tab.id] {
            return .init(
                id: tab.id, title: tab.title, pages: waiting.urls.indices.map { BrowserPanel.Page(title: waiting.mark(at: $0).title ?? "", url: waiting.urls[$0]) },
                active: waiting.active)
        }
        return tab === store.selected ? .init(id: tab.id, title: tab.title, pages: [], active: 0) : nil
    }

    // MARK: What its rows do

    package var browserPanelActions: BrowserPanelActions {
        var actions = BrowserPanelActions()
        actions.open = { [weak self] row, other in self?.openBrowserPanelRow(row, other: other) }
        actions.openIn = { [weak self] row, size in self?.openBrowserPanelRow(row, size: size) }
        actions.chooseSize = { [weak self] size in self?.chooseBrowserSize(size) }
        actions.openInSafari = { [weak self] url in
            Task { @MainActor in
                if let problem = await BrowserOpenIn.open(url, in: .safari) { self?.developAlert("Not opened in Safari", problem) }
            }
        }
        actions.pin = { url, title, profile in BrowserAddressStore.shared.pin(url, title: title, profile: profile) }
        actions.unpin = { url, profile in BrowserAddressStore.shared.unpin(url, profile: profile) }
        actions.openInProfile = { [weak self] row, profile in
            guard let self, let url = row.url else { return }
            self.openBrowser(url, size: Settings.shared.browserOpenSize(for: .panel, fullOpen: self.isBrowserFullOpen), profile: profile)
        }
        actions.openHistory = { [weak self] url, profile, size, other in
            guard let self else { return }
            let size = size ?? Settings.shared.browserOpenSize(for: .panel, fullOpen: self.isBrowserFullOpen, other: other)
            self.openBrowser(url, size: size, profile: BrowserProfiles.resolve(profile, in: Settings.shared.browserProfiles))
        }
        actions.deleteHistorySite = { host, profile in
            let filter = BrowserProfileState.shared.currentFilter
            BrowserHistoryService.shared.deleteSite(host, profile: filter == nil ? nil : profile)
        }
        actions.chooseProfile = { id in
            if let id { BrowserProfileState.shared.choose(id) } else { BrowserProfileState.shared.showAll() }
        }
        actions.close = { [weak self] in self?.closeBrowserPanelPage($0) }
        actions.moveTitle = { [weak self] row in self?.browserPanelPage(row).flatMap { self?.browserMove(for: $0)?.title } }
        actions.move = { [weak self] row in
            guard let self, let page = self.browserPanelPage(row) else { return }
            self.moveBrowserPage(page)
        }
        actions.newPage = { [weak self] other in self?.openBrowserPanelNewPage(isPrivate: false, other: other) }
        actions.newPrivatePage = { [weak self] in self?.openBrowserPanelNewPage(isPrivate: true, other: false) }
        actions.openSettings = { [weak self] in self?.openSettings(.browser) }
        actions.tabMenu = { [weak self] row in self?.browserVerticalTabMenu(row) }
        actions.moveTab = { [weak self] row, to in self?.moveBrowserVerticalTab(row, to: to) }
        actions.closeTab = { [weak self] row in self?.closeBrowserVerticalTab(row) }
        actions.toggleLock = { [weak self] row in
            guard let self, let page = self.browserPanelPage(row), self.keepState(of: page) != nil else { return NSSound.beep() }
            self.setBrowserPageKept(page, !page.isKept)
        }
        actions.openTyped = { [weak self] typed, other in
            guard let self else { return }
            guard let url = self.browserURL(fromTyped: typed) else { return NSSound.beep() }
            self.openBrowserAddress(url, from: .panel, other: other)
        }
        return actions
    }

    /// What was typed — in the panel, ⌘K, the address — as an address: a
    /// bare port the selected tab's server on it, else a URL, else a search
    /// with `browser.searchEngine`.
    package func browserURL(fromTyped typed: String) -> URL? {
        if let tab = store.selected {
            let servers = Self.browserServers(of: tab)
            if let port = BrowserStartView.server(forTyped: typed, ports: servers.map(\.port)), let server = servers.first(where: { $0.port == port }) {
                return server.url
            }
        }
        return BrowserLinks.url(fromTyped: typed, engine: Settings.shared.browserSearchEngine)
    }

    /// A row pressed: in the size `browser.opensIn` says — the full size
    /// while it is in the strip —, the other with ⌥ (`BrowserOpening`).
    package func openBrowserPanelRow(_ row: BrowserPanel.Row, other: Bool = false) {
        openBrowserPanelRow(row, size: Settings.shared.browserOpenSize(for: .panel, fullOpen: isBrowserFullOpen, other: other))
    }

    /// A row in `size`: its menu's Open Full Size and Open Beside.
    package func openBrowserPanelRow(_ row: BrowserPanel.Row, size: BrowserOpening.Size) {
        switch row.target {
        case .windowPage(let index):
            showBrowserPage()
            browserPageHost.workspace?.select(index)
        case .tabPage(let id, let index):
            guard let tab = store.tabs.first(where: { $0.id == id }) else { return }
            if store.selectedID != id { store.select(tab) }
            guard let workspace = browserWorkspace(for: tab) else { return }
            if workspace.pages.indices.contains(index) { workspace.select(index) }
            showBrowser(size)
        case .address(let url):
            openBrowser(url, size: size)
        case .simulator:
            if store.showingOverlay != nil { hideOverlay() }
            showSimulator()
        case .closed(let entry):
            guard let url = URL(string: entry.url) else { return }
            BrowserAddressStore.shared.reopened(entry)
            openBrowser(url, size: size, profile: BrowserProfiles.resolve(entry.profile, in: Settings.shared.browserProfiles))
        }
    }

    /// A new-page view's button opened its page: the browser in the size
    /// asked for, or `browser.opensIn`'s — the one it shows in if that is
    /// full size, never shrunk by the setting.
    package func browserStartItemOpened(size: BrowserOpening.Size?, other: Bool) {
        let here: BrowserOpening.Size = isBrowserFullSize ? .full : .beside
        let wanted = size ?? Settings.shared.browserOpenSize(for: .newPageView, fullOpen: here == .full, other: other)
        if wanted != here { showBrowser(wanted) }
    }

    /// Whether the full size is in the window's strip, shown or not.
    package var isBrowserFullOpen: Bool { store.openOverlays.contains(.browser) }

    /// The browser in `size`, on the page it shows — the panel's ⋯ and a
    /// page row's: full size, or beside the terminal (from full size, the
    /// same pages moved back beside).
    package func showBrowser(_ size: BrowserOpening.Size) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        switch size {
        case .full:
            showBrowserPage()
        case .beside:
            if store.showingOverlay == .browser { return toggleBrowserSize() }
            if store.showingOverlay != nil { hideOverlay() }
            if browserItem?.isCollapsed != false || browserColumn?.mode != .web {
                browserColumn?.show(.web)
                showBrowserColumn()
            } else {
                showSelectedBrowser()
            }
        }
    }

    /// ⋯ ▸ Browser Opens (the panel's, the browser's own): `browser.opensIn`
    /// set to `size`, and the browser showing now moved to it — full size ↔
    /// beside the terminal (`BrowserOpening.choose`). With none showing,
    /// only where the next page opens changes.
    package func chooseBrowserSize(_ size: BrowserOpening.Size) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        let besideShows = browserItem?.isCollapsed == false && browserColumn?.mode == .web
        let showing: BrowserOpening.Size? = isBrowserFullSize ? .full : besideShows ? .beside : nil
        let choice = BrowserOpening.choose(size, showing: showing, fullOpen: isBrowserFullOpen)
        Settings.shared.set("browser.opensIn", .string(choice.opensIn.rawValue))
        if choice.closeFull { closeOverlay(.browser) }
        if let move = choice.move { showBrowser(move) }
    }

    /// A page at `url` in `size` — in `profile`'s store if named, else the one new pages open in.
    package func openBrowser(_ url: URL, size: BrowserOpening.Size, profile: String? = nil) {
        switch size {
        case .full: showBrowserPage(url, profile: profile)
        case .beside: openBrowserBeside(url, profile: profile)
        }
    }

    /// A server, a saved or a typed address: where `browser.opensIn` says
    /// for `source`, the other size with ⌥.
    package func openBrowserAddress(_ url: URL, from source: BrowserOpening.Source = .panel, other: Bool = false) {
        openBrowser(url, size: Settings.shared.browserOpenSize(for: source, fullOpen: isBrowserFullOpen, other: other))
    }

    /// A link from a terminal, Tab Info or a port pill, for `tab`: the
    /// selected tab's in the size `browser.linksOpenIn` says; another tab's
    /// in its own browser, as before.
    package func openLinkInBrowser(_ url: URL, for tab: Tab?) {
        guard let tab, tab === store.selected else { return openInBrowser(url, for: tab) }
        openBrowser(url, size: Settings.shared.browserOpenSize(for: .terminalLink, fullOpen: isBrowserFullOpen))
    }

    /// Beside the terminal, in the selected tab's browser — over a page showing, the terminal first.
    package func openBrowserBeside(_ url: URL, profile: String? = nil) {
        if store.showingOverlay != nil { hideOverlay() }
        openInBrowser(url, for: store.selected, newPage: true, profile: profile)
    }

    /// The header's New Page and New Private Page: where `browser.opensIn` says, the other size with ⌥.
    private func openBrowserPanelNewPage(isPrivate: Bool, other: Bool) {
        switch Settings.shared.browserOpenSize(for: .panel, fullOpen: isBrowserFullOpen, other: other) {
        case .full:
            showBrowserPage(isPrivate: isPrivate)
            if !isPrivate { browserPageHost.controller?.newPage() }
            browserPageHost.controller?.focusAddress()
        case .beside:
            if store.showingOverlay == .browser { toggleBrowserSize() } else if store.showingOverlay != nil { hideOverlay() }
            if isPrivate { return newPrivateBrowserPage(nil) }
            guard let tab = store.selected, let workspace = browserWorkspace(for: tab) else { return }
            workspace.newPage()
            focusBrowserAddress(nil)
        }
    }

    /// A page row's page, made: the Browser Page's, or the selected tab's —
    /// another tab's isn't moved from here (it goes to the Browser Page
    /// from its own tab).
    package func browserPanelPage(_ row: BrowserPanel.Row) -> BrowserSession? {
        switch row.target {
        case .windowPage(let index):
            guard let workspace = browserPageHost.workspace, workspace.pages.indices.contains(index) else { return nil }
            return workspace.pages[index]
        case .tabPage(let id, let index):
            guard id == store.selectedID, let workspace = browserWorkspaces[id], workspace.pages.indices.contains(index) else { return nil }
            return workspace.pages[index]
        default:
            return nil
        }
    }

    /// A page row's Close.
    private func closeBrowserPanelPage(_ row: BrowserPanel.Row) {
        switch row.target {
        case .windowPage(let index):
            browserPageHost.workspace?.close(index)
        case .tabPage(let id, let index):
            guard let tab = store.tabs.first(where: { $0.id == id }), let workspace = browserWorkspace(for: tab) else { return }
            workspace.close(index)
        default:
            break
        }
    }

    // MARK: The vertical tabs (daily driver)

    /// A vertical tab's page in the browser showing: the selected tab's, at its index.
    private func browserVerticalTab(_ row: BrowserPanel.Row) -> (BrowserViewController, Int)? {
        guard case .tabPage(let id, let index) = row.target, id == store.selectedID, let browser, let workspace = browser.workspace,
            workspace === browserWorkspaces[id], workspace.pages.indices.contains(index)
        else { return nil }
        return (browser, index)
    }

    /// A vertical tab right-clicked: the row's own page-tab menu, then the
    /// other size and the other profiles.
    package func browserVerticalTabMenu(_ row: BrowserPanel.Row) -> NSMenu? {
        guard let (browser, index) = browserVerticalTab(row), let menu = browser.tabMenu(for: index) else { return nil }
        let page = browser.workspace?.pages[index]
        menu.addItem(.separator())
        let beside = ClosureMenuItem(BrowserOpening.Size.beside.openTitle) { [weak self] in
            browser.workspace?.select(index)
            self?.showBrowser(.beside)
        }
        beside.identifier = NSUserInterfaceItemIdentifier("browserTabOpenBeside")
        menu.addItem(beside)
        let profiles = Settings.shared.browserProfiles
        if let page, let url = page.url, !page.isPrivate, BrowserProfiles.showsProfiles(profiles) {
            for profile in profiles where profile.id != page.profile {
                let item = ClosureMenuItem("Open in \(profile.name)") { [weak self] in self?.openBrowser(url, size: .full, profile: profile.id) }
                item.identifier = NSUserInterfaceItemIdentifier("browserTabOpenInProfile-\(profile.id)")
                menu.addItem(item)
            }
        }
        return menu
    }

    /// A vertical tab dropped at `to`: the workspace's order — the row's too.
    package func moveBrowserVerticalTab(_ row: BrowserPanel.Row, to: Int) {
        guard let (browser, index) = browserVerticalTab(row) else { return }
        browser.workspace?.move(from: index, to: to)
    }

    /// A vertical tab's ×, middle-click or ⌫: closed, unless pinned — a
    /// pinned page stays open, said in the page's foot (`closePage`).
    package func closeBrowserVerticalTab(_ row: BrowserPanel.Row) {
        guard let (browser, index) = browserVerticalTab(row) else { return NSSound.beep() }
        browser.closePage(index)
    }

    /// The vertical tabs' keys while the sidebar has the keyboard (A11Y-U2):
    /// ↑↓ (k j) walk them from the one showing, ↩ shows the one stood on,
    /// ⌫ closes it, `m` its menu. False when the panel lists no tabs, or the
    /// key isn't one of these: the sidebar's own keys go on.
    package func browserPanelKey(_ event: NSEvent) -> Bool {
        let rows = browserPanel.rows(.tabs)
        guard !rows.isEmpty, !browserPanel.showingHistory else { return false }
        let keyed = rows.first { $0.id == browserPanel.tabKey }
        if event.keyCode == 51 {
            guard let keyed else {
                NSSound.beep()
                return true
            }
            closeBrowserVerticalTab(keyed)
            return true
        }
        guard let key = SidebarKey(event) else { return false }
        switch key {
        case .down, .up:
            let from = keyed?.id ?? rows.first(where: \.isShowing)?.id
            browserPanel.tabKey = SidebarKeyList.move(from: from, by: key == .down ? 1 : -1, in: rows.map(\.id))
        case .open:
            guard let keyed else { return false }
            openBrowserPanelRow(keyed, size: .full)
        case .menu:
            guard let keyed, let menu = browserVerticalTabMenu(keyed) else {
                NSSound.beep()
                return true
            }
            if let recorder = sidebarMenuRecorder { return recorder(menu.items.filter { !$0.isSeparatorItem }.map(\.title)) }
            if let view = sidebarKeyTarget?() { menu.popUp(positioning: nil, at: NSPoint(x: 24, y: view.bounds.maxY - 24), in: view) }
        default:
            return false
        }
        return true
    }
}
