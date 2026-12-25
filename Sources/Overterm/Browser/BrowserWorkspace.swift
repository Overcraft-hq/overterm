import AppKit
import Combine
import WebKit

/// A terminal tab's browser: its pages — the browser's own tabs, as
/// Safari's — and which one shows. An agent in the tab acts on the page
/// that shows, and can open, pick and close pages (BrowserMCP).
@MainActor
package final class BrowserWorkspace: ObservableObject {
    /// Every workspace as it is made — a tab's and the window's Browser
    /// Page's alike (neither knows which it is): where a host that follows
    /// them all (web extensions, Stage 10) hears of each.
    package static var onMake: (@MainActor (BrowserWorkspace) -> Void)?
    /// Every workspace alive, every window's: what a profile's deletion
    /// closes its pages in.
    package static let every = NSHashTable<BrowserWorkspace>.weakObjects()

    /// Closes every page of `profile` here, the session's way — nothing to
    /// Recently Closed. Answers how many closed.
    @discardableResult
    package func closePages(ofProfile profile: String) -> Int {
        let doomed = pages.indices.filter { pages[$0].profile == profile }
        for index in doomed.reversed() { remove(index, told: false) }
        return doomed.count
    }

    package init() {
        Self.every.add(self)
        Self.onMake?(self)
        changedRelay = changed.sink { Self.anyChanged.send() }
    }

    /// Any workspace's `changed`, every window's: what the rail's Browser
    /// panel redraws on while it is on screen (Stage 4) — it subscribes to
    /// no workspace of its own.
    package static let anyChanged = PassthroughSubject<Void, Never>()
    private var changedRelay: AnyCancellable?
    /// A page (never a private one) finished loading an address: the
    /// address book's recent visits (Stage 4).
    package var onVisited: ((URL, String, String) -> Void)?
    /// A page (never a private one) closed by a person or an agent — not by
    /// the tab or window going: the panel's Recently Closed (Stage 4).
    package var onPageClosed: ((URL, String, String) -> Void)?
    /// The last visit told of each page, so a title redrawn tells nothing twice.
    private var lastVisit: [ObjectIdentifier: String] = [:]

    @Published package private(set) var pages: [BrowserSession] = []
    @Published package private(set) var activeIndex = 0
    package var onOpenExternally: ((URL) -> Void)?
    /// Where a new page of its own keeps cookies and storage: the shared
    /// store, or its tab's checkout's (Settings ▸ Browser, BROW-G8) —
    /// asked at each new page, so it follows the tab's checkout. A popup
    /// keeps its opener's. An agent's pages (BrowserMCP) are these pages.
    package var dataStore: () -> WKWebsiteDataStore = { BrowserDataStores.shared }
    /// The profile a person's new page opens in (`BrowserProfileState`).
    package var newPageProfile: () -> String = { BrowserProfile.defaultID }
    /// The profile a page an agent's tool opens uses (`browser.agentProfile`):
    /// asked with the profile of the page showing, if any.
    package var agentProfile: (String?) -> String = { $0 ?? BrowserProfile.defaultID }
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
    /// An element picked in a page's pick mode (`BrowserElementPicker`).
    package var onElementPicked: ((BrowserSession, BrowserElementPicker.Pick) -> Void)?
    /// Where a page's file chooser opens: its terminal tab's checkout or folder (BROW-G1).
    package var fileFolder: () -> URL? = { nil }
    /// A page, its title or its address changed: the strip redraws.
    package let changed = PassthroughSubject<Void, Never>()
    private var pageObservers: [ObjectIdentifier: [AnyCancellable]] = [:]

    package var active: BrowserSession? { pages.indices.contains(activeIndex) ? pages[activeIndex] : nil }

    /// A new page — after the one showing — loading `url` if given.
    @discardableResult
    package func newPage(
        _ url: URL? = nil, configuration: WKWebViewConfiguration? = nil, select: Bool = true, isPrivate: Bool = false, origin: BrowserAccess.Origin = .tab,
        profile: String? = nil
    ) -> BrowserSession {
        // Its profile as given (a popup's opener's, a session's), else an
        // agent's as `browser.agentProfile` says, else the person's choice.
        let profile = profile ?? (origin == .agent ? agentProfile(active?.profile) : newPageProfile())
        let store = configuration == nil && !isPrivate ? BrowserDataStores.store(profile: profile, defaultStore: dataStore) : nil
        let page = BrowserSession(configuration: configuration, dataStore: store, isPrivate: isPrivate, profile: profile)
        // An agent's call holds the page it acts on and those that page
        // opens (`holdAgentGuard`) — never the person's other pages.
        if guardHolds > 0, configuration != nil { guardedPages.insert(ObjectIdentifier(page)) }
        insert(page, select: select)
        // What it starts as — ✦ or 🔒 — the window's to say (`browser.newPageAccess`);
        // a session's pages come back as they were.
        // The origin as given: an agent's only from its own tool or a page
        // its call drives, never inferred from a hold on another page.
        if !restoring { onNewPage?(page, origin) }
        if select { wakeActive() }
        if let url { page.load(url) }
        changed.send()
        return page
    }

    /// A page made here, and where it came from: the window locks it, or
    /// marks it to ask, as `browser.newPageAccess` says (browser UX).
    package var onNewPage: ((BrowserSession, BrowserAccess.Origin) -> Void)?
    /// A session's pages being made again: no new page's rule applies.
    private var restoring = false

    /// `page` made one of this workspace's: what it tells goes to this
    /// workspace, it goes after the one showing — after the kept and pinned
    /// ones, or last of them if it is pinned or kept itself.
    private func insert(_ page: BrowserSession, select: Bool) {
        wire(page)
        let after = pages.isEmpty ? 0 : min(activeIndex + 1, pages.count)
        let index = page.isKept ? keptCount : BrowserPageOrder.insertion(after: after, pinned: pinnedCount, isPinned: page.isPinned)
        pages.insert(page, at: index)
        observe(page)
        if select {
            activeIndex = index
        } else if pages.count > 1, index <= activeIndex {
            // Put in front of the one showing (a kept page): it keeps showing.
            activeIndex += 1
        }
        BrowserExtensions.shared.pageOpened(page, in: self)
    }

    /// What the page tells this workspace: a visit (never a private page's),
    /// and every change to what its tab says.
    private func observe(_ page: BrowserSession) {
        let visits = page.$title.combineLatest(page.$url, page.$isLoading)
            .sink { [weak self, weak page] title, url, loading in
                self?.changed.send()
                // The emitted values: the page's own aren't set yet.
                // A suspended page's kept address is no visit.
                guard let self, let page, !page.isPrivate, !page.isSuspended, !loading, let url else { return }
                let key = "\(url.absoluteString)\u{0}\(title)"
                guard self.lastVisit[ObjectIdentifier(page)] != key else { return }
                self.lastVisit[ObjectIdentifier(page)] = key
                self.onVisited?(url, title, page.profile)
                // History: never a page an agent drives (`BrowserHistory.records`).
                BrowserHistoryService.shared.record(
                    url, title: title, profile: page.profile, isPrivate: page.isPrivate, agentDriven: page.driving != nil || page.agentActing())
                BrowserFavicons.pageLoaded(page)
            }
        // The name given: the strip redraws and the session is saved.
        let marks = page.$customTitle.map { _ in () }
            .merge(with: page.$isPinned.map { _ in () }, page.$isSuspended.map { _ in () }, page.$isKept.map { _ in () })
            .dropFirst(4)
            .sink { [weak self] in self?.changed.send() }
        // An agent starting or stopping on it: its tab's ✦ (browser UX).
        let driving = page.$driving.map { $0 != nil }.removeDuplicates().dropFirst()
            .sink { [weak self] _ in self?.changed.send() }
        pageObservers[ObjectIdentifier(page)] = [visits, marks, driving]
    }

    /// The page's hooks, each to this workspace — set again when a page
    /// moves in (`adopt`), so nothing it does reaches the one it left.
    private func wire(_ page: BrowserSession) {
        page.onOpenExternally = { [weak self] in self?.onOpenExternally?($0) }
        page.onProblem = { [weak self, weak page] text in
            guard let self, let page else { return }
            self.onProblem?(page, text)
        }
        page.onAskAboutElement = { [weak self] in self?.onAskAboutElement?($0) }
        page.onElementPicked = { [weak self] in self?.onElementPicked?($0, $1) }
        page.fileFolder = { [weak self] in self?.fileFolder() }
        let id = ObjectIdentifier(page)
        page.agentGuard = { [weak self] url in
            guard let self, self.guardHolds > 0, self.guardedPages.contains(id), let allows = self.guardAllows else { return true }
            return allows(url)
        }
        page.onAgentBlocked = { [weak self] in self?.blocked[id] = $0 }
        page.agentActing = { [weak self] in
            guard let self else { return false }
            return self.guardHolds > 0 && self.guardedPages.contains(id)
        }
        let isPrivate = page.isPrivate
        page.onOpenPage = { [weak self, weak page] configuration, url in
            // window.open hands the page its URL itself; a plain _blank link
            // has nothing to load until WebKit does. A private page's popup
            // is private: its opener's store, and marked so. A locked page's
            // popup is locked too (browser UX).
            guard let self else { return nil }
            // A popup of a page an agent's call drives is that agent's.
            let byAgent = page.map { self.guardedPages.contains(ObjectIdentifier($0)) } ?? false
            let popup = self.newPage(
                nil, configuration: configuration, isPrivate: isPrivate, origin: byAgent ? .agent : .tab, profile: page?.profile ?? BrowserProfile.defaultID)
            if page?.isKept == true, !popup.isKept { self.setKept(popup, true) }
            return popup.webView
        }
    }

    // MARK: Moving a page (browser Stage 5)

    /// `page` taken out of this workspace, not closed — to be adopted by
    /// another (`BrowserMove`): its web view, history, console and store
    /// go on as they were. What waits on it ends with `endingCalls` (an
    /// agent's call, when it leaves a tab); an agent's guard lets go of it.
    /// A kept page stops being kept — moved, it is its new place's — unless
    /// `keeping` (the window handing its kept pages on, `handKeptPages`).
    /// False when it isn't one of this workspace's pages.
    @discardableResult
    package func take(_ page: BrowserSession, endingCalls error: Error? = nil, keeping: Bool = false) -> Bool {
        guard let index = pages.firstIndex(where: { $0 === page }) else { return false }
        pages.remove(at: index)
        if !keeping { page.isKept = false }
        let id = ObjectIdentifier(page)
        lastVisit[id] = nil
        pageObservers[id] = nil
        guardedPages.remove(id)
        blocked[id] = nil
        // Nothing it does reaches this workspace any more.
        page.onOpenExternally = nil
        page.onProblem = nil
        page.onAskAboutElement = nil
        page.stopElementPick()
        page.onElementPicked = nil
        page.fileFolder = { nil }
        page.agentGuard = nil
        page.onAgentBlocked = nil
        page.agentActing = { false }
        page.onOpenPage = nil
        if let error { page.endCalls(error) }
        BrowserExtensions.shared.pageClosed(page, in: self)
        if activeIndex >= pages.count { activeIndex = max(0, pages.count - 1) } else if index < activeIndex { activeIndex -= 1 }
        wakeActive()
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
        return true
    }

    /// A page another workspace let go of (`take`), after the one showing,
    /// and showing unless `select` says not: the same object, its one web
    /// view, nothing loaded again. A kept page goes last of the kept ones.
    package func adopt(_ page: BrowserSession, select: Bool = true) {
        guard !pages.contains(where: { $0 === page }) else {
            if select { self.select(pages.firstIndex { $0 === page } ?? activeIndex) }
            return
        }
        insert(page, select: select)
        wakeActive()
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
    }

    package func select(_ index: Int) {
        guard pages.indices.contains(index), index != activeIndex else { return }
        activeIndex = index
        wakeActive()
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
    }

    /// The page showing loads again if it was suspended — whichever way it
    /// came to show (picked, its neighbour closed, moved in, restored).
    private func wakeActive() {
        if let shown = shownPage, shown !== active { shown.lastShown = Date() }
        shownPage = active
        active?.wake()
    }

    /// The page showing when `wakeActive` last looked: the one whose
    /// `lastShown` is set as another takes its place.
    private weak var shownPage: BrowserSession?

    /// The addresses of the pages closed last, newest last — ⇧⌘T opens
    /// them again (BROW-U7). Memory only, ten at most.
    package private(set) var closedPages: [URL] = []
    /// Each closed page's profile, in `closedPages`' order: it reopens in it.
    private var closedProfiles: [String] = []
    package static let closedLimit = 10

    /// Closes a page; its neighbour shows. The last one closing leaves the
    /// browser empty (its ports to open, an address to type).
    package func close(_ index: Int) { remove(index, told: true) }

    private func remove(_ index: Int, told: Bool) {
        guard pages.indices.contains(index) else { return }
        let page = pages.remove(at: index)
        lastVisit[ObjectIdentifier(page)] = nil
        if told, !page.isPrivate, let url = page.url { onPageClosed?(url, page.title, page.profile) }
        // A private page leaves nothing behind, not even its address.
        if !page.isPrivate, let url = page.url, url.scheme != "about", url.scheme != "data" {
            closedPages.append(url)
            closedProfiles.append(page.profile)
            if closedPages.count > Self.closedLimit {
                closedPages.removeFirst(closedPages.count - Self.closedLimit)
                closedProfiles.removeFirst(closedProfiles.count - Self.closedLimit)
            }
        }
        pageObservers[ObjectIdentifier(page)] = nil
        BrowserExtensions.shared.pageClosed(page, in: self)
        page.close()
        if activeIndex >= pages.count { activeIndex = max(0, pages.count - 1) } else if index < activeIndex { activeIndex -= 1 }
        // Its neighbour shows — loaded again if suspended, unless all are going.
        if told { wakeActive() }
        BrowserExtensions.shared.pageSelected(in: self)
        changed.send()
    }

    /// Its tab was closed for its grace, or is back: nothing plays unseen.
    package func setMediaSuspended(_ suspended: Bool) {
        for page in pages { page.webView.setAllMediaPlaybackSuspended(suspended) }
    }

    /// Every page closes — the tab or the window going, not a page closed:
    /// nothing goes to Recently Closed.
    package func closeAll() {
        while !pages.isEmpty { remove(pages.count - 1, told: false) }
    }

    /// Every page but `index`'s and the pinned ones closes (each
    /// remembered to reopen).
    package func closeOthers(_ index: Int) {
        guard pages.indices.contains(index) else { return }
        let kept = pages[index]
        for other in pages.indices.reversed() where pages[other] !== kept && !pages[other].isPinned && !pages[other].isKept { close(other) }
        select(pages.firstIndex { $0 === kept } ?? 0)
    }

    /// What a pinned page's Close says (Safari keeps a pinned tab open on
    /// ⌘W too): it is refused, never asked — unpinned first, it closes.
    package static let pinnedStays = "A pinned tab stays open — unpin it to close it."

    /// How many pages are kept or pinned: always the first ones, the kept
    /// ones first of them.
    package var pinnedCount: Int { pages.prefix { $0.isPinned || $0.isKept }.count }

    /// How many pages are kept across tabs (BROW-N8): the very first ones.
    package var keptCount: Int { pages.prefix { $0.isKept }.count }

    /// Pin Tab or Unpin Tab: the page goes last of the pinned ones, or
    /// first of the rest; the one showing keeps showing. A kept page stays
    /// first, among the kept.
    package func setPinned(_ index: Int, _ pinned: Bool) {
        guard pages.indices.contains(index), pages[index].isPinned != pinned else { return }
        if pages[index].isKept {
            pages[index].isPinned = pinned
            return changed.send()
        }
        let shown = active
        let place = BrowserPageOrder.place(of: index, pinning: pinned, pinned: pinnedCount)
        let page = pages.remove(at: index)
        page.isPinned = pinned
        pages.insert(page, at: place)
        if let shown, let now = pages.firstIndex(where: { $0 === shown }) { activeIndex = now }
        changed.send()
    }

    /// A vertical tab dragged (daily driver): the page at `from` to `to`,
    /// held within its run — kept, pinned, the rest (`BrowserPageOrder.moved`);
    /// the one showing keeps showing. The row's tabs follow: one order.
    @discardableResult
    package func move(from: Int, to: Int) -> Bool {
        guard let place = BrowserPageOrder.moved(from: from, to: to, pins: pages.map(\.isPinned), kept: pages.map(\.isKept)) else { return false }
        let shown = active
        let page = pages.remove(at: from)
        pages.insert(page, at: place)
        if let shown, let now = pages.firstIndex(where: { $0 === shown }) { activeIndex = now }
        changed.send()
        return true
    }

    /// The pinned pages first, each side in its order (a session's, say,
    /// written by hand); the one showing keeps showing.
    private func settlePins() {
        let order = BrowserPageOrder.settled(pages.map(\.isPinned), kept: pages.map(\.isKept))
        guard order != Array(pages.indices) else { return }
        let shown = active
        pages = order.map { pages[$0] }
        if let shown, let now = pages.firstIndex(where: { $0 === shown }) { activeIndex = now }
    }

    /// The page at `index` again, beside it, showing.
    @discardableResult
    package func duplicate(_ index: Int) -> BrowserSession? {
        guard pages.indices.contains(index), let url = pages[index].url else { return nil }
        let isPrivate = pages[index].isPrivate
        let profile = pages[index].profile
        select(index)
        // A private page's duplicate is private (a store of its own).
        return newPage(url, isPrivate: isPrivate, profile: profile)
    }

    /// The page closed last, open again and showing; nil when none was.
    @discardableResult
    package func reopenClosed() -> BrowserSession? {
        guard let url = closedPages.popLast() else { return nil }
        return newPage(url, profile: closedProfiles.popLast())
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
    /// Never a private page's (`BrowserPageSession.kept`), nor a kept one's
    /// — the window's, in `keptSavedPages`.
    package var savedPages: BrowserSavedPages? {
        let own = pages.filter { !$0.isKept }
        return BrowserPageSession.kept(
            own.map { .init(url: $0.url, isPrivate: $0.isPrivate, mark: Self.mark(of: $0)) }, active: own.firstIndex { $0 === active } ?? 0)
    }

    // MARK: Kept While Switching Tabs (BROW-N8)

    /// The page showing is a kept one: no agent tool acts on it.
    package var showsKeptPage: Bool { active?.isKept == true }

    /// The kept pages as the window's session keeps them: which of them
    /// shows (the first when none does); nil when none is kept.
    package var keptSavedPages: BrowserSavedPages? {
        let kept = pages.filter(\.isKept)
        return BrowserPageSession.kept(
            kept.map { .init(url: $0.url, isPrivate: $0.isPrivate, mark: Self.mark(of: $0)) }, active: kept.firstIndex { $0 === active } ?? 0)
    }

    /// Keep While Switching Tabs, on or off: kept, the page goes last of the
    /// kept ones, first in the strip — an agent's call on it ended, its guard
    /// let go; turned off, it stays here, first of the pinned or of the rest.
    /// The one showing keeps showing.
    package func setKept(_ page: BrowserSession, _ kept: Bool) {
        guard let index = pages.firstIndex(where: { $0 === page }), page.isKept != kept else { return }
        let shown = active
        pages.remove(at: index)
        page.isKept = kept
        if kept {
            let id = ObjectIdentifier(page)
            guardedPages.remove(id)
            blocked[id] = nil
            page.endCalls(BrowserError.kept)
        }
        pages.insert(page, at: kept || page.isPinned ? keptCount : pinnedCount)
        if let shown, let now = pages.firstIndex(where: { $0 === shown }) { activeIndex = now }
        changed.send()
    }

    /// The kept pages handed to `other` — the browser the column shows now —
    /// each the same object, kept, last of its kept ones; the one showing
    /// here shows there.
    package func handKeptPages(to other: BrowserWorkspace) {
        guard other !== self else { return }
        for page in pages where page.isKept {
            let showing = active === page
            take(page, keeping: true)
            other.adopt(page, select: showing)
        }
    }

    /// A session's kept pages back, kept and first; one of them showing
    /// when `showing` (it was when the session was saved), else the page
    /// showing here keeps showing.
    package func restoreKept(_ saved: BrowserSavedPages, showing: Bool) {
        restoring = true
        defer { restoring = false }
        var restored: [BrowserSession] = []
        for (index, url) in saved.urls.enumerated() {
            let mark = saved.mark(at: index)
            let page = newPage(select: false, profile: restoredProfile(mark))
            if mark.isSuspended, !(showing && index == saved.active) {
                page.holdSuspended(url: url, title: "")
            } else {
                page.load(url)
            }
            page.customTitle = mark.title
            page.isPinned = mark.isPinned
            setKept(page, true)
            restored.append(page)
        }
        if showing, restored.indices.contains(saved.active), let index = pages.firstIndex(where: { $0 === restored[saved.active] }) {
            activeIndex = index
        }
        wakeActive()
        changed.send()
    }

    /// A session's page's profile: its own if it still exists, else
    /// Default's — an old session's pages are Default's.
    private func restoredProfile(_ mark: BrowserPageMark) -> String {
        BrowserProfiles.resolve(mark.profile, in: BrowserProfileState.shared.profiles)
    }

    /// What the session keeps of what the person gave a page.
    package static func mark(of page: BrowserSession) -> BrowserPageMark {
        BrowserPageMark(title: page.customTitle, pinned: page.isPinned, suspended: page.isSuspended, profile: page.profile)
    }

    // MARK: Suspending a page

    /// Why the page at `index` can't be suspended now, in the menu's words;
    /// nil when it can (`BrowserPageSuspension.refusal`).
    package func suspensionRefusal(_ index: Int) -> String? {
        guard pages.indices.contains(index) else { return "It is closed." }
        let page = pages[index]
        return BrowserPageSuspension.refusal(
            .init(
                isPrivate: page.isPrivate, isSuspended: page.isSuspended, isShowing: index == activeIndex, agentActing: page.agentActing(),
                hasAddress: page.url != nil, waitsOnPerson: !page.dialogs.isEmpty))
    }

    /// Suspend Tab, once the page said nothing typed would be lost
    /// (`BrowserSession.mayLoseInput`): a page made in its place with
    /// nothing loaded — its address, title, name and pin kept, its store
    /// the same — and the page itself closed, its web view, process and
    /// inspector with it. Nothing goes to Recently Closed. False when it
    /// may not be suspended now.
    @discardableResult
    package func suspend(_ page: BrowserSession) -> Bool {
        guard let index = pages.firstIndex(where: { $0 === page }), suspensionRefusal(index) == nil, let url = page.url else { return false }
        let held = BrowserSession(dataStore: page.webView.configuration.websiteDataStore, profile: page.profile)
        held.holdSuspended(url: url, title: page.title)
        held.customTitle = page.customTitle
        held.isPinned = page.isPinned
        held.isKept = page.isKept
        held.reloadsOnSave = page.reloadsOnSave
        held.lastShown = page.lastShown
        let id = ObjectIdentifier(page)
        lastVisit[id] = nil
        pageObservers[id] = nil
        guardedPages.remove(id)
        blocked[id] = nil
        BrowserExtensions.shared.pageClosed(page, in: self)
        page.close()
        wire(held)
        pages[index] = held
        observe(held)
        BrowserExtensions.shared.pageOpened(held, in: self)
        changed.send()
        return true
    }

    /// The pages `browser.suspendAfter` lets go now: each in the background
    /// unseen for `minutes`, and suspendable (`suspensionRefusal`).
    package func idlePages(after minutes: Int, now: Date = Date()) -> [BrowserSession] {
        pages.indices.filter { index in
            suspensionRefusal(index) == nil && BrowserPageSuspension.isIdle(lastShown: pages[index].lastShown, now: now, after: minutes)
        }.map { pages[$0] }
    }

    /// A Private Page, after the one showing: a store of its own, in memory.
    @discardableResult
    package func newPrivatePage(_ url: URL? = nil) -> BrowserSession { newPage(url, isPrivate: true) }

    /// A session's pages back, none loaded twice: each address a page, `active` showing.
    /// Each made the showing one in turn, so the next goes after it: in order.
    package func restore(_ urls: [URL], active: Int, marks: [BrowserPageMark] = []) {
        restoring = true
        defer { restoring = false }
        var restored: [BrowserSession] = []
        let showing = urls.isEmpty ? 0 : min(max(active, 0), urls.count - 1)
        for (index, url) in urls.enumerated() {
            let mark = marks.indices.contains(index) ? marks[index] : BrowserPageMark()
            // A page suspended when it was saved comes back suspended —
            // nothing loaded until it shows — but the one showing.
            let page: BrowserSession
            if mark.isSuspended, index != showing {
                page = newPage(profile: restoredProfile(mark))
                page.holdSuspended(url: url, title: "")
            } else {
                page = newPage(url, profile: restoredProfile(mark))
            }
            page.customTitle = mark.title
            page.isPinned = mark.isPinned
            restored.append(page)
        }
        settlePins()
        if restored.indices.contains(showing), let index = pages.firstIndex(where: { $0 === restored[showing] }) { activeIndex = index }
        wakeActive()
        changed.send()
    }


    /// The page an agent's call is about: the one showing, made if none —
    /// never a kept one (BROW-N8): the call ends saying so.
    private func current() throws -> BrowserSession {
        if active?.isKept == true { throw BrowserError.kept }
        if let active { return active }
        let page = newPage(origin: .agent)
        agentCalls.last?.drive(page)
        return page
    }

    /// The agent calls running on this browser, the newest last: a page one
    /// opens or selects is driven by it (`BrowserDrivingCall.drive`).
    package var agentCalls: [BrowserDrivingCall] = []

    /// The page an agent's tool is about, as the access checks see it: an
    /// indexed tool's page (`browser_network`'s and `browser_network_request`'s
    /// `tab`, `browser_tab_select`'s and `browser_tab_close`'s `index`) —
    /// never a locked one —, nil for one that opens a page or only lists,
    /// else the page showing.
    package func agentTarget(of tool: String, arguments: [String: Any]) -> BrowserSession? {
        switch tool {
        case "browser_tabs", "browser_tab_new": return nil
        case "browser_tab_select", "browser_tab_close": return (arguments["index"] as? Int).flatMap(agentPage)
        case "browser_network", "browser_network_request":
            if let index = arguments["tab"] as? Int { return agentPage(index) }
            return agentActive
        default: return agentActive
        }
    }

    /// The page showing as an agent may see it: none while a kept one shows.
    package var agentActive: BrowserSession? { active?.isKept == true ? nil : active }

    /// This tab's own pages, as an agent's indices count them: never a kept one.
    package var agentPages: [BrowserSession] { pages.filter { !$0.isKept } }

    /// An agent's index, as a page of `pages`.
    private func agentPage(_ index: Int) -> BrowserSession? {
        let own = agentPages
        return own.indices.contains(index) ? own[index] : nil
    }

    /// An agent's guard (P11, `AgentBrowser.holdAgentGuard`): what it
    /// allows, how many calls hold it, the pages it holds, what it stopped.
    private var guardAllows: ((URL) -> Bool)?
    private var guardHolds = 0
    private var guardedPages: Set<ObjectIdentifier> = []
    /// What the guard stopped, by page: a call takes the page it acts on's.
    private var blocked: [ObjectIdentifier: BlockedNavigation] = [:]
}

extension BrowserWorkspace: AgentBrowser {
    package func navigate(_ url: URL, timeout: TimeInterval) async throws { try await current().navigate(url, timeout: timeout) }
    package func snapshot() async throws -> String { try await current().snapshot() }
    package func click(ref: String) async throws { try await current().click(ref: ref) }
    package func type(ref: String, text: String, submit: Bool) async throws { try await current().type(ref: ref, text: text, submit: submit) }
    package func evaluate(_ script: String) async throws -> String { try await current().evaluate(script) }
    package func screenshot(masked: Bool) async throws -> PageScreenshot {
        try await current().screenshot(masking: masked ? secretValues() : nil)
    }
    package var isProductionPinned: Bool { productionPinned() }
    package func consoleText(onlyErrors: Bool, limit: Int) -> String { agentActive?.consoleText(onlyErrors: onlyErrors, limit: limit) ?? "" }
    package func goBack() { agentActive?.goBack() }
    package func reload() { agentActive?.reload() }
    package func waitForLoad(timeout: TimeInterval) async throws { try await agentActive?.waitForLoad(timeout: timeout) }

    /// This tab's own pages — a kept one never listed, said when it shows.
    package func tabsDescription(showing: (URL) -> String) -> String {
        let own = agentPages
        let shown = agentActive
        let list =
            own.isEmpty
            ? "No pages open."
            : own.enumerated().map { index, page in
                "\(page === shown ? "*" : " ") [\(index)] \(page.title.isEmpty ? "(untitled)" : page.title) — \(page.url.map(showing) ?? "about:blank")"
            }.joined(separator: "\n")
        return showsKeptPage ? BrowserKeptPage.tabsNote + "\n" + list : list
    }

    package func url(ofTab index: Int) -> URL? { agentPage(index)?.url }

    package func openTab(_ url: URL?, timeout: TimeInterval) async throws {
        let page = newPage(origin: .agent)
        agentCalls.last?.drive(page)
        // Made inside an agent's call: held as the page it acts on, a redirect from its first load too.
        if guardHolds > 0 { guardedPages.insert(ObjectIdentifier(page)) }
        if let url { try await page.navigate(url, timeout: timeout) }
    }

    package func selectTab(_ index: Int) throws {
        guard let page = agentPage(index), let real = pages.firstIndex(where: { $0 === page }) else { throw BrowserError.noTab(index) }
        agentCalls.last?.drive(page)
        select(real)
    }

    package func closeTab(_ index: Int) throws {
        guard let page = agentPage(index), let real = pages.firstIndex(where: { $0 === page }) else { throw BrowserError.noTab(index) }
        // The person pinned it to keep it: it stays, as it does for them.
        guard !page.isPinned else { throw BrowserError.script(BrowserWorkspace.pinnedStays) }
        close(real)
    }

    package var currentURL: URL? { agentActive.flatMap { $0.webView.url ?? $0.url } }

    package func networkLog(ofTab index: Int?) -> BrowserNetworkReading? {
        let page: BrowserSession?
        if let index { page = agentPage(index) } else { page = agentActive }
        guard let page else { return nil }
        return BrowserNetworkReading(
            log: page.network.log, available: page.network.isAvailable, url: page.webView.url ?? page.url,
            byScript: page.network.source == .script)
    }

    package func takeBlockedNavigation() -> BlockedNavigation? {
        // The page the call acts on (a page it opened shows, so is this one too).
        guard let page = agentActive else { return nil }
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
        // A kept page showing: nothing is held — the call ends on it.
        if let page = try? current() { guardedPages.insert(ObjectIdentifier(page)) }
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
        let page = try pages.first { ObjectIdentifier($0) == blocked.page && !$0.isKept } ?? current()
        // Not the person's load: what it does next is held as the step's was.
        page.loadAsPage(blocked.url)
        try await page.waitForLoad(timeout: timeout)
    }
}
