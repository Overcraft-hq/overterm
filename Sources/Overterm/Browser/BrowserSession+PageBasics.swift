import AppKit
import SecurityInterface
import WebKit

/// A page's basics (browser plan, Stage 2): JavaScript's dialogs, the file
/// chooser, a site's password, a client certificate, a certificate this
/// Mac doesn't trust, downloads, the camera and microphone. Every question
/// is the person's, asked on a sheet of the browser's own window
/// (`BrowserPageDialog`); a page not showing keeps it until it shows. An
/// agent's tool meeting one is told so (`BrowserError.dialog`) and can't
/// answer it: nothing here gives an agent a power it didn't have.
extension BrowserSession {
    static let trustHandler = "overtermTrust"

    // MARK: Questions

    /// Asks the person: the sheet now if the page shows and none is up,
    /// else when it can. An agent's script call or wait on this page ends
    /// at once, told what is open.
    @discardableResult
    package func ask(
        _ dialog: BrowserPageDialog, identities: [SecIdentity] = [], complete: @escaping @MainActor (BrowserDialogAnswer) -> Void
    ) -> Int {
        nextDialog += 1
        let id = nextDialog
        dialogs.append(PendingDialog(id: id, dialog: dialog, identities: identities, complete: complete))
        let said = BrowserError.dialog(dialog.agentSentence)
        for call in Array(scriptCalls.keys) { endScript(call, .failure(said)) }
        failLoads(said)
        presentNext()
        return id
    }

    /// Answers dialog `id` as its sheet's button would, the sheet taken
    /// down if it is up. A dialog answered already is left alone.
    package func answer(_ id: Int, _ answer: BrowserDialogAnswer) {
        guard let index = dialogs.firstIndex(where: { $0.id == id }) else { return }
        let open = dialogs.remove(at: index)
        if let shown = shownSheet, shown.id == id {
            shownSheet = nil
            if shown.window.attachedSheet === shown.sheet || shown.window.sheets.contains(shown.sheet) { shown.window.endSheet(shown.sheet) }
        }
        open.complete(answer)
        presentNext()
    }

    /// The dialog whose sheet is up, if one is.
    package var shownDialog: Int? { shownSheet?.id }

    func presentNext() {
        guard shownSheet == nil, let next = dialogs.first, let window = webView.window, !BrowserParking.shared.holds(webView) else { return }
        let id = next.id
        guard
            let sheet = BrowserDialogSheet.present(
                next.dialog, identities: next.identities, folder: fileFolder(), on: window,
                done: { [weak self] answer in
                    guard let self, self.shownSheet?.id == id else { return }
                    self.answer(id, answer)
                })
        else { return }
        shownSheet = (id, window, sheet)
    }

    /// Parked, or moved to another window: the sheet comes down (its
    /// question kept) and goes up again where the page shows next.
    func windowChanged() {
        if let shown = shownSheet, webView.window !== shown.window || BrowserParking.shared.holds(webView) {
            shownSheet = nil
            shown.window.endSheet(shown.sheet)
        }
        presentNext()
    }

    // MARK: Agents' scripts

    /// Script in the page, its answer as text — ended at once when a
    /// dialog is open or opens meanwhile: the page is paused on the person.
    func pageScript(_ source: String, arguments: [String: Any] = [:], in world: WKContentWorld = .page) async throws -> String? {
        if let open = dialogs.first { throw BrowserError.dialog(open.dialog.agentSentence) }
        let id = UUID()
        nonisolated(unsafe) let arguments = arguments
        let webView = webView
        return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<String?, Error>) in
            scriptCalls[id] = continuation
            Task { @MainActor [weak self] in
                do {
                    let value = try await webView.callAsyncJavaScript(source, arguments: arguments, in: nil, contentWorld: world)
                    let text: String? = value as? String ?? value.map { String(describing: $0) }
                    self?.endScript(id, .success(text))
                } catch {
                    self?.endScript(id, .failure(error))
                }
            }
        }
    }

    func endScript(_ id: UUID, _ result: Result<String?, Error>) {
        scriptCalls.removeValue(forKey: id)?.resume(with: result)
    }

    // MARK: JavaScript's dialogs, the file chooser

    package func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable () -> Void
    ) {
        log("info", "alert: \(message)")
        ask(BrowserPageDialog(kind: .alert, host: frame.securityOrigin.host, message: message)) { _ in completionHandler() }
    }

    package func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable (Bool) -> Void
    ) {
        log("info", "confirm: \(message)")
        ask(BrowserPageDialog(kind: .confirm, host: frame.securityOrigin.host, message: message)) { completionHandler($0.accepted) }
    }

    package func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable (String?) -> Void
    ) {
        log("info", "prompt: \(prompt)")
        ask(BrowserPageDialog(kind: .prompt(defaultText: defaultText ?? ""), host: frame.securityOrigin.host, message: prompt)) { answer in
            switch answer {
            case .text(let text): completionHandler(text)
            case .cancel: completionHandler(nil)
            default: completionHandler(defaultText ?? "")
            }
        }
    }

    package func webView(
        _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable ([URL]?) -> Void
    ) {
        let kind = BrowserPageDialog.Kind.files(multiple: parameters.allowsMultipleSelection, folders: parameters.allowsDirectories)
        ask(BrowserPageDialog(kind: kind, host: frame.securityOrigin.host)) { answer in
            if case .files(let urls) = answer, !urls.isEmpty { completionHandler(urls) } else { completionHandler(nil) }
        }
    }

    // MARK: The camera and microphone

    package func webView(
        _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin, initiatedByFrame frame: WKFrameInfo,
        type: WKMediaCaptureType, decisionHandler: @escaping @MainActor @Sendable (WKPermissionDecision) -> Void
    ) {
        let request = BrowserMediaRequest(scheme: origin.protocol, host: origin.host, port: origin.port, device: .init(type))
        if let kept = BrowserMediaGrants.shared.answer(for: request) { return decisionHandler(kept ? .grant : .deny) }
        log("info", "\(request.origin) asks for the \(request.device.noun)")
        ask(BrowserPageDialog(kind: .media(request), host: origin.host)) { answer in
            BrowserMediaGrants.shared.remember(request, granted: answer.accepted)
            decisionHandler(answer.accepted ? .grant : .deny)
        }
    }

    // MARK: Passwords and certificates

    package func webView(
        _ webView: WKWebView, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let space = challenge.protectionSpace
        let target = BrowserTrust.Target(host: space.host, port: space.port)
        switch space.authenticationMethod {
        case NSURLAuthenticationMethodServerTrust:
            guard let trust = space.serverTrust else { return completionHandler(.performDefaultHandling, nil) }
            let fingerprint = BrowserTrust.fingerprint(trust)
            // Kept in case the system refuses it: the error page's buttons act on it.
            if refusedTrust.count > 50 { refusedTrust = [:] }
            refusedTrust[target] = TrustFailure(target: target, url: nil, fingerprint: fingerprint, trust: trust)
            switch BrowserTrust.decide(target: target, fingerprint: fingerprint, exceptions: BrowserTrustExceptions.shared.allowed) {
            case .useTrust: completionHandler(.useCredential, URLCredential(trust: trust))
            case .systemDefault: completionHandler(.performDefaultHandling, nil)
            }
        case NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodDefault:
            askPassword(challenge, completionHandler)
        case NSURLAuthenticationMethodClientCertificate:
            if let chosen = BrowserClientIdentities.shared.identity(for: target) {
                return completionHandler(.useCredential, URLCredential(identity: chosen, certificates: nil, persistence: .forSession))
            }
            let identities = BrowserClientIdentities.available(issuers: space.distinguishedNames)
            guard !identities.isEmpty else { return completionHandler(.performDefaultHandling, nil) }
            ask(BrowserPageDialog(kind: .identity(count: identities.count), host: target.shown), identities: identities) { answer in
                guard case .identity(let index) = answer, identities.indices.contains(index) else {
                    return completionHandler(.performDefaultHandling, nil)
                }
                BrowserClientIdentities.shared.choose(identities[index], for: target)
                completionHandler(.useCredential, URLCredential(identity: identities[index], certificates: nil, persistence: .forSession))
            }
        default:
            completionHandler(.performDefaultHandling, nil)
        }
    }

    /// A site's name and password: the sheet, prefilled from the keychain
    /// only if the person once ticked Remember. The answer goes to WebKit
    /// for this run only; never to a log or the console.
    private func askPassword(
        _ challenge: URLAuthenticationChallenge,
        _ completionHandler: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        var request = BrowserAuthRequest(challenge.protectionSpace, failures: challenge.previousFailureCount)
        guard request.scheme != .other else { return completionHandler(.performDefaultHandling, nil) }
        guard !request.givesUp else {
            log("warn", "\(request.shownHost) refused the name and password \(BrowserAuthRequest.maxFailures) times: no more asking")
            return completionHandler(.rejectProtectionSpace, nil)
        }
        let store = BrowserPasswords.store
        if let saved = store.credential(for: request.key) {
            request.user = saved.user
            request.password = saved.password
            request.remembered = true
        } else if let proposed = challenge.proposedCredential?.user {
            request.user = proposed
        }
        log("info", "\(request.shownHost) asks for a name and password")
        let key = request.key
        let remembered = request.remembered
        ask(BrowserPageDialog(kind: .password(request), host: request.shownHost)) { answer in
            guard case .credential(let user, let password, let remember) = answer else { return completionHandler(.rejectProtectionSpace, nil) }
            if remember {
                store.save(user: user, password: password, for: key)
            } else if remembered {
                store.remove(key)
            }
            completionHandler(.useCredential, URLCredential(user: user, password: password, persistence: .forSession))
        }
    }

    /// A certificate refused: the page saying so in place of the error,
    /// with Show Certificate, and Proceed where `BrowserTrust.offer` offers it.
    func showTrustPage(for error: NSError) -> Bool {
        let url =
            error.userInfo[NSURLErrorFailingURLErrorKey] as? URL
            ?? (error.userInfo[NSURLErrorFailingURLStringErrorKey] as? String).flatMap(URL.init(string:))
        guard let url, let host = url.host else { return false }
        let target = BrowserTrust.Target(host: host, port: url.port ?? (url.scheme?.lowercased() == "http" ? 80 : 443))
        guard var failure = refusedTrust[target] else { return false }
        failure.url = url
        failure.nonce = UUID().uuidString
        pendingTrustPage = failure
        let page = BrowserTrust.errorPage(target: target, reason: error.localizedDescription, offer: BrowserTrust.offer(for: target), nonce: failure.nonce)
        webView.loadHTMLString(page, baseURL: nil)
        return true
    }

    /// The certificate page's buttons. Only that page, with its nonce, in
    /// the main frame — and never during an agent's step: proceeding is
    /// the person's, and asked again on a sheet.
    func trustMessage(_ body: [String: Any], mainFrame: Bool) {
        guard mainFrame, let page = trustPage, body["nonce"] as? String == page.nonce else { return }
        guard !agentActing() else {
            log("warn", "An agent's step pressed the certificate page's button: only you can.")
            return
        }
        switch body["action"] as? String {
        case "show": showCertificate()
        case "proceed": askToProceed()
        default: break
        }
    }

    /// Security's certificate sheet for the refused certificate.
    package func showCertificate() {
        guard let page = trustPage, let window = webView.window, !BrowserParking.shared.holds(webView) else { return }
        SFCertificatePanel.shared().beginSheet(for: window, modalDelegate: nil, didEnd: nil, contextInfo: nil, trust: page.trust, showGroup: true)
    }

    /// Proceed…: asked on a sheet, then this host, port and certificate are
    /// let through until Overterm quits and the page loads again.
    package func askToProceed() {
        guard let page = trustPage, BrowserTrust.offer(for: page.target) == .proceed else { return }
        ask(BrowserPageDialog(kind: .proceedTrust(page.target), host: page.target.host)) { [weak self] answer in
            guard answer.accepted else { return }
            BrowserTrustExceptions.shared.allow(page.target, fingerprint: page.fingerprint)
            self?.log("warn", "Proceeding to \(page.target.shown) with a certificate this Mac doesn't trust, until Overterm quits")
            if let url = page.url { self?.load(url) }
        }
    }

    // MARK: Downloads

    package func webView(
        _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationResponsePolicy) -> Void
    ) {
        let headers = (navigationResponse.response as? HTTPURLResponse)?.allHeaderFields ?? [:]
        decisionHandler(BrowserDownloadNaming.isAttachment(headers) || !navigationResponse.canShowMIMEType ? .download : .allow)
    }

    package func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        BrowserDownloads.shared.begin(download, page: self, fromAgent: agentActing())
    }

    package func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        BrowserDownloads.shared.begin(download, page: self, fromAgent: agentActing())
    }
}

/// The page's web view, saying when it moves between windows — parked off
/// screen or shown — so a question's sheet follows it, and with Ask an
/// Agent About This Element… at the end of its right-click menu
/// (`BrowserElementPick`).
package final class BrowserWebView: WKWebView {
    var onWindowChange: (() -> Void)?
    package var onAskAboutElement: (() -> Void)?

    package static let askItemID = "browserAskAboutElement"

    package override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        onWindowChange?()
    }

    package override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        super.willOpenMenu(menu, with: event)
        guard onAskAboutElement != nil, !menu.items.contains(where: { $0.identifier?.rawValue == Self.askItemID }) else { return }
        if !menu.items.isEmpty { menu.addItem(.separator()) }
        menu.addItem(askItem())
    }

    /// The menu's item — the scenario's too.
    package func askItem() -> NSMenuItem {
        let item = NSMenuItem(title: "Ask an Agent About This Element…", action: #selector(askAboutElement), keyEquivalent: "")
        item.target = self
        item.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
        item.identifier = NSUserInterfaceItemIdentifier(Self.askItemID)
        return item
    }

    @objc private func askAboutElement() { onAskAboutElement?() }
}
