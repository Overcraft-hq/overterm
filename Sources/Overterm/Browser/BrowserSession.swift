import AppKit
import Combine
import WebKit

/// One tab's browser: a WKWebView (the system's WebKit — nothing bundled),
/// what it shows, what its page logged, and what an agent can do with it.
/// It lives as long as the tab, shown in the browser column while its tab
/// is selected and parked off screen otherwise — so its page keeps running
/// and an agent in a background tab can still use it.
@MainActor
package final class BrowserSession: NSObject, ObservableObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, WKDownloadDelegate {
    package struct ConsoleEntry: Equatable, Identifiable {
        package let id: Int
        package let level: String
        package let message: String
        package let time: Date
    }

    package let webView: WKWebView
    @Published package private(set) var url: URL?
    @Published package private(set) var title = ""
    @Published package private(set) var canGoBack = false
    @Published package private(set) var canGoForward = false
    @Published package private(set) var isLoading = false
    @Published package private(set) var progress = 0.0
    @Published package private(set) var console: [ConsoleEntry] = []
    @Published package private(set) var errorCount = 0
    /// The page's `fetch` and XHR requests, newest last, masked (BROW-G6).
    @Published package private(set) var network: [BrowserRequest] = []
    /// How many of them failed since the page loaded: the console strip's.
    @Published package private(set) var failedRequests = 0
    /// A link to another app's scheme (mailto:, tel:) — handed to the system.
    package var onOpenExternally: ((URL) -> Void)?
    /// Reload on save for this page alone (BROW-G10): nil follows
    /// Settings ▸ Browser, else the page's tab menu set it.
    package var reloadsOnSave: Bool?
    /// Where the page's file picker opens: its tab's checkout (BROW-G1).
    package var fileFolder: () -> URL? = { nil }
    /// Where the last download was saved, once it finished (BROW-G1).
    @Published package private(set) var lastDownload: URL?
    /// target=_blank, window.open: a new page in the same browser (its tab
    /// strip), made with WebKit's configuration so the opener can talk to it.
    package var onOpenPage: ((WKWebViewConfiguration, URL?) -> WKWebView?)?
    /// While an agent's call runs (P11, `AgentBrowser.agentGuard`): false
    /// for a main-frame navigation's URL stops it before it is sent, and
    /// `onAgentBlocked` hears of it.
    package var agentGuard: ((URL) -> Bool)?
    package var onAgentBlocked: ((BlockedNavigation) -> Void)?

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
    package init(configuration given: WKWebViewConfiguration? = nil, dataStore: WKWebsiteDataStore? = nil) {
        let configuration = given ?? WKWebViewConfiguration()
        if given == nil { configuration.websiteDataStore = dataStore ?? BrowserDataStores.shared }
        configuration.preferences.isElementFullscreenEnabled = true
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
        configuration.userContentController = controller
        webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 1280, height: 800), configuration: configuration)
        super.init()
        controller.add(WeakMessageHandler(self), contentWorld: .page, name: "overterm")
        webView.navigationDelegate = self
        webView.uiDelegate = self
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
        let shown = stoppedAt != nil && webView.url == stoppedAt ? committed : webView.url
        if url != shown { url = shown }
        if title != webView.title ?? "" { title = webView.title ?? "" }
        if canGoBack != webView.canGoBack { canGoBack = webView.canGoBack }
        if canGoForward != webView.canGoForward { canGoForward = webView.canGoForward }
        if isLoading != webView.isLoading { isLoading = webView.isLoading }
        if progress != webView.estimatedProgress { progress = webView.estimatedProgress }
    }

    package func close() {
        watcher = nil
        webView.stopLoading()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "overterm", contentWorld: .page)
        webView.removeFromSuperview()
        failLoads(CancellationError())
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

    private func failLoads(_ error: Error) {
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
        failedRequests = 0
        if !Self.preservesLog { network = [] }
        if Self.preservesLog, !console.isEmpty {
            log(Self.navigationLevel, "Navigated to \(webView.url?.absoluteString ?? "a new page")")
        } else {
            console = []
        }
    }

    package func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        committed = webView.url
        stoppedAt = nil
        syncState()
        // The site's zoom, as it was left (BROW-U12).
        if let site = BrowserZoom.site(of: webView.url) {
            let zoom = CGFloat(BrowserZoom.zoom(for: site))
            if webView.pageZoom != zoom { webView.pageZoom = zoom }
        }
    }

    package func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finishLoads() }

    package func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        log("error", "Load failed: \(error.localizedDescription)")
        finishLoads()
    }

    package func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let nsError = error as NSError
        // A link that only started a download, or a cancelled load, isn't a failure to show.
        // WebKit's 102 is a load its policy stopped (an agent's off-host
        // navigation, a download): nothing to show either.
        if nsError.code != NSURLErrorCancelled, !(nsError.domain == "WebKitErrorDomain" && nsError.code == 102) {
            log("error", "Couldn't load \(nsError.userInfo[NSURLErrorFailingURLStringErrorKey] ?? ""): \(error.localizedDescription)")
            webView.loadHTMLString(Self.errorPage(error.localizedDescription), baseURL: nil)
            // A dev server's self-signed certificate: offered on this Mac's own servers only.
            if BrowserPageAsks.isCertificateError(nsError), let failing = nsError.userInfo[NSURLErrorFailingURLErrorKey] as? URL,
                BrowserPageAsks.offersProceed(failing)
            {
                offerProceed(to: failing)
            }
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
        if let url = navigationAction.request.url, let scheme = url.scheme?.lowercased(),
            !["http", "https", "file", "about", "data", "blob", "javascript"].contains(scheme)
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
        // A link with `download`: saved where the person says, not shown.
        decisionHandler(navigationAction.shouldPerformDownload ? .download : .allow)
    }

    // MARK: What the page asks (BROW-G1)

    /// The window the page shows in; nil while it is parked — a page in a
    /// tab that isn't showing never puts up a sheet.
    private var shownWindow: NSWindow? {
        guard let window = webView.window, !BrowserParking.shared.holds(webView) else { return nil }
        return window
    }

    /// A scenario's answers in place of the sheets: a `prompt()`'s text,
    /// a sign-in for a site, the files picked (given multiple, folders),
    /// where a download goes.
    package static var promptStandIn: ((String, String?) -> String?)?
    package static var signInStandIn: ((String) -> (user: String, password: String)?)?
    package static var filesStandIn: ((Bool, Bool) -> [URL]?)?
    package static var downloadStandIn: ((String) -> URL?)?

    package func webView(
        _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationResponsePolicy) -> Void
    ) {
        let disposition = (navigationResponse.response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition")
        decisionHandler(BrowserPageAsks.downloads(canShow: navigationResponse.canShowMIMEType, disposition: disposition) ? .download : .allow)
    }

    package func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    package func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        download.delegate = self
    }

    /// Where each download goes, once the person said.
    private var downloads: [ObjectIdentifier: URL] = [:]

    package func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping @MainActor @Sendable (URL?) -> Void
    ) {
        let name = BrowserPageAsks.downloadName(suggestedFilename)
        let id = ObjectIdentifier(download)
        if let standIn = Self.downloadStandIn {
            let url = standIn(name)
            if let url { downloads[id] = url }
            return completionHandler(url)
        }
        guard let window = shownWindow else {
            log("warn", "The download of \(name) didn't start: its page isn't showing.")
            return completionHandler(nil)
        }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = name
        panel.canCreateDirectories = true
        panel.directoryURL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
        panel.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                guard response == .OK, let url = panel.url else { return completionHandler(nil) }
                // The panel asked before replacing it; WebKit won't write over a file.
                try? FileManager.default.removeItem(at: url)
                self?.downloads[id] = url
                completionHandler(url)
            }
        }
    }

    package func downloadDidFinish(_ download: WKDownload) {
        guard let url = downloads.removeValue(forKey: ObjectIdentifier(download)) else { return }
        log("info", "Downloaded \(url.lastPathComponent) to \(url.deletingLastPathComponent().path)")
        lastDownload = url
    }

    package func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        let name = downloads.removeValue(forKey: ObjectIdentifier(download))?.lastPathComponent ?? "a file"
        log("error", "The download of \(name) failed: \(error.localizedDescription)")
    }

    /// `<input type=file>`: an open panel at the tab's checkout.
    package func webView(
        _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable ([URL]?) -> Void
    ) {
        if let standIn = Self.filesStandIn {
            return completionHandler(standIn(parameters.allowsMultipleSelection, parameters.allowsDirectories))
        }
        guard let window = shownWindow else { return completionHandler(nil) }
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        if let folder = fileFolder() { panel.directoryURL = folder }
        panel.beginSheetModal(for: window) { response in
            MainActor.assumeIsolated { completionHandler(response == .OK ? panel.urls : nil) }
        }
    }

    /// `prompt()`: a sheet with the page's question and its default text.
    /// A page that isn't showing is answered as a cancel.
    package func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable (String?) -> Void
    ) {
        log("info", "prompt: \(prompt)")
        if let standIn = Self.promptStandIn { return completionHandler(standIn(prompt, defaultText)) }
        guard let window = shownWindow else { return completionHandler(nil) }
        let alert = NSAlert()
        alert.messageText = prompt
        let field = NSTextField(string: defaultText ?? "")
        field.frame = NSRect(x: 0, y: 0, width: 300, height: 24)
        field.setAccessibilityLabel(prompt)
        alert.accessoryView = field
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { response in
            MainActor.assumeIsolated { completionHandler(response == .alertFirstButtonReturn ? field.stringValue : nil) }
        }
    }

    /// A sign-in the server asks for (Basic, Digest): a sheet whose answer
    /// lasts the session, never saved; a server whose untrusted certificate
    /// the person passed this run; anything else as WebKit would.
    package func webView(
        _ webView: WKWebView, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let space = challenge.protectionSpace
        switch space.authenticationMethod {
        case NSURLAuthenticationMethodServerTrust:
            if let trust = space.serverTrust, BrowserPageAsks.isPassed(host: space.host, port: space.port) {
                return completionHandler(.useCredential, URLCredential(trust: trust))
            }
            completionHandler(.performDefaultHandling, nil)
        case NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest:
            askSignIn(challenge, completionHandler)
        default:
            completionHandler(.performDefaultHandling, nil)
        }
    }

    private func askSignIn(
        _ challenge: URLAuthenticationChallenge,
        _ completionHandler: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let space = challenge.protectionSpace
        let site = BrowserPageAsks.site(host: space.host, port: space.port)
        guard challenge.previousFailureCount < BrowserPageAsks.signInAttempts else {
            log("error", "Signing in to \(site) failed.")
            return completionHandler(.cancelAuthenticationChallenge, nil)
        }
        if let standIn = Self.signInStandIn {
            guard challenge.previousFailureCount == 0, let answer = standIn(site) else { return completionHandler(.cancelAuthenticationChallenge, nil) }
            return completionHandler(.useCredential, URLCredential(user: answer.user, password: answer.password, persistence: .forSession))
        }
        guard let window = shownWindow else {
            log("warn", "\(site) asks to sign in; its page isn't showing.")
            return completionHandler(.cancelAuthenticationChallenge, nil)
        }
        let words = BrowserPageAsks.signIn(
            site: site, realm: space.realm, secure: space.receivesCredentialSecurely, failed: challenge.previousFailureCount > 0)
        let alert = NSAlert()
        alert.messageText = words.title
        alert.informativeText = words.detail
        let user = NSTextField(string: challenge.proposedCredential?.user ?? "")
        user.placeholderString = "User name"
        user.setAccessibilityLabel("User name")
        let password = NSSecureTextField(string: "")
        password.placeholderString = "Password"
        password.setAccessibilityLabel("Password")
        let fields = NSStackView(views: [user, password])
        fields.orientation = .vertical
        fields.spacing = 6
        fields.frame = NSRect(x: 0, y: 0, width: 260, height: 54)
        for field in [user, password] { field.widthAnchor.constraint(equalToConstant: 260).isActive = true }
        alert.accessoryView = fields
        alert.addButton(withTitle: "Sign In")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = user.stringValue.isEmpty ? user : password
        alert.beginSheetModal(for: window) { response in
            MainActor.assumeIsolated {
                guard response == .alertFirstButtonReturn else { return completionHandler(.cancelAuthenticationChallenge, nil) }
                completionHandler(.useCredential, URLCredential(user: user.stringValue, password: password.stringValue, persistence: .forSession))
            }
        }
    }

    /// A server on this Mac whose certificate isn't trusted: asked, and
    /// loaded anyway until Overterm quits when the person says so.
    private func offerProceed(to url: URL) {
        guard let window = shownWindow, window.attachedSheet == nil else { return }
        let question = BrowserPageAsks.proceedQuestion(url)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = question.title
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Proceed This Session")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                guard response == .alertFirstButtonReturn else { return }
                BrowserPageAsks.passCertificate(of: url)
                self?.load(url)
            }
        }
    }

    package func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable () -> Void
    ) {
        log("info", "alert: \(message)")
        let alert = NSAlert()
        alert.messageText = message
        if let window = webView.window, !BrowserParking.shared.holds(webView) {
            alert.beginSheetModal(for: window) { _ in completionHandler() }
        } else {
            completionHandler()
        }
    }

    package func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable (Bool) -> Void
    ) {
        log("info", "confirm: \(message)")
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        if let window = webView.window, !BrowserParking.shared.holds(webView) {
            alert.beginSheetModal(for: window) { completionHandler($0 == .alertFirstButtonReturn) }
        } else {
            completionHandler(true)
        }
    }

    // MARK: The console

    package func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? [String: Any] else { return }
        if body["kind"] as? String == "network" {
            nextEntry += 1
            guard let request = BrowserNetwork.request(from: body, id: nextEntry) else { return }
            return record(request)
        }
        log(body["level"] as? String ?? "log", body["message"] as? String ?? "")
    }

    /// A request the page made: kept (the newest `BrowserNetwork.limit`),
    /// and a failed one said in the console as an error.
    package func record(_ request: BrowserRequest) {
        network.append(request)
        if network.count > BrowserNetwork.limit { network.removeFirst(network.count - BrowserNetwork.limit) }
        guard request.failed else { return }
        failedRequests += 1
        log("error", request.line)
    }

    /// The requests as text, for an agent (`browser_network`).
    package func networkText(errorsOnly: Bool, limit: Int) -> String {
        BrowserNetwork.text(network, errorsOnly: errorsOnly, limit: limit)
    }

    private func log(_ level: String, _ message: String) {
        nextEntry += 1
        console.append(ConsoleEntry(id: nextEntry, level: level, message: String(message.prefix(4000)), time: Date()))
        if console.count > Self.consoleLimit { console.removeFirst(console.count - Self.consoleLimit) }
        if level == "error" { errorCount += 1 }
    }

    package func clearConsole() {
        console = []
        errorCount = 0
        failedRequests = 0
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
        let raw = try await webView.callAsyncJavaScript(Self.snapshotScript, arguments: [:], in: nil, contentWorld: .page)
        guard let json = raw as? String, let data = json.data(using: .utf8),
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
        if let unread = page["unread"] as? Int, unread > 0 { out += "(\(unread) frames from other sites not read)\n" }
        out += "\nText:\n\(page["text"] as? String ?? "")"
        if let total = page["textCut"] as? Int, total > 0 { out += "\n(text cut at \(snapshotTextLimit) of \(total) characters)" }
        return out
    }

    /// The most of the page's text a snapshot gives.
    package static let snapshotTextLimit = 8000

    /// A field's name that says it holds a secret.
    package static func isSecretField(name: String) -> Bool {
        name.range(of: #"(?i)pass(word|code|phrase)?\b|\bpwd|\botp\b|one.?time|\bcvc|\bcvv|card.?number|security.?code|\bpin\b|secret|token|api.?key"#, options: .regularExpression)
            != nil
    }

    package func click(ref: String) async throws {
        let answer = try await webView.callAsyncJavaScript(
            Self.rootsScript + """
                const el = overtermFind(ref);
                if (!el) return 'missing';
                el.scrollIntoView({block: 'center'});
                if (el.focus) el.focus();
                el.click();
                return 'ok';
                """, arguments: ["ref": ref], in: nil, contentWorld: .page)
        guard answer as? String == "ok" else { throw BrowserError.noElement(ref) }
    }

    /// Types `text` into a field (replacing what is there) the way a
    /// framework notices — its own value setter, then input and change.
    package func type(ref: String, text: String, submit: Bool) async throws {
        let answer = try await webView.callAsyncJavaScript(
            Self.rootsScript + """
                const el = overtermFind(ref);
                if (!el) return 'missing';
                const view = el.ownerDocument.defaultView || window;
                el.focus();
                if (el.isContentEditable) {
                  el.textContent = text;
                } else {
                  const proto = el.tagName === 'TEXTAREA' ? view.HTMLTextAreaElement.prototype
                    : el.tagName === 'SELECT' ? view.HTMLSelectElement.prototype : view.HTMLInputElement.prototype;
                  const setter = Object.getOwnPropertyDescriptor(proto, 'value');
                  if (setter && setter.set) { setter.set.call(el, text); } else { el.value = text; }
                }
                el.dispatchEvent(new Event('input', {bubbles: true}));
                el.dispatchEvent(new Event('change', {bubbles: true}));
                if (submit) {
                  const enter = {key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true};
                  el.dispatchEvent(new KeyboardEvent('keydown', enter));
                  el.dispatchEvent(new KeyboardEvent('keyup', enter));
                  if (el.form) { el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit(); }
                }
                return 'ok';
                """, arguments: ["ref": ref, "text": text, "submit": submit], in: nil, contentWorld: .page)
        guard answer as? String == "ok" else { throw BrowserError.noElement(ref) }
    }

    /// A key pressed in the page (BROW-G7): on `ref`'s control, else on
    /// what has the focus. The page's own handlers hear keydown and keyup;
    /// of the browser's own actions only Enter's (a field's form submitted,
    /// a button or link pressed) and Space's on a button are done, since
    /// a script's key events carry none.
    package func press(key: String, ref: String?) async throws {
        guard let spec = BrowserKeys.event(for: key) else { throw BrowserError.script(BrowserKeys.unknown(key)) }
        let answer = try await webView.callAsyncJavaScript(
            Self.rootsScript + """
                let el = ref ? overtermFind(ref) : null;
                if (ref && !el) return 'missing';
                if (el) { el.scrollIntoView({block: 'center'}); if (el.focus) el.focus(); }
                if (!el) {
                  el = document.activeElement || document.body;
                  while (el && el.shadowRoot && el.shadowRoot.activeElement) el = el.shadowRoot.activeElement;
                  try { while (el && el.contentDocument && el.contentDocument.activeElement) el = el.contentDocument.activeElement; } catch (e) {}
                }
                if (!el) return 'missing';
                const init = {key: spec.key, code: spec.code, keyCode: spec.keyCode, which: spec.keyCode, bubbles: true, cancelable: true, composed: true};
                const go = el.dispatchEvent(new KeyboardEvent('keydown', init));
                if (go && spec.key.length === 1) el.dispatchEvent(new KeyboardEvent('keypress', init));
                el.dispatchEvent(new KeyboardEvent('keyup', init));
                if (go) {
                  const tag = el.tagName;
                  const pressable = tag === 'BUTTON' || tag === 'A' || tag === 'SUMMARY' || el.getAttribute('role') === 'button'
                    || (tag === 'INPUT' && ['button', 'submit', 'reset', 'checkbox', 'radio'].includes(el.type));
                  if (spec.key === 'Enter' && pressable) el.click();
                  else if (spec.key === 'Enter' && el.form && tag === 'INPUT') { el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit(); }
                  else if (spec.key === ' ' && pressable && tag !== 'A') el.click();
                }
                return 'ok';
                """, arguments: ["ref": ref ?? "", "spec": ["key": spec.key, "code": spec.code, "keyCode": spec.keyCode] as [String: Any]], in: nil, contentWorld: .page)
        guard answer as? String == "ok" else { throw BrowserError.noElement(ref ?? "focused") }
    }

    /// Whether `text` shows on the page, or `selector` matches a control
    /// that shows — the document, open shadow roots and same-origin frames
    /// alike (BROW-G7). One look; `waitFor` asks again until it does.
    package func shows(text: String?, selector: String?) async throws -> Bool {
        let answer = try await webView.callAsyncJavaScript(
            Self.rootsScript + """
                const roots = overtermEach().roots;
                if (text) {
                  for (const root of roots) {
                    const body = root.body || root;
                    if ((body.innerText || body.textContent || '').includes(text)) return true;
                  }
                }
                if (selector) {
                  for (const root of roots) {
                    let found;
                    try { found = root.querySelectorAll(selector); } catch (e) { return 'bad selector'; }
                    for (const el of found) {
                      const r = el.getBoundingClientRect();
                      if (r.width > 0 && r.height > 0) return true;
                    }
                  }
                }
                return false;
                """, arguments: ["text": text ?? "", "selector": selector ?? ""], in: nil, contentWorld: .page)
        if answer as? String == "bad selector" { throw BrowserError.script("Not a CSS selector: \(selector ?? "")") }
        return answer as? Bool == true
    }

    /// Asks `shows` every 200 ms until it does or `timeout` passes; a
    /// page loading in between is waited through.
    package func waitFor(text: String?, selector: String?, timeout: TimeInterval) async throws -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        repeat {
            do {
                if try await shows(text: text, selector: selector) { return true }
            } catch let error as BrowserError {
                throw error
            } catch {
                // The page went away under the look (a navigation): look again.
            }
            try await Task.sleep(nanoseconds: 200_000_000)
        } while Date() < deadline
        return false
    }

    /// Runs JavaScript in the page; its value (JSON for objects) as text.
    package func evaluate(_ script: String) async throws -> String {
        let value = try await webView.callAsyncJavaScript(
            """
            const value = await (async () => { return eval(source); })();
            if (value === undefined) return 'undefined';
            if (typeof value === 'string') return value;
            try { return JSON.stringify(value, null, 2); } catch (e) { return String(value); }
            """, arguments: ["source": script], in: nil, contentWorld: .page)
        return value as? String ?? String(describing: value ?? "undefined")
    }

    /// What is on screen, as a PNG — masked (`ScreenshotMask`) unless
    /// `values` is nil: the secret places read first, then the snapshot,
    /// then the boxes. `values`: the tab's environment's secret values.
    /// When the places can't be read, or the page keeps moving under the
    /// read, it throws: no picture leaves unmasked.
    package func screenshot(masking values: [String]?) async throws -> PageScreenshot {
        guard let values else { return PageScreenshot(png: try await snapshotPNG(boxes: nil).png) }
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
            let (png, _) = try await snapshotPNG(boxes: { ScreenshotMask.pixelRects(distinct, viewport: viewport, image: $0) })
            // Scrolled or resized while it was taken: the boxes may be off.
            let place = try? await maskJSON(ScreenshotMask.placeScript, as: [Double].self)
            guard place == [scan.vw, scan.vh, scan.sx, scan.sy] else { continue }
            return PageScreenshot(png: png, hidden: distinct.count, masked: true, unreadFrames: scan.unread)
        }
        throw BrowserError.script("The page kept moving while its secrets were being found, so no screenshot was taken.")
    }

    /// The snapshot as a PNG, `boxes` (given the picture's pixel size)
    /// drawn over it.
    private func snapshotPNG(boxes: ((CGSize) -> [CGRect])?) async throws -> (png: Data, size: CGSize) {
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

    /// A masking script's JSON answer, run in its own world.
    private func maskJSON<T: Decodable>(_ script: String, as type: T.Type, arguments: [String: Any] = [:]) async throws -> T {
        let answer = try await webView.callAsyncJavaScript(script, arguments: arguments, in: nil, contentWorld: ScreenshotMask.world)
        guard let text = answer as? String, let data = text.data(using: .utf8) else { throw BrowserError.script("The page didn't answer.") }
        return try JSONDecoder().decode(T.self, from: data)
    }

    // MARK: Scripts

    /// Every console call, uncaught error and unhandled rejection, to
    /// the app as well as to the page's own console.
    package static let consoleScript = """
        (function () {
          if (window.__overtermConsole) return;
          window.__overtermConsole = true;
          const send = (level, args) => {
            try {
              const message = Array.from(args).map(a => {
                if (typeof a === 'string') return a;
                if (a instanceof Error) return a.stack || a.message;
                try { return JSON.stringify(a); } catch (e) { return String(a); }
              }).join(' ');
              window.webkit.messageHandlers.overterm.postMessage({level, message});
            } catch (e) {}
          };
          for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
            const original = console[level];
            console[level] = function (...args) { send(level, args); return original.apply(this, args); };
          }
          window.addEventListener('error', e => send('error', [e.message + (e.filename ? ` (${e.filename}:${e.lineno})` : '')]));
          window.addEventListener('unhandledrejection', e => {
            const r = e.reason;
            send('error', ['Unhandled rejection: ' + (r && (r.stack || r.message) || r)]);
          });
          // fetch and XHR (BROW-G6): method, address, status, time — never a
          // body, a header or a cookie.
          const absolute = u => { try { return new URL(String(u), location.href).href; } catch (e) { return String(u); } };
          const request = (method, url, start, answer) => {
            try {
              window.webkit.messageHandlers.overterm.postMessage(Object.assign({
                kind: 'network', method: String(method || 'GET'), url: absolute(url),
                ms: Math.round(performance.now() - start), status: 0, error: '', opaque: false, aborted: false
              }, answer));
            } catch (e) {}
          };
          if (window.fetch) {
            const originalFetch = window.fetch;
            window.fetch = function (input, init) {
              const start = performance.now();
              const isRequest = input && typeof input === 'object' && 'url' in input;
              const method = (init && init.method) || (isRequest && input.method) || 'GET';
              const url = isRequest ? input.url : input;
              return originalFetch.apply(this, arguments).then(response => {
                request(method, url, start, {status: response.status, opaque: response.type === 'opaque'});
                return response;
              }, error => {
                const aborted = error && error.name === 'AbortError';
                request(method, url, start, {error: String(error && error.message || error).slice(0, 200), aborted});
                throw error;
              });
            };
          }
          if (window.XMLHttpRequest) {
            const proto = XMLHttpRequest.prototype;
            const originalOpen = proto.open, originalSend = proto.send;
            proto.open = function (method, url) {
              this.__overtermRequest = {method, url};
              return originalOpen.apply(this, arguments);
            };
            proto.send = function () {
              const info = this.__overtermRequest;
              if (info) {
                const start = performance.now();
                let aborted = false;
                this.addEventListener('abort', () => { aborted = true; });
                this.addEventListener('loadend', () => request(info.method, info.url, start,
                  {status: this.status, aborted, error: this.status === 0 && !aborted ? 'no answer' : ''}));
              }
              return originalSend.apply(this, arguments);
            };
          }
        })();
        """

    /// Every root a snapshot reads (BROW-G7): the document, each open
    /// shadow root, each frame of the page's origin — a frame from another
    /// site counted as unread. `overtermFind` finds a ref in any of them.
    /// Bounded: 200 roots, 30,000 elements looked at.
    package static let rootsScript = """
        const overtermEach = () => {
          const roots = [document];
          let unread = 0, seen = 0;
          for (let i = 0; i < roots.length && roots.length < 200; i++) {
            let all;
            try { all = roots[i].querySelectorAll('*'); } catch (e) { continue; }
            for (const el of all) {
              if (++seen > 30000) break;
              if (el.shadowRoot) roots.push(el.shadowRoot);
              if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
                try { if (el.contentDocument) roots.push(el.contentDocument); else unread++; } catch (e) { unread++; }
              }
            }
          }
          return {roots, unread};
        };
        const overtermFind = ref => {
          for (const root of overtermEach().roots) {
            const el = root.querySelector('[data-overterm-ref="' + CSS.escape(ref) + '"]');
            if (el) return el;
          }
          return null;
        };

        """

    package static let snapshotScript =
        rootsScript + """
            const {roots, unread} = overtermEach();
            for (const root of roots) root.querySelectorAll('[data-overterm-ref]').forEach(e => e.removeAttribute('data-overterm-ref'));
            const selector = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],'
              + '[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=switch],[role=combobox],[role=slider],'
              + '[role=textbox],[role=searchbox],[role=treeitem],[onclick],[contenteditable=true]';
            const elements = [];
            let n = 0, more = 0;
            for (const root of roots) {
              for (const el of root.querySelectorAll(selector)) {
                const view = el.ownerDocument.defaultView || window;
                const r = el.getBoundingClientRect();
                const style = view.getComputedStyle(el);
                if (r.width === 0 || r.height === 0 || style.visibility === 'hidden' || style.display === 'none') continue;
                if (el.type === 'hidden') continue;
                if (elements.length >= 300) { more++; continue; }
                const ref = 'e' + (++n);
                el.setAttribute('data-overterm-ref', ref);
                let role = el.getAttribute('role') || el.tagName.toLowerCase();
                if (el.type && el.tagName !== 'BUTTON') role += '[' + el.type + ']';
                const name = (el.getAttribute('aria-label') || el.innerText || el.placeholder || el.title || el.getAttribute('href') || el.name || '')
                  .trim().replace(/\\s+/g, ' ').slice(0, 80);
                // A password, a one-time code, a card: only whether it is filled.
                const auto = (el.getAttribute('autocomplete') || '').toLowerCase();
                const said = [el.name, el.id, el.getAttribute('aria-label'), el.placeholder].filter(Boolean).join(' ');
                const secret = el.type === 'password' || /password|one-time-code|cc-number|cc-csc|cc-exp/.test(auto)
                  || /pass(word|code|phrase)?\\b|\\bpwd|\\botp\\b|one.?time|\\bcvc|\\bcvv|card.?number|security.?code|\\bpin\\b|secret|token|api.?key/i.test(said);
                const raw = ('value' in el && el.tagName !== 'BUTTON' && el.type !== 'submit') ? String(el.value) : '';
                const value = secret ? (raw ? '‹hidden›' : '') : raw.slice(0, 80);
                // Its state, as the page says it.
                const aria = k => el.getAttribute(k);
                const states = [];
                if (el.type === 'checkbox' || el.type === 'radio') { if (el.checked) states.push('checked'); if (el.indeterminate) states.push('mixed'); }
                else if (aria('aria-checked') === 'true') states.push('checked');
                else if (aria('aria-checked') === 'mixed') states.push('mixed');
                if (aria('aria-pressed') === 'true') states.push('pressed');
                if (aria('aria-selected') === 'true') states.push('selected');
                if (aria('aria-expanded') === 'true') states.push('expanded');
                else if (aria('aria-expanded') === 'false') states.push('collapsed');
                if (el.tagName === 'SUMMARY' && el.parentElement && el.parentElement.tagName === 'DETAILS') states.push(el.parentElement.open ? 'open' : 'closed');
                if (el.disabled || aria('aria-disabled') === 'true') states.push('disabled');
                if (el.readOnly || aria('aria-readonly') === 'true') states.push('read-only');
                if (el.required || aria('aria-required') === 'true') states.push('required');
                if (aria('aria-invalid') === 'true') states.push('invalid');
                if (el.ownerDocument !== document) states.push('in a frame');
                else if (el.getRootNode() !== document) states.push('in a component');
                const entry = {ref, role, name, value, secret, states};
                if (el.tagName === 'SELECT' && !secret) {
                  const all = Array.from(el.options);
                  entry.options = all.slice(0, 20).map(o => ({t: (o.text || o.value).trim().replace(/\\s+/g, ' ').slice(0, 40), s: o.selected}));
                  entry.moreOptions = Math.max(0, all.length - 20);
                }
                elements.push(entry);
              }
            }
            const texts = [];
            for (const root of roots) if (root.body) texts.push(root.body.innerText);
            const full = texts.join('\\n\\n').replace(/\\n{3,}/g, '\\n\\n');
            const textCut = full.length > 8000 ? full.length : 0;
            return JSON.stringify({title: document.title, url: location.href, text: full.slice(0, 8000), textCut, elements, more, unread});
            """

    private static func errorPage(_ message: String) -> String {
        let escaped = message.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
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

    package var errorDescription: String? {
        switch self {
        case .timedOut: "The page took too long to load."
        case .noElement(let ref): "No element \(ref) — take a new snapshot; refs change with the page."
        case .script(let message): message
        case .noBrowser: "No browser for this tab — is Settings ▸ Browser on?"
        case .noTab(let index): "No tab \(index) — browser_tabs lists them."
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
        view.frame = content.bounds
        view.autoresizingMask = [.width, .height]
        content.addSubview(view)
    }

    package func holds(_ view: WKWebView) -> Bool { view.window === window }
}
