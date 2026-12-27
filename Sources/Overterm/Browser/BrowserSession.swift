import AppKit
import Combine
import WebKit

/// One tab's browser: a WKWebView (the system's WebKit — nothing bundled),
/// what it shows, what its page logged, and what an agent can do with it.
/// It lives as long as the tab, shown in the browser column while its tab
/// is selected and parked off screen otherwise — so its page keeps running
/// and an agent in a background tab can still use it.
@MainActor
package final class BrowserSession: NSObject, ObservableObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
    package struct ConsoleEntry: Equatable, Identifiable {
        package let id: Int
        package let level: String
        package let message: String
        package let time: Date
        /// Nobody caught it: `window`'s error event or an unhandled
        /// rejection, not a `console.error` (BROW-N3).
        package var uncaught = false

        package init(id: Int, level: String, message: String, time: Date, uncaught: Bool = false) {
            self.id = id
            self.level = level
            self.message = message
            self.time = time
            self.uncaught = uncaught
        }
    }

    package let webView: WKWebView
    /// Closed for good: its view is never parked again.
    package private(set) var isClosed = false
    /// The page's requests (Stage 6): memory only, dropped with the page.
    package let network = BrowserNetworkRecorder()
    @Published package private(set) var url: URL?
    @Published package private(set) var title = ""
    @Published package private(set) var canGoBack = false
    @Published package private(set) var canGoForward = false
    @Published package private(set) var isLoading = false
    @Published package private(set) var progress = 0.0
    @Published package private(set) var console: [ConsoleEntry] = []
    @Published package private(set) var errorCount = 0
    /// A link opening another window, or a download — handed to the window.
    package var onOpenExternally: ((URL) -> Void)?
    /// The name the person gave its tab (Rename Tab…), shown instead of
    /// the page's title; nil follows the page. Kept in the session with
    /// the page — never a Private Page's — and carried by a move.
    @Published package var customTitle: String?
    /// Pinned: first in the strip, compact, left by Close Other Tabs and
    /// closed only once unpinned — set by `BrowserWorkspace.setPinned`,
    /// which keeps the pinned ones first.
    @Published package internal(set) var isPinned = false
    /// Kept While Switching Tabs (BROW-N8): the window's, not a tab's — it
    /// sits first in whichever tab's browser the column shows, and no
    /// agent's tool reaches it (`BrowserKeptPage`). Set by
    /// `BrowserWorkspace.setKept`, which keeps the kept ones first.
    @Published package internal(set) var isKept = false
    /// Browser UX stage 3: the agent driving the page now, or a moment ago
    /// (`BrowserDriving`); nil while none is.
    @Published package internal(set) var driving: BrowserDriving.State? {
        didSet { if driving == nil { permissionRefusal = nil } }
    }
    /// A permission the page asked for while an agent drove it, refused:
    /// the band's words while it shows (`BrowserSitePermissions.agentRefusal`).
    @Published package internal(set) var permissionRefusal: String?
    /// The person took the page over: the agent's next calls are held
    /// until Give Back (`BrowserDriving.takenOverRefusal`).
    @Published package internal(set) var isTakenOver = false
    /// `browser.newPageAccess` is "ask": an agent's first call on it asks
    /// the person first (`BrowserAccess`); set by the window, cleared once answered.
    package var needsAgentAsk = false
    /// Agent calls running on it now.
    package internal(set) var drivingCalls = 0
    /// The agent calls driving it now, which Stop and Take Over end whole.
    package internal(set) var openCalls: [BrowserDrivingCall] = []
    /// The band's linger after the last call.
    var drivingLinger: Task<Void, Never>?
    /// Suspended (Suspend Tab): made in a page's place with nothing loaded
    /// — that page's web view, its process and inspector let go — its
    /// address and title kept; it loads again when it shows (`wake`).
    @Published package private(set) var isSuspended = false
    /// When it last stopped being the page showing (made: now) —
    /// `browser.suspendAfter`'s clock.
    package var lastShown = Date()
    /// What its tab says: the name given, else the page's title.
    package var shownTitle: String { customTitle ?? title }
    /// Reload on save for this page alone (BROW-G10): nil follows
    /// Settings ▸ Browser, else the page's tab menu set it.
    package var reloadsOnSave: Bool?
    /// Shields wanted for the page's site now, and the lists on its web view.
    package internal(set) var shieldsOn = false
    var shieldsAttached = false
    /// Where the page's file chooser opens: its tab's checkout (BROW-G1).
    package var fileFolder: () -> URL? = { nil }
    /// target=_blank, window.open: a new page in the same browser (its tab
    /// strip), made with WebKit's configuration so the opener can talk to it.
    package var onOpenPage: ((WKWebViewConfiguration, URL?) -> WKWebView?)?
    /// While an agent's call runs (P11, `AgentBrowser.agentGuard`): false
    /// for a main-frame navigation's URL stops it before it is sent, and
    /// `onAgentBlocked` hears of it.
    package var agentGuard: ((URL) -> Bool)?
    package var onAgentBlocked: ((BlockedNavigation) -> Void)?
    /// An uncaught error or a failed request (Stage 8 (c), BROW-N3): what
    /// to say of it, once a page load — the window marks the page's
    /// terminal tab.
    package var onProblem: ((String) -> Void)?
    /// Which problems this load already said.
    private var attention = BrowserErrorAttention()
    /// The address of the load that failed outright, while Overterm's own
    /// page stands in its place: whose page the problem is (the page's
    /// `url` is the stand-in's, or the page before).
    package private(set) var failedLoad: URL?
    /// Overterm's own page — the error's, the certificate's — is about to
    /// load in a failed load's place.
    private var ownPageLoading = false
    /// Problems said while its tab wasn't looked at (`problemUnseen`, the
    /// window's): the count beside the page in the rail's Browser panel
    /// and in the tab's note; gone when the tab is looked at or the page
    /// loads again.
    @Published package private(set) var unseenProblems = 0
    /// Ask an Agent About This Element… chosen in the page's right-click
    /// menu (Stage 8 (d)).
    package var onAskAboutElement: ((BrowserSession) -> Void)?
    /// Pick mode (`BrowserElementPicker`): on while the page waits for a
    /// click on an element; the toolbar's button is lit by it.
    @Published package internal(set) var isPickingElement = false
    /// What agents did on this page (BROW-N5): the console area's Agent
    /// tab. Memory only, bounded (`BrowserAgentActions.limit`).
    @Published package internal(set) var agentActions = BrowserAgentActions()
    /// How many rings were drawn over an element an agent acted on — the scenario's.
    package internal(set) var agentRingsDrawn = 0
    /// What this pick mode's messages must carry; nil while it is off.
    var pickToken: String?
    /// An element picked in pick mode.
    package var onElementPicked: ((BrowserSession, BrowserElementPicker.Pick) -> Void)?
    /// Messages on the picker's handler that were dropped: pick mode off,
    /// another token, a frame's — the scenario's.
    package internal(set) var pickMessagesIgnored = 0
    private var failedSeen = 0
    private var networkWatch: AnyCancellable?
    /// Its Web Inspector was open when the page last left the screen: it
    /// opens again when the page shows (`BrowserInspectorMemory`). Whether
    /// it docks below or to a side is WebKit's, for the app; how big is the
    /// page's own (`inspectorSize`).
    package var inspectorWanted = false
    /// How big its docked inspector was when Overterm last closed it, given
    /// back when it docks the same way again (`BrowserInspectorSize`). In
    /// memory only: WebKit's own size is the app's, in its defaults.
    package var inspectorSize: BrowserInspectorSize?
    /// Wanted, but closed by Overterm, not by the person: the page went off
    /// screen, or its place had no room for it.
    package var inspectorHeld = false
    /// View ▸ Develop's switches for this page alone (`BrowserDevelop.swift`).
    package var develop = BrowserDevelopSettings()
    /// View ▸ Develop ▸ Device Mode for this page alone, never saved
    /// (`BrowserDeviceMode.swift`): nil, off.
    @Published package internal(set) var device: BrowserDeviceMode?
    /// The page in light or dark (BROW-N4): its `prefers-color-scheme`, by
    /// the web view's appearance — Device Mode's bar and View ▸ Develop ▸
    /// Appearance set the same one. Per page, never saved; Follow Overterm
    /// (`.auto`) by default.
    @Published package internal(set) var colorScheme: BrowserColorScheme = .auto
    /// A Private Page (browser analysis, decision 6): its own store, in
    /// memory (`WKWebsiteDataStore.nonPersistent()`), marked in its tab,
    /// never saved in the session nor offered to reopen — gone when it
    /// closes. A page it opens is private too (WebKit hands it the store).
    package let isPrivate: Bool
    /// The browser profile it belongs to (`BrowserProfile`), fixed for its
    /// life: its store is that profile's. Nothing — no agent's tool — moves it.
    package let profile: String

    /// While an agent's call acts on this page (`BrowserWorkspace`'s
    /// guard): a download it starts is asked first, and the certificate
    /// page's buttons do nothing.
    package var agentActing: () -> Bool = { false }
    /// Saved passwords on this page (`BrowserSession+Logins`): its login
    /// form's frames, the save bar's offer. Memory only.
    @Published package internal(set) var logins = BrowserPageLogins()

    /// What the page waits on the person for, the first shown as a sheet
    /// on the browser's window (`BrowserPageDialog`). Each is answered
    /// once — by its sheet's button or `answer` — and every one still open
    /// is cancelled when the page closes.
    package struct PendingDialog: Identifiable {
        package let id: Int
        package let dialog: BrowserPageDialog
        let identities: [SecIdentity]
        let complete: @MainActor (BrowserDialogAnswer) -> Void
    }

    @Published package internal(set) var dialogs: [PendingDialog] = []
    var nextDialog = 0
    /// The sheet up now: its dialog, the window it is on, the sheet.
    var shownSheet: (id: Int, window: NSWindow, sheet: NSWindow)?
    /// Agents' script calls in flight: a dialog opening ends them at once
    /// (`BrowserError.dialog`) rather than leaving the agent waiting.
    var scriptCalls: [UUID: CheckedContinuation<String?, Error>] = [:]
    /// The certificate page showing: what it is about, and the nonce its
    /// buttons must send (`BrowserTrust.errorPage`).
    package internal(set) var trustPage: TrustFailure?
    /// The certificates challenges refused, by host and port: the error
    /// page's Show Certificate and Proceed act on them.
    var refusedTrust: [BrowserTrust.Target: TrustFailure] = [:]
    var pendingTrustPage: TrustFailure?

    package struct TrustFailure {
        package let target: BrowserTrust.Target
        package var url: URL?
        package let fingerprint: String
        let trust: SecTrust
        package var nonce = UUID().uuidString
    }

    private var watcher: KeyValueWatcher?
    private var loads: [(id: UUID, continuation: CheckedContinuation<Void, Error>)] = []
    private var nextEntry = 0
    package static let consoleLimit = 500
    /// The level of the line Preserve Log draws between one page's log and
    /// the next's (BROW-U6).
    package nonisolated static let navigationLevel = "navigation"
    /// The console's Preserve Log: a new page's log goes on under the last
    /// one's, a line between them, rather than starting empty. The column's
    /// own state, kept as the console's height is, not a setting.
    package static var preservesLog: Bool {
        get { AppEnvironment.defaults.bool(forKey: preserveLogKey) }
        set { AppEnvironment.defaults.set(newValue, forKey: preserveLogKey) }
    }
    package static let preserveLogKey = "browser.consolePreserveLog"

    /// `configuration`: WebKit's, for a page another one opened (its
    /// opener's store comes with it). `dataStore`: cookies and storage for
    /// a page of its own — the shared store, or its checkout's
    /// (`BrowserDataStores`).
    package init(
        configuration given: WKWebViewConfiguration? = nil, dataStore: WKWebsiteDataStore? = nil, isPrivate: Bool = false,
        profile: String = BrowserProfile.defaultID
    ) {
        let configuration = given ?? WKWebViewConfiguration()
        self.profile = profile
        // A private page's store is its own and in memory, whatever was asked.
        if given == nil { configuration.websiteDataStore = isPrivate ? .nonPersistent() : dataStore ?? BrowserDataStores.shared }
        self.isPrivate = isPrivate
        configuration.preferences.isElementFullscreenEnabled = true
        // What it says it is (`browser.userAgent`): Safari's by default.
        configuration.applicationNameForUserAgent = BrowserUserAgents.applicationName(
            Settings.shared.browserUserAgent, safariVersion: BrowserUserAgents.installedSafariVersion)
        // The hammer opens the Web Inspector through WebKit's own
        // `_inspector`, which does nothing at all until developer extras
        // are on: `isInspectable` below only buys the right-click Inspect
        // Element. Measured — with this, `show` connects and the inspector
        // comes up; without it even `connect` is ignored.
        configuration.preferences.setValue(true, forKey: "developerExtrasEnabled")
        // A page of its own's console: a fresh controller even for a popup,
        // whose configuration carries its opener's.
        let controller = WKUserContentController()
        controller.addUserScript(
            WKUserScript(source: Self.consoleScript, injectionTime: .atDocumentStart, forMainFrameOnly: false, in: .page))
        // What a right-click was on, for Ask an Agent About This Element….
        controller.addUserScript(
            WKUserScript(source: BrowserElementPick.trackScript, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: BrowserElementPick.world))
        configuration.userContentController = controller
        // Web extensions (Stage 10): the controller has to be on the
        // configuration before the web view is made. A popup's carries its
        // opener's already.
        if given == nil {
            BrowserExtensions.shared.attach(to: configuration, isPrivate: BrowserExtensions.isPrivate(configuration.websiteDataStore))
        }
        let web = BrowserWebView(frame: NSRect(x: 0, y: 0, width: 1280, height: 800), configuration: configuration)
        webView = web
        super.init()
        web.onWindowChange = { [weak self] in self?.windowChanged() }
        web.onAskAboutElement = { [weak self] in
            guard let self else { return }
            self.onAskAboutElement?(self)
        }
        controller.add(WeakMessageHandler(self), contentWorld: .page, name: "overterm")
        controller.add(WeakMessageHandler(self), contentWorld: .page, name: Self.trustHandler)
        // The picker's answers: its own world's only, never the page's.
        controller.add(WeakMessageHandler(self), contentWorld: BrowserElementPick.world, name: BrowserElementPicker.handler)
        // Web notifications (daily driver): the page world's shim and its answers — never a Private Page's.
        if !isPrivate {
            let book = BrowserSitePermissionStore.shared.book
            let script = BrowserWebNotifications.script(states: book.notificationStates(profile: profile), screenBlocked: book.screenBlocked(profile: profile))
            controller.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false, in: .page))
            controller.addScriptMessageHandler(BrowserNotificationHandler(self), contentWorld: .page, name: BrowserWebNotifications.handler)
        }
        // Saved passwords: their own world and handler, never the page's.
        BrowserLoginScript.install(in: controller, handler: WeakMessageHandler(self))
        webView.navigationDelegate = self
        webView.uiDelegate = self
        network.attach(to: webView, scripts: controller)
        // A request newly failed: the tab's attention (Stage 8 (c)).
        networkWatch = network.$log.sink { [weak self] log in
            MainActor.assumeIsolated { self?.noteFailures(log) }
        }
        webView.allowsBackForwardNavigationGestures = true
        webView.allowsMagnification = true
        // Safari's Web Inspector, from the toolbar or a right-click.
        webView.isInspectable = true
        webView.setAccessibilityIdentifier("browserWebView")
        watcher = KeyValueWatcher(webView, ["URL", "title", "canGoBack", "canGoForward", "loading", "estimatedProgress"]) { [weak self] in
            MainActor.assumeIsolated { self?.syncState() }
        }
        BrowserParking.shared.park(webView)
    }

    /// The address the page last committed to, and one an agent's guard
    /// stopped: WebKit leaves a cancelled redirect's target as its URL, so
    /// a page that never loaded there said it had (the tab and the agent's
    /// next read alike). Until the next load starts, the page is where it
    /// committed.
    private var committed: URL?
    private var stoppedAt: URL?

    private func syncState() {
        // Nothing loaded yet: its kept address and title stand.
        guard !isSuspended else { return }
        let shown = stoppedAt != nil && webView.url == stoppedAt ? committed : webView.url
        if url != shown { url = shown }
        loginsItemChanged()
        if title != webView.title ?? "" { title = webView.title ?? "" }
        if canGoBack != webView.canGoBack { canGoBack = webView.canGoBack }
        if canGoForward != webView.canGoForward { canGoForward = webView.canGoForward }
        if isLoading != webView.isLoading { isLoading = webView.isLoading }
        if progress != webView.estimatedProgress { progress = webView.estimatedProgress }
    }

    /// Made in a suspended page's place (`BrowserWorkspace.suspend`, or a
    /// session's suspended page): nothing loads; its tab says `url` and `title`.
    package func holdSuspended(url: URL, title: String) {
        isSuspended = true
        self.url = url
        self.title = title
    }

    /// A suspended page shown: its address loads again.
    package func wake() {
        guard isSuspended else { return }
        isSuspended = false
        if let url { load(url) }
    }

    package func close() {
        isClosed = true
        watcher = nil
        networkWatch = nil
        (webView as? BrowserWebView)?.onAskAboutElement = nil
        network.detach(from: webView)
        webView.stopLoading()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "overterm", contentWorld: .page)
        webView.configuration.userContentController.removeScriptMessageHandler(forName: Self.trustHandler, contentWorld: .page)
        webView.configuration.userContentController.removeScriptMessageHandler(forName: BrowserElementPicker.handler, contentWorld: BrowserElementPick.world)
        if !isPrivate { webView.configuration.userContentController.removeScriptMessageHandler(forName: BrowserWebNotifications.handler, contentWorld: .page) }
        BrowserLoginScript.uninstall(from: webView.configuration.userContentController)
        logins = BrowserPageLogins()
        onElementPicked = nil
        webView.removeFromSuperview()
        failLoads(CancellationError())
        // WebKit waits on every one: each is answered, as cancelled.
        while let open = dialogs.first { answer(open.id, .cancel) }
        for id in Array(scriptCalls.keys) { endScript(id, .failure(CancellationError())) }
    }

    /// What waits on the page ends now with `error`: a load waited for, a
    /// script's answer (browser Stage 5 — the page moved out of the tab
    /// whose agent waited). The page itself goes on as it was.
    package func endCalls(_ error: Error) {
        failLoads(error)
        for id in Array(scriptCalls.keys) { endScript(id, .failure(error)) }
    }

    // MARK: Navigation

    package func load(_ url: URL) {
        // Asked for by the person (or for them, or an agent's checked
        // navigate): its own load is never held by an agent's guard.
        personLoad = url
        loadUnmarked(url)
    }

    /// A load the page itself made (a stopped navigation followed once
    /// allowed): held by an agent's guard as the page's own are.
    package func loadAsPage(_ url: URL) { loadUnmarked(url) }

    /// The load `load` marked, until its navigation's policy is asked.
    private var personLoad: URL?

    private func loadUnmarked(_ url: URL) {
        if url.isFileURL {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        } else {
            webView.load(URLRequest(url: url))
        }
        // Where the page is going, and that it is loading, now: WebKit's own
        // values reach these a turn later (`KeyValueWatcher`). A second link
        // opened in that turn saw a page with no address — the link to
        // another site took the place of the first (BROW-U5) — and the
        // address alone, set early, said a page not yet loading had loaded
        // it: whoever waited for "at the address and not loading" went on
        // before the load began (Empty Caches emptied, then the page cached).
        stoppedAt = nil
        syncState()
        if self.url != url { self.url = url }
    }

    /// Loads `url` and waits for it (or `timeout`): what an agent's
    /// navigate does before it reads the page.
    package func navigate(_ url: URL, timeout: TimeInterval = 20) async throws {
        load(url)
        try await waitForLoad(timeout: timeout)
    }

    package func waitForLoad(timeout: TimeInterval = 20) async throws {
        guard webView.isLoading else { return }
        let id = UUID()
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            loads.append((id, continuation))
            DispatchQueue.main.asyncAfter(deadline: .now() + timeout) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self, let index = self.loads.firstIndex(where: { $0.id == id }) else { return }
                    self.loads.remove(at: index).continuation.resume(throwing: BrowserError.timedOut)
                }
            }
        }
    }

    private func finishLoads() {
        let waiting = loads
        loads = []
        waiting.forEach { $0.continuation.resume() }
    }

    func failLoads(_ error: Error) {
        let waiting = loads
        loads = []
        waiting.forEach { $0.continuation.resume(throwing: error) }
    }

    package func goBack() { webView.goBack() }
    package func goForward() { webView.goForward() }
    package func reload() { webView.reload() }
    package func stop() { webView.stopLoading() }

    package func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        // A new page: its console is the one that matters — kept under a
        // line naming the new page when Preserve Log is on.
        errorCount = 0
        loginsProvisionalStarted()
        // The page Overterm shows in a failed load's place is that load
        // still: what it said and counted stays.
        if ownPageLoading {
            ownPageLoading = false
        } else {
            attention.pageLoaded()
            failedLoad = nil
            if unseenProblems != 0 { unseenProblems = 0 }
        }
        // The certificate page's buttons are for that page only: set as
        // its own load starts, gone at the next.
        trustPage = pendingTrustPage
        pendingTrustPage = nil
        if Self.preservesLog, !console.isEmpty {
            log(Self.navigationLevel, "Navigated to \(webView.url?.absoluteString ?? "a new page")")
        } else {
            console = []
        }
    }

    package func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        committed = webView.url
        stoppedAt = nil
        // A new document: the picker's layer went with the old one.
        endElementPick()
        loginsCommitted()
        syncState()
        // The site's zoom, as it was left (BROW-U12).
        if let site = BrowserZoom.site(of: webView.url) {
            let zoom = CGFloat(BrowserZoom.zoom(for: site))
            if webView.pageZoom != zoom { webView.pageZoom = zoom }
        }
    }

    package func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        loginsProvisionalEnded()
        finishLoads()
    }

    package func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        log("error", "Load failed: \(error.localizedDescription)")
        loginsProvisionalEnded()
        loadFailed(error as NSError, own: false)
        finishLoads()
    }

    package func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let nsError = error as NSError
        loginsProvisionalEnded()
        // A link that only started a download, or a cancelled load, isn't a failure to show.
        // WebKit's 102 is a load its policy stopped (an agent's off-host
        // navigation, a download): nothing to show either.
        if BrowserTrust.isCertificateError(nsError), showTrustPage(for: nsError) {
            log("error", "Couldn't load \(nsError.userInfo[NSURLErrorFailingURLStringErrorKey] ?? ""): its certificate isn't trusted")
            loadFailed(nsError, own: true)
        } else if nsError.code != NSURLErrorCancelled, !(nsError.domain == "WebKitErrorDomain" && nsError.code == 102) {
            log("error", "Couldn't load \(nsError.userInfo[NSURLErrorFailingURLStringErrorKey] ?? ""): \(error.localizedDescription)")
            webView.loadHTMLString(Self.errorPage(error.localizedDescription), baseURL: nil)
            loadFailed(nsError, own: true)
        }
        finishLoads()
    }

    /// target=_blank and window.open: in this browser, not a new window.
    package func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let open = onOpenPage { return open(configuration, navigationAction.request.url) }
        // A page's window.open: the page's, so held like any of its navigations.
        if let url = navigationAction.request.url { loadUnmarked(url) }
        return nil
    }

    package func webView(
        _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void
    ) {
        // mailto:, tel:, an app's own scheme: the system's.
        // An extension's own page (its options) loads in a page that has its controller.
        if let url = navigationAction.request.url, let scheme = url.scheme?.lowercased(),
            !["http", "https", "file", "about", "data", "blob", "javascript"].contains(scheme),
            !BrowserExtensions.isExtensionPage(url, in: webView)
        {
            onOpenExternally?(url)
            return decisionHandler(.cancel)
        }
        // An agent's step sending the page to a host it may not use: stopped
        // here, before the request leaves — a link, a form's POST, a script,
        // a server's redirect alike. A frame inside the page isn't the page.
        let mainFrame = navigationAction.targetFrame?.isMainFrame ?? true
        let url = navigationAction.request.url
        // The person's load (`load`), its first main-frame navigation: theirs, never held.
        let personal = mainFrame && personLoad != nil && personLoad?.host == url?.host && personLoad?.port == url?.port
        if mainFrame { personLoad = nil }
        // Only the top-level page: a frame's, a fetch's or an image's request
        // isn't a navigation of the page and isn't held here (docs/architecture.md).
        if let allows = agentGuard, mainFrame, !personal, let url, !allows(url) {
            onAgentBlocked?(BlockedNavigation(url: url, method: navigationAction.request.httpMethod ?? "GET", page: ObjectIdentifier(self)))
            decisionHandler(.cancel)
            stoppedAt = url
            syncState()
            // Nothing loads now: whoever waits for the load is told it is over.
            finishLoads()
            return
        }
        // `<a download>`: a file to keep, not a page (`BrowserDownloads`).
        decisionHandler(navigationAction.shouldPerformDownload ? .download : .allow)
    }

    // MARK: The console

    package func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? [String: Any] else { return }
        if message.name == Self.trustHandler { return trustMessage(body, mainFrame: message.frameInfo.isMainFrame) }
        if message.name == BrowserElementPicker.handler {
            return pickMessage(body, mainFrame: message.frameInfo.isMainFrame, world: message.world)
        }
        if message.name == BrowserLoginScript.handler { return loginMessage(body, frame: message.frameInfo, world: message.world) }
        log(body["level"] as? String ?? "log", body["message"] as? String ?? "", uncaught: body["uncaught"] as? Bool ?? false)
    }

    package func log(_ level: String, _ message: String, uncaught: Bool = false) {
        nextEntry += 1
        console.append(ConsoleEntry(id: nextEntry, level: level, message: String(message.prefix(4000)), time: Date(), uncaught: uncaught))
        if console.count > Self.consoleLimit { console.removeFirst(console.count - Self.consoleLimit) }
        if level == "error" {
            errorCount += 1
            // Only what nobody caught is news for the tab, once a load.
            if uncaught, let note = attention.uncaught(message) { onProblem?(note) }
        }
    }

    /// The page's own load failed outright — a dev server that died
    /// behind a background tab: news for its tab as an uncaught error is,
    /// once a load. `own`: a page of Overterm's loads in its place.
    private func loadFailed(_ error: NSError, own: Bool) {
        let address = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL ?? webView.url
        if own { ownPageLoading = true }
        failedLoad = address ?? failedLoad
        if let note = attention.loadFailed(address: address, reason: error.localizedDescription) { onProblem?(note) }
    }

    /// The window marked the page's tab for a problem nobody was looking at.
    package func problemUnseen() { unseenProblems += 1 }

    /// The page's tab was looked at.
    package func problemsSeen() { if unseenProblems != 0 { unseenProblems = 0 } }

    /// The log's failed requests went up: the newest is said.
    private func noteFailures(_ log: BrowserNetworkLog) {
        let failed = log.failedCount
        defer { failedSeen = failed }
        guard failed > failedSeen, let request = log.requests.last(where: \.isFailed) else { return }
        // The page's own document never answered: that is the load failing, said by `loadFailed`.
        if request.mainFrame, request.kind == .document, request.status == nil { return }
        if let note = attention.failed(method: request.method, path: request.url.path, status: BrowserNetworkText.status(request)) { onProblem?(note) }
    }

    /// The element a right-click was on — or `selector`'s, the inspector's
    /// selection — as the page has it now; nil when it's gone.
    package func describeElement(selector: String? = nil) async throws -> BrowserAgentBrief.Element? {
        let answer = try await webView.callAsyncJavaScript(
            BrowserElementPick.describeScript, arguments: ["selector": selector ?? NSNull()], in: nil, contentWorld: BrowserElementPick.world)
        guard let json = answer as? String, let data = json.data(using: .utf8) else { return nil }
        return try JSONDecoder().decode(BrowserAgentBrief.Element.self, from: data)
    }

    package func clearConsole() {
        console = []
        errorCount = 0
    }

    /// The console as text, for an agent: `[error] message`, oldest first.
    package func consoleText(onlyErrors: Bool = false, limit: Int = 200) -> String {
        let entries = console.filter { !onlyErrors || $0.level == "error" || $0.level == "warn" }.suffix(limit)
        return entries.map { "[\($0.level)] \($0.message)" }.joined(separator: "\n")
    }

    // MARK: For agents

    /// The page as an agent reads it: title, address, its visible text,
    /// and each control it can act on, with a ref (`e3`) to click or type
    /// into — refs hold until the next snapshot.
    package func snapshot() async throws -> String {
        let raw = try await pageScript(Self.snapshotScript, in: BrowserAgentWorld.world)
        guard let json = raw, let data = json.data(using: .utf8),
            let page = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { throw BrowserError.script("The page didn't answer.") }
        return Self.describe(page)
    }

    /// The mask a secret field's value is given (MCP-G2).
    package static let secretMask = "‹hidden›"

    /// The snapshot as text. A field that holds a secret — a password, a
    /// one-time code, a card's number, by its type, its `autocomplete` or
    /// its name — says only whether it is filled: the script masks it, and
    /// this masks it again whatever the page's own scripts did to that one.
    /// Pure.
    package static func describe(_ page: [String: Any]) -> String {
        var out = "Page: \(page["title"] as? String ?? "")\nURL: \(page["url"] as? String ?? "")\n"
        if let elements = page["elements"] as? [[String: Any]], !elements.isEmpty {
            out += "\nControls (use the ref):\n"
            for element in elements {
                let role = element["role"] as? String ?? ""
                let name = element["name"] as? String ?? ""
                var line = "- [\(element["ref"] as? String ?? "")] \(role) “\(name)”"
                let secret = element["secret"] as? Bool == true || role.contains("[password]") || isSecretField(name: name)
                if let value = element["value"] as? String, !value.isEmpty {
                    line += " value=“\(secret ? secretMask : value)”"
                }
                // Checked, disabled, expanded… (BROW-G7).
                if let states = element["states"] as? [String], !states.isEmpty { line += " (\(states.joined(separator: ", ")))" }
                // A select's choices, the chosen marked; never a secret field's.
                if !secret, let options = element["options"] as? [[String: Any]], !options.isEmpty {
                    let said = options.map { option -> String in
                        let text = option["t"] as? String ?? ""
                        return option["s"] as? Bool == true ? "“\(text)” (selected)" : "“\(text)”"
                    }
                    line += " options: " + said.joined(separator: ", ")
                    if let more = element["moreOptions"] as? Int, more > 0 { line += " and \(more) more" }
                }
                out += line + "\n"
            }
        }
        // What the snapshot left out, said rather than dropped (BROW-G7).
        if let more = page["more"] as? Int, more > 0 { out += "(\(more) more controls not listed)\n" }
        if let unread = page["unread"] as? Int, unread > 0 {
            let hosts = page["unreadHosts"] as? [String] ?? []
            out += "(\(unread) frames from other sites not read" + (hosts.isEmpty ? "" : ": " + hosts.joined(separator: ", ")) + ")\n"
        }
        // Where it looked (Stage 9): open shadow roots — closed ones too on
        // macOS 27 — and same-origin frames.
        let shadows = (page["shadows"] as? NSNumber)?.intValue ?? 0
        let frames = (page["frames"] as? NSNumber)?.intValue ?? 0
        if shadows > 0 || frames > 0 {
            out += "(read through \(shadows) shadow root\(shadows == 1 ? "" : "s") and \(frames) same-origin frame\(frames == 1 ? "" : "s"))\n"
        }
        out += "\nText:\n\(page["text"] as? String ?? "")"
        if let total = page["textCut"] as? Int, total > 0 { out += "\n(text cut at \(snapshotTextLimit) of \(total) characters)" }
        return out
    }

    /// The most of the page's text a snapshot gives.
    package static let snapshotTextLimit = 8000

    /// A field's name that says it holds a secret.
    package nonisolated static func isSecretField(name: String) -> Bool {
        name.range(of: #"(?i)pass(word|code|phrase)?\b|\bpwd|\botp\b|one.?time|\bcvc|\bcvv|card.?number|security.?code|\bpin\b|secret|token|api.?key"#, options: .regularExpression)
            != nil
    }

    package func click(ref: String) async throws {
        let answer = try await agentRun(BrowserAgentScripts.click, ["ref": ref])
        guard answer == "ok" else { throw BrowserError.noElement(ref) }
    }

    /// Types `text` into a field (replacing what is there) the way a
    /// framework notices — its own value setter, then input and change.
    package func type(ref: String, text: String, submit: Bool) async throws {
        let answer = try await agentRun(BrowserAgentScripts.type, ["ref": ref, "text": text, "submit": submit])
        guard answer == "ok" else { throw BrowserError.noElement(ref) }
    }

    /// Runs JavaScript in the page's own world; its value (JSON for
    /// objects) as text. Ended at once when the page opens a dialog.
    package func evaluate(_ script: String) async throws -> String {
        let value = try await pageScript(
            """
            const value = await (async () => { return eval(source); })();
            if (value === undefined) return 'undefined';
            if (typeof value === 'string') return value;
            try { return JSON.stringify(value, null, 2); } catch (e) { return String(value); }
            """, arguments: ["source": script])
        return value ?? "undefined"
    }

    /// What is on screen, as a PNG — masked (`ScreenshotMask`) unless
    /// `values` is nil: the secret places read first, then the snapshot,
    /// then the boxes. `values`: the tab's environment's secret values.
    /// When the places can't be read, or the page keeps moving under the
    /// read, it throws: no picture leaves unmasked.
    package func screenshot(masking values: [String]?) async throws -> PageScreenshot {
        try await Self.screenshot(of: webView, masking: values) { [weak self] script, arguments in
            guard let self else { throw BrowserError.script("The page closed.") }
            return try await self.pageScript(script, arguments: arguments, in: ScreenshotMask.world)
        }
    }

    /// `screenshot(masking:)` of any web view: `run` runs a script in
    /// `ScreenshotMask.world` (the page's own calls go through its dialog
    /// check; Capture All Sizes' offscreen view calls WebKit directly).
    package static func screenshot(
        of webView: WKWebView, masking values: [String]?, run: @MainActor (String, [String: Any]) async throws -> String?
    ) async throws -> PageScreenshot {
        guard let values else { return PageScreenshot(png: try await snapshotPNG(of: webView, boxes: nil).png) }
        func maskJSON<T: Decodable>(_ script: String, as type: T.Type, arguments: [String: Any] = [:]) async throws -> T {
            let answer = try await run(script, arguments)
            guard let text = answer, let data = text.data(using: .utf8) else { throw BrowserError.script("The page didn't answer.") }
            return try JSONDecoder().decode(T.self, from: data)
        }
        for _ in 0..<3 {
            let scan: ScreenshotMask.Scan
            do {
                scan = try await maskJSON(ScreenshotMask.scanScript, as: ScreenshotMask.Scan.self)
            } catch {
                throw BrowserError.script("The page's secret fields couldn't be read, so no screenshot was taken (\(error.localizedDescription)).")
            }
            var regions = scan.fields.filter { ScreenshotMask.isSensitive($0, values: values) }.map { [$0.rect] }
            var asked: [[Int]] = []
            for node in scan.texts {
                for range in ScreenshotMask.textRanges(node.t, values: values) { asked.append([node.k, range.location, NSMaxRange(range)]) }
            }
            if !asked.isEmpty {
                let rects: [[[Double]]]?
                do {
                    rects = try await maskJSON(ScreenshotMask.rectsScript, as: [[[Double]]]?.self, arguments: ["ranges": asked])
                } catch {
                    throw BrowserError.script("The page's secret text couldn't be placed, so no screenshot was taken (\(error.localizedDescription)).")
                }
                // The page changed between the two reads: read it again.
                guard let rects else { continue }
                regions += rects.map { $0.compactMap { $0.count == 4 ? CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) : nil } }
            }
            let distinct = ScreenshotMask.distinct(regions)
            let viewport = CGSize(width: scan.vw, height: scan.vh)
            let (png, _) = try await snapshotPNG(of: webView, boxes: { ScreenshotMask.pixelRects(distinct, viewport: viewport, image: $0) })
            // Scrolled or resized while it was taken: the boxes may be off.
            let place = try? await maskJSON(ScreenshotMask.placeScript, as: [Double].self)
            guard place == [scan.vw, scan.vh, scan.sx, scan.sy] else { continue }
            return PageScreenshot(png: png, hidden: distinct.count, masked: true, unreadFrames: scan.unread)
        }
        throw BrowserError.script("The page kept moving while its secrets were being found, so no screenshot was taken.")
    }

    /// The snapshot as a PNG, `boxes` (given the picture's pixel size)
    /// drawn over it.
    private static func snapshotPNG(of webView: WKWebView, boxes: ((CGSize) -> [CGRect])?) async throws -> (png: Data, size: CGSize) {
        let image = try await webView.takeSnapshot(configuration: nil)
        guard let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff), let cgImage = bitmap.cgImage
        else { throw BrowserError.script("No screenshot.") }
        let size = CGSize(width: cgImage.width, height: cgImage.height)
        guard let boxes else {
            guard let png = bitmap.representation(using: .png, properties: [:]) else { throw BrowserError.script("No screenshot.") }
            return (png, size)
        }
        guard let drawn = ScreenshotMask.draw(boxes(size), on: cgImage), let png = ScreenshotMask.png(drawn)
        else { throw BrowserError.script("The screenshot's secrets couldn't be boxed, so it was not taken.") }
        return (png, size)
    }

    // MARK: Scripts

    /// Every console call, uncaught error and unhandled rejection, to
    /// the app as well as to the page's own console.
    package static let consoleScript = """
        (function () {
          if (window.__overtermConsole) return;
          window.__overtermConsole = true;
          // WebKit's stack leaves the message out: both, the message first.
          const said = e => {
            const head = String(e), stack = e.stack || '';
            return stack.includes(e.message || head) ? stack : head + (stack ? '\\n' + stack : '');
          };
          const send = (level, args, uncaught) => {
            try {
              const message = Array.from(args).map(a => {
                if (typeof a === 'string') return a;
                if (a instanceof Error) return said(a);
                try { return JSON.stringify(a); } catch (e) { return String(a); }
              }).join(' ');
              window.webkit.messageHandlers.overterm.postMessage({level, message, uncaught: uncaught === true});
            } catch (e) {}
          };
          for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
            const original = console[level];
            console[level] = function (...args) { send(level, args); return original.apply(this, args); };
          }
          window.addEventListener('error', e => {
            const where = e.filename ? ` (${e.filename}:${e.lineno}${e.colno ? ':' + e.colno : ''})` : '';
            const stack = e.error && e.error.stack ? '\\n' + e.error.stack : '';
            send('error', [e.message + where + stack], true);
          });
          window.addEventListener('unhandledrejection', e => {
            const r = e.reason;
            send('error', ['Unhandled rejection: ' + (r instanceof Error ? said(r) : r && (r.stack || r.message) || r)], true);
          });
        })();
        """

    /// The snapshot's script: `BrowserAgentScripts.snapshot` after its
    /// prelude, run in the agent's world (closed shadow roots too on
    /// macOS 27) — controls with refs and states, and text, through shadow
    /// roots (`el.shadowRoot`) and same-origin frames (`contentDocument`);
    /// a secret field (`el.type === 'password'`…) only whether it is filled.
    package static var snapshotScript: String { BrowserAgentScripts.prelude + BrowserAgentScripts.snapshot }

    private static func errorPage(_ message: String) -> String {
        let escaped = message.replacingOccurrences(of: "&", with: "&amp;", options: .literal).replacingOccurrences(of: "<", with: "&lt;", options: .literal)
        return """
            <html><body style="font: 14px -apple-system; color: #999; background: #1e1f22; display: flex; align-items: center;
            justify-content: center; height: 90vh; text-align: center"><div><div style="font-size: 32px">⚠︎</div>
            <p>\(escaped)</p><p style="font-size: 12px">Is the server running?</p></div></body></html>
            """
    }
}

package enum BrowserError: LocalizedError {
    case timedOut
    case noElement(String)
    case script(String)
    case noBrowser
    case noTab(Int)
    /// The page waits on a sheet only the person answers (`BrowserPageDialog.agentSentence`).
    case dialog(String)
    /// The person moved the page out of the agent's tab, to the window's
    /// Browser Page (browser Stage 5): a call on it ends with this.
    case moved
    /// The page is kept across tabs (BROW-N8): no agent's tool reaches it.
    case kept
    /// The person moved the page into another terminal tab (BROW-N8).
    case movedToTab
    /// The person pressed Stop in the driving band (browser UX).
    case stoppedByPerson
    /// The person took the page over (browser UX).
    case takenOver

    package var errorDescription: String? {
        switch self {
        case .timedOut: "The page took too long to load."
        case .noElement(let ref): "No element \(ref) — take a new snapshot; refs change with the page."
        case .script(let message): message
        case .noBrowser: "No browser for this tab — is Settings ▸ Browser on?"
        case .noTab(let index): "No tab \(index) — browser_tabs lists them."
        case .dialog(let sentence): sentence
        case .moved: BrowserMove.movedOut
        case .kept: BrowserKeptPage.agentRefusal
        case .movedToTab: BrowserKeptPage.movedToOtherTab
        case .stoppedByPerson: BrowserDriving.stoppedByPerson
        case .takenOver: BrowserDriving.takenOverInFlight
        }
    }
}

/// KVO on the web view, outside the main actor: WebKit reports some of
/// these from its own threads, and a handler written in a @MainActor type
/// traps there (CLAUDE.md — dispatch_assert_queue: it took the app down as
/// the first page loaded). Every change asks for a read on the main queue.
package final class KeyValueWatcher: NSObject, @unchecked Sendable {
    private let object: NSObject
    private let keys: [String]
    private let changed: @Sendable () -> Void

    package init(_ object: NSObject, _ keys: [String], changed: @escaping @Sendable () -> Void) {
        self.object = object
        self.keys = keys
        self.changed = changed
        super.init()
        for key in keys { object.addObserver(self, forKeyPath: key, options: [], context: nil) }
    }

    deinit {
        for key in keys { object.removeObserver(self, forKeyPath: key) }
    }

    package override func observeValue(forKeyPath keyPath: String?, of object: Any?, change: [NSKeyValueChangeKey: Any]?, context: UnsafeMutableRawPointer?) {
        DispatchQueue.main.async(execute: changed)
    }
}

/// WKUserContentController holds its handler strongly; this keeps the
/// session from living forever through it.
@MainActor
private final class WeakMessageHandler: NSObject, WKScriptMessageHandler {
    weak var target: WKScriptMessageHandler?

    init(_ target: WKScriptMessageHandler) { self.target = target }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        target?.userContentController(controller, didReceive: message)
    }
}

/// Where a tab's page waits while its tab isn't showing: a window off every
/// screen, so the page keeps rendering (an agent's screenshot of a
/// background tab isn't blank) and its timers keep running.
@MainActor
package final class BrowserParking {
    package static let shared = BrowserParking()
    private let window: NSWindow

    private init() {
        window = NSWindow(
            contentRect: NSRect(x: -30000, y: -30000, width: 1280, height: 800), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.ignoresMouseEvents = true
        window.hasShadow = false
        window.collectionBehavior = [.transient, .ignoresCycle, .stationary]
        window.contentView = NSView(frame: NSRect(x: 0, y: 0, width: 1280, height: 800))
        window.orderFrontRegardless()
        window.orderBack(nil)
    }

    package func park(_ view: WKWebView) {
        guard let content = window.contentView, view.superview !== content else { return }
        view.removeFromSuperview()
        view.translatesAutoresizingMaskIntoConstraints = true
        // A page in Device Mode keeps its device's size, so it is laid out
        // at the same width while it is away.
        if !BrowserDeviceEmulation.emulated.contains(view) {
            view.frame = content.bounds
            view.autoresizingMask = [.width, .height]
        }
        content.addSubview(view)
    }

    package func holds(_ view: WKWebView) -> Bool { view.window === window }
}
