import AppKit
import Combine
import WebKit

/// A terminal tab's browser: its pages — the browser's own tabs, as
/// Safari's — and which one shows. An agent in the tab acts on the page
/// that shows, and can open, pick and close pages (BrowserMCP).
@MainActor
package final class BrowserWorkspace: ObservableObject {
    package init() {}

    @Published package private(set) var pages: [BrowserSession] = []
    @Published package private(set) var activeIndex = 0
    package var onOpenExternally: ((URL) -> Void)?
    /// Where a new page of its own keeps cookies and storage: the shared
    /// store, or its tab's checkout's (Settings ▸ Browser, BROW-G8) —
    /// asked at each new page, so it follows the tab's checkout. A popup
    /// keeps its opener's. An agent's pages (BrowserMCP) are these pages.
    package var dataStore: () -> WKWebsiteDataStore = { BrowserDataStores.shared }
    /// Its terminal tab's environment's secret values, which a masked
    /// screenshot boxes out wherever the page shows them (`ScreenshotMask`).
    package var secretValues: () -> [String] = { [] }
    /// Its terminal tab is pinned to production: an agent's screenshot is asked first.
    package var productionPinned: () -> Bool = { false }
    /// A page's console error or failed request (Stage 8 (c)): the window
    /// marks the terminal tab.
    package var onProblem: ((BrowserSession, String) -> Void)?
    /// A page's Ask an Agent About This Element… (Stage 8 (d)).
    package var onAskAboutElement: ((BrowserSession) -> Void)?
    /// Where a page's file chooser opens: its terminal tab's checkout or folder (BROW-G1).
    package var fileFolder: () -> URL? = { nil }
    /// A page, its title or its address changed: the strip redraws.
    package let changed = PassthroughSubject<Void, Never>()
    private var pageObservers: [ObjectIdentifier: AnyCancellable] = [:]

    package var active: BrowserSession? { pages.indices.contains(activeIndex) ? pages[activeIndex] : nil }

    /// A new page — after the one showing — loading `url` if given.
    @discardableResult
    package func newPage(_ url: URL? = nil, configuration: WKWebViewConfiguration? = nil, select: Bool = true) -> BrowserSession {
        let page = BrowserSession(configuration: configuration, dataStore: configuration == nil ? dataStore() : nil)
        page.onOpenExternally = { [weak self] in self?.onOpenExternally?($0) }
        page.onProblem = { [weak self, weak page] text in
            guard let self, let page else { return }
            self.onProblem?(page, text)
        }
        page.onAskAboutElement = { [weak self] in self?.onAskAboutElement?($0) }
        page.fileFolder = { [weak self] in self?.fileFolder() }
        // An agent's call holds the page it acts on and those that page
        // opens (`holdAgentGuard`) — never the person's other pages.
        let id = ObjectIdentifier(page)
        if guardHolds > 0, configuration != nil { guardedPages.insert(id) }
        page.agentGuard = { [weak self] url in
            guard let self, self.guardHolds > 0, self.guardedPages.contains(id), let allows = self.guardAllows else { return true }
            return allows(url)
        }
        page.onAgentBlocked = { [weak self] in self?.blocked[id] = $0 }
        page.agentActing = { [weak self] in
            guard let self else { return false }
            return self.guardHolds > 0 && self.guardedPages.contains(id)
        }
        page.onOpenPage = { [weak self] configuration, url in
            // window.open hands the page its URL itself; a plain _blank link
            // has nothing to load until WebKit does.
            self?.newPage(nil, configuration: configuration).webView
        }
        let index = pages.isEmpty ? 0 : min(activeIndex + 1, pages.count)
        pages.insert(page, at: index)
        pageObservers[ObjectIdentifier(page)] = page.$title.combineLatest(page.$url, page.$isLoading)
            .sink { [weak self] _, _, _ in self?.changed.send() }
        if select { activeIndex = index }
        BrowserExtensions.shared.pageOpened(page, in: self)
        if let url { page.load(url) }
        changed.send()
        return page
    }

    package func select(_ index: Int) {
        guard pages.indices.contains(index), index != activeIndex else { return }
        activeIndex = index
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
    }

    /// The addresses of the pages closed last, newest last — ⇧⌘T opens
    /// them again (BROW-U7). Memory only, ten at most.
    package private(set) var closedPages: [URL] = []
    package static let closedLimit = 10

    /// Closes a page; its neighbour shows. The last one closing leaves the
    /// browser empty (its ports to open, an address to type).
    package func close(_ index: Int) {
        guard pages.indices.contains(index) else { return }
        let page = pages.remove(at: index)
        if let url = page.url, url.scheme != "about", url.scheme != "data" {
            closedPages.append(url)
            if closedPages.count > Self.closedLimit { closedPages.removeFirst(closedPages.count - Self.closedLimit) }
        }
        pageObservers[ObjectIdentifier(page)] = nil
        BrowserExtensions.shared.pageClosed(page, in: self)
        page.close()
        if activeIndex >= pages.count { activeIndex = max(0, pages.count - 1) } else if index < activeIndex { activeIndex -= 1 }
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
    }

    package func closeAll() {
        while !pages.isEmpty { close(pages.count - 1) }
    }

    /// Every page but `index`'s closes (each remembered to reopen).
    package func closeOthers(_ index: Int) {
        guard pages.indices.contains(index) else { return }
        let kept = pages[index]
        for other in pages.indices.reversed() where pages[other] !== kept { close(other) }
        select(pages.firstIndex { $0 === kept } ?? 0)
    }

    /// The page at `index` again, beside it, showing.
    @discardableResult
    package func duplicate(_ index: Int) -> BrowserSession? {
        guard pages.indices.contains(index), let url = pages[index].url else { return nil }
        select(index)
        return newPage(url)
    }

    /// The page closed last, open again and showing; nil when none was.
    @discardableResult
    package func reopenClosed() -> BrowserSession? {
        guard let url = closedPages.popLast() else { return nil }
        return newPage(url)
    }

    // MARK: Site data (BROW-G8)

    /// The store the page showing uses — the one new pages would get when
    /// none shows.
    package var activeDataStore: WKWebsiteDataStore { active?.webView.configuration.websiteDataStore ?? dataStore() }

    /// Clear This Site's Data: what the showing page's store keeps for its
    /// host goes — cookies, storage, caches — and the page loads again
    /// without it. Answers how many of WebKit's records went.
    @discardableResult
    package func clearSiteData() async -> Int {
        guard let page = active, let host = page.url?.host, !host.isEmpty else { return 0 }
        let removed = await BrowserDataStores.clearSite(host, in: page.webView.configuration.websiteDataStore)
        page.reload()
        return removed
    }

    /// Clear All Browser Data, once asked: every site's, in the store this
    /// tab's pages use; they load again.
    package func clearAllData() async {
        await BrowserDataStores.clearAll(in: activeDataStore)
        for page in pages where page.url != nil { page.reload() }
    }

    /// What the session file keeps: each page's address and which shows.
    package var savedPages: (urls: [URL], active: Int)? {
        let urls = pages.compactMap { $0.url.flatMap { $0.isFileURL || $0.scheme == "about" || $0.scheme == "data" ? nil : $0 } }
        return urls.isEmpty ? nil : (urls, min(activeIndex, urls.count - 1))
    }

    /// The page an agent's call is about: the one showing, made if none.
    private var current: BrowserSession { active ?? newPage() }

    /// An agent's guard (P11, `AgentBrowser.holdAgentGuard`): what it
    /// allows, how many calls hold it, the pages it holds, what it stopped.
    private var guardAllows: ((URL) -> Bool)?
    private var guardHolds = 0
    private var guardedPages: Set<ObjectIdentifier> = []
    /// What the guard stopped, by page: a call takes the page it acts on's.
    private var blocked: [ObjectIdentifier: BlockedNavigation] = [:]
}

extension BrowserWorkspace: AgentBrowser {
    package func navigate(_ url: URL, timeout: TimeInterval) async throws { try await current.navigate(url, timeout: timeout) }
    package func snapshot() async throws -> String { try await current.snapshot() }
    package func click(ref: String) async throws { try await current.click(ref: ref) }
    package func type(ref: String, text: String, submit: Bool) async throws { try await current.type(ref: ref, text: text, submit: submit) }
    package func evaluate(_ script: String) async throws -> String { try await current.evaluate(script) }
    package func press(key: String, ref: String?) async throws { try await current.press(key: key, ref: ref) }
    package func waitFor(text: String?, selector: String?, timeout: TimeInterval) async throws -> Bool {
        try await current.waitFor(text: text, selector: selector, timeout: timeout)
    }
    package func screenshot(masked: Bool) async throws -> PageScreenshot {
        try await current.screenshot(masking: masked ? secretValues() : nil)
    }
    package var isProductionPinned: Bool { productionPinned() }
    package func consoleText(onlyErrors: Bool, limit: Int) -> String { active?.consoleText(onlyErrors: onlyErrors, limit: limit) ?? "" }
    package func goBack() { active?.goBack() }
    package func reload() { active?.reload() }
    package func waitForLoad(timeout: TimeInterval) async throws { try await active?.waitForLoad(timeout: timeout) }

    package func tabsDescription(showing: (URL) -> String) -> String {
        guard !pages.isEmpty else { return "No pages open." }
        return pages.enumerated().map { index, page in
            "\(index == activeIndex ? "*" : " ") [\(index)] \(page.title.isEmpty ? "(untitled)" : page.title) — \(page.url.map(showing) ?? "about:blank")"
        }.joined(separator: "\n")
    }

    package func url(ofTab index: Int) -> URL? { pages.indices.contains(index) ? pages[index].url : nil }

    package func openTab(_ url: URL?, timeout: TimeInterval) async throws {
        let page = newPage()
        // Made inside an agent's call: held as the page it acts on, a redirect from its first load too.
        if guardHolds > 0 { guardedPages.insert(ObjectIdentifier(page)) }
        if let url { try await page.navigate(url, timeout: timeout) }
    }

    package func selectTab(_ index: Int) throws {
        guard pages.indices.contains(index) else { throw BrowserError.noTab(index) }
        select(index)
    }

    package func closeTab(_ index: Int) throws {
        guard pages.indices.contains(index) else { throw BrowserError.noTab(index) }
        close(index)
    }

    package var currentURL: URL? { active?.webView.url ?? active?.url }

    package func networkLog(ofTab index: Int?) -> BrowserNetworkReading? {
        let page: BrowserSession?
        if let index { page = pages.indices.contains(index) ? pages[index] : nil } else { page = active }
        guard let page else { return nil }
        return BrowserNetworkReading(
            log: page.network.log, available: page.network.isAvailable, url: page.webView.url ?? page.url,
            byScript: page.network.source == .script)
    }

    package func takeBlockedNavigation() -> BlockedNavigation? {
        // The page the call acts on (a page it opened shows, so is this one too).
        guard let page = active else { return nil }
        return blocked.removeValue(forKey: ObjectIdentifier(page))
    }

    package func holdAgentGuard(_ allows: @escaping (URL) -> Bool) {
        // A new hold over none: what an earlier one stopped after its call is stale.
        if guardHolds == 0 {
            blocked = [:]
            guardedPages = []
        }
        guardHolds += 1
        guardAllows = allows
        guardedPages.insert(ObjectIdentifier(current))
    }

    package func releaseAgentGuard(after seconds: TimeInterval) {
        guard seconds > 0 else { return endGuardHold() }
        Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
            self?.endGuardHold()
        }
    }

    private func endGuardHold() {
        guardHolds = max(0, guardHolds - 1)
        guard guardHolds == 0 else { return }
        guardAllows = nil
        guardedPages = []
    }

    package func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws {
        let page = pages.first { ObjectIdentifier($0) == blocked.page } ?? current
        // Not the person's load: what it does next is held as the step's was.
        page.loadAsPage(blocked.url)
        try await page.waitForLoad(timeout: timeout)
    }
}
