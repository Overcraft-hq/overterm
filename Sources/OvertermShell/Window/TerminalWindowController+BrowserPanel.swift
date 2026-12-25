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
        store.$selectedID
            .sink { [weak self] _ in
                // @Published fires before the value lands.
                DispatchQueue.main.async { self?.followBrowserPanelTab() }
            }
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
    }

    /// View ▸ Browser Panel (`browser.panel`, no key by default): the sidebar, on it.
    @objc package func showBrowserPanel(_ sender: Any?) {
        guard Settings.shared.browserEnabled else { return NSSound.beep() }
        if hidesShownPanel(.browser, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .browser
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
        BrowserPanel.Page(title: page.shownTitle, url: page.url, isPrivate: page.isPrivate, problems: page.unseenProblems, isLocked: page.isKept)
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
        actions.open = { [weak self] in self?.openBrowserPanelRow($0) }
        actions.openInBrowserPage = { [weak self] in self?.showBrowserPage($0) }
        actions.openInSafari = { [weak self] url in
            Task { @MainActor in
                if let problem = await BrowserOpenIn.open(url, in: .safari) { self?.developAlert("Not opened in Safari", problem) }
            }
        }
        actions.pin = { url, title in BrowserAddressStore.shared.pin(url, title: title) }
        actions.unpin = { BrowserAddressStore.shared.unpin($0) }
        actions.close = { [weak self] in self?.closeBrowserPanelPage($0) }
        actions.moveTitle = { [weak self] row in self?.browserPanelPage(row).flatMap { self?.browserMove(for: $0)?.title } }
        actions.move = { [weak self] row in
            guard let self, let page = self.browserPanelPage(row) else { return }
            self.moveBrowserPage(page)
        }
        actions.newPage = { [weak self] in self?.openBrowserPanelNewPage(isPrivate: false) }
        actions.newPrivatePage = { [weak self] in self?.openBrowserPanelNewPage(isPrivate: true) }
        actions.openSettings = { [weak self] in self?.openSettings(.browser) }
        actions.openTyped = { [weak self] typed in
            guard let self else { return }
            guard let url = self.browserURL(fromTyped: typed) else { return NSSound.beep() }
            self.openBrowserAddress(url)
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

    /// A row pressed: its own place.
    package func openBrowserPanelRow(_ row: BrowserPanel.Row) {
        switch row.target {
        case .windowPage(let index):
            showBrowserPage()
            browserPageHost.workspace?.select(index)
        case .tabPage(let id, let index):
            guard let tab = store.tabs.first(where: { $0.id == id }) else { return }
            if store.selectedID != id { store.select(tab) }
            guard let workspace = browserWorkspace(for: tab) else { return }
            if workspace.pages.indices.contains(index) { workspace.select(index) }
            if store.showingOverlay != nil { hideOverlay() }
            if browserItem?.isCollapsed != false || browserColumn?.mode != .web {
                browserColumn?.show(.web)
                toggleBrowser(nil)
            } else {
                showSelectedBrowser()
            }
        case .address(let url):
            openBrowserAddress(url)
        case .simulator:
            if store.showingOverlay != nil { hideOverlay() }
            showSimulator()
        case .closed(let entry):
            guard let url = URL(string: entry.url) else { return }
            BrowserAddressStore.shared.reopened(entry)
            switch entry.place {
            case .browserPage: showBrowserPage(url)
            case .tab: openBrowserBeside(url)
            }
        }
    }

    /// A server, a pinned or a typed address: where `browser.opensIn` says.
    package func openBrowserAddress(_ url: URL) {
        switch Settings.shared.browserOpensIn {
        case .column: openBrowserBeside(url)
        case .page: showBrowserPage(url)
        }
    }

    /// Beside the terminal, in the selected tab's browser — over a page showing, the terminal first.
    private func openBrowserBeside(_ url: URL) {
        if store.showingOverlay != nil { hideOverlay() }
        openInBrowser(url, for: store.selected, newPage: true)
    }

    /// The header's New Page and New Private Page: where `browser.opensIn` says.
    private func openBrowserPanelNewPage(isPrivate: Bool) {
        switch Settings.shared.browserOpensIn {
        case .page:
            showBrowserPage(isPrivate: isPrivate)
            if !isPrivate { browserPageHost.controller?.newPage() }
            browserPageHost.controller?.focusAddress()
        case .column:
            if store.showingOverlay != nil, store.showingOverlay != .browser { hideOverlay() }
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
}
