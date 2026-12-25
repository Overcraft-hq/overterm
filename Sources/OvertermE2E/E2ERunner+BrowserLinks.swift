#if E2E
import AppKit

/// Stage 8, the browser's links to the rest of the window, against the echo
/// server (127.0.0.1, the scenario's own) and a scratch checkout:
/// - a console error's frame in a bundle with an inline source map opens
///   the checkout's source at its line; one in a script with no map and no
///   file in the checkout goes to the Web Inspector (a stand-in records it);
/// - a failed POST with credentials becomes an unsaved API request with no
///   secret in it, and the question before "with credentials" is asked;
/// - the page's errors mark its tab, and Ask Why hands them over masked;
/// - Ask an Agent About This Element… hands over a form, its password
///   masked, and the item is at the end of the page's right-click menu.
extension E2ERunner {
    func browserLinksChecks(tab: Tab, workspace: BrowserWorkspace) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }

        // The checkout: the bundle's source, five lines long.
        let checkout = scratch.appendingPathComponent("links-checkout", isDirectory: true)
        try? FileManager.default.createDirectory(at: checkout.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "// widget\nexport function widget() {\n  const parts = []\n  parts.push('a')\n  throw new Error('widget broke')\n}\n"
            .write(to: checkout.appendingPathComponent("src/widget.ts"), atomically: true, encoding: .utf8)
        let attachedBefore = tab.attachedCheckout
        tab.attachedCheckout = checkout
        defer { tab.attachedCheckout = attachedBefore }

        // The bundle: line 2 throws; its map says src/widget.ts line 5.
        let map = #"{"version":3,"sources":["webpack:///./src/widget.ts"],"names":[],"mappings":"AAAA;AAIA"}"#
        let bundle = "// bundle\nsetTimeout(function () { throw new Error('widget broke') }, 50);\n//# sourceMappingURL=data:application/json;base64,\(Data(map.utf8).base64EncodedString())\n"
        let vendor = "// vendor\nsetTimeout(function () { throw new Error('vendor broke') }, 80);\n"
        let bearer = "links-bearer-value-5521"
        let apiKey = "links-api-key-value-8830"
        let queryToken = "links-query-token-1177"
        let password = "links-password-value-6604"
        let fieldSecret = "links-field-secret-3391"
        let page = """
            <html><head><title>Links</title></head><body>
            <form id="login"><label>Email <input name="email" value="ada@example.com"></label>
            <input type="password" name="pw" value="\(fieldSecret)"><button>Sign in</button></form>
            <script src="/assets/bundle.js"></script><script src="/vendor.js"></script><script>
            fetch('/status/500?access_token=\(queryToken)', {method: 'POST',
              headers: {'Authorization': 'Bearer \(bearer)', 'X-Api-Key': '\(apiKey)', 'Content-Type': 'application/json'},
              body: JSON.stringify({item: 'cup', password: '\(password)'})});
            </script></body></html>
            """
        server.serve("/links.html", type: "text/html", body: Data(page.utf8))
        server.serve("/assets/bundle.js", type: "application/javascript", body: Data(bundle.utf8))
        server.serve("/vendor.js", type: "application/javascript", body: Data(vendor.utf8))

        // Only a change counts: the scenario's own page already marked the tab.
        tab.activity = TabActivity()
        let shownBefore = workspace.activeIndex
        workspace.newPage(URL(string: "\(server.baseURL)/links.html"))
        guard let session = workspace.active else { return check("a page for the links", false) }
        defer {
            browser.showConsoleArea(nil)
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        func error(_ text: String) -> BrowserSession.ConsoleEntry? { session.console.first { $0.level == "error" && $0.message.contains(text) } }
        func failedPost() -> BrowserNetworkLog.Request? {
            session.network.log.requests.first { $0.url.path == "/status/500" && $0.method == "POST" && $0.isFinished }
        }
        check(
            "the page's two errors and its failed POST are logged",
            await eventually(8) { error("widget broke") != nil && error("vendor broke") != nil && failedPost() != nil },
            session.console.map(\.message).joined(separator: " | "))

        // (c) The tab's attention.
        // "Elsewhere": Overterm behind another app. A run it came to the
        // front in shows the tab — rightly unmarked, so only that is checked.
        if app.isVisible(tab) {
            check("a page error leaves a tab you are looking at unmarked", tab.activity.mark == .none, "\(tab.activity.mark)")
        } else {
            check(
                "a page error marks the tab while you are elsewhere", await eventually(5) { tab.activity.mark == .failed && tab.activity.note != nil },
                "\(tab.activity.mark) \(tab.activity.note ?? "")")
        }

        // (a) A stack frame → the editor.
        browser.showConsoleArea(.console)
        guard let widget = error("widget broke"), let vendorError = error("vendor broke") else { return }
        let bundleFrame = BrowserSourceLink.frames(in: widget.message).first { $0.url.path == "/assets/bundle.js" }
        check("the error names its frame in the bundle", bundleFrame?.line == 2, widget.message)
        check(
            "…drawn as a link in the console",
            await eventually(3) {
                browser.consoleLinks.contains { browser.frame(forLink: $0)?.frame.url.path == "/assets/bundle.js" }
            }, "\(browser.consoleLinks)")
        if let frame = bundleFrame {
            let outcome = await app.openBrowserFrame(frame, of: session)
            guard case .file(let file, let line, _, let mapped) = outcome else { return check("the bundle's frame placed by its map", false, "\(outcome)") }
            check(
                "the bundle's frame is the checkout's src/widget.ts at line 5, through its source map",
                file.lastPathComponent == "widget.ts" && line == 5 && mapped, "\(file.path):\(line)")
            check(
                "…opened in the editor at that line",
                await eventually(5) {
                    guard let editor = self.app.editor, editor.active?.url?.lastPathComponent == "widget.ts", let view = editor.textView else { return false }
                    let caret = view.selectedRange().location
                    let before = (view.string as NSString).substring(to: min(caret, (view.string as NSString).length))
                    return before.components(separatedBy: "\n").count == 5
                }, "\(app.editor?.active?.url?.path ?? "no editor")")
        }
        var shownSources: [BrowserSession] = []
        let showSources = TerminalWindowController.showSources
        TerminalWindowController.showSources = { _, page in shownSources.append(page) }
        defer { TerminalWindowController.showSources = showSources }
        if let frame = BrowserSourceLink.frames(in: vendorError.message).first(where: { $0.url.path == "/vendor.js" }) {
            let outcome = await app.openBrowserFrame(frame, of: session)
            guard case .inspector(let reason) = outcome else { return check("a frame not in the checkout goes to the inspector", false, "\(outcome)") }
            check("a script with no map and no file here opens the Web Inspector's Sources", shownSources.first === session, reason)
            check("…and says why", browser.saying.contains("vendor.js") && browser.saying.contains("Web Inspector"), browser.saying)
        } else {
            check("the vendor error names its frame", false, vendorError.message)
        }

        // (c) Ask Why, masked.
        // Browser UX: Ask Why sits in the drawer's Console header (and ✦).
        check("the status line says the page's errors", await eventually(3) { browser.isStatusLineShown && browser.statusLineText.contains("✕") }, browser.statusLineText)
        browser.showConsoleArea(.console)
        check("Ask Why is offered in the drawer's Console", await eventually(3) { !browser.askWhyButton.isHidden })
        check("…and in ✦", browser.agentMenu().items.first { $0.identifier?.rawValue == "browserAgentMenu.askWhy" }?.action != nil)
        let secrets = [bearer, apiKey, queryToken, password, fieldSecret]
        app.askWhy(aboutPage: session, focus: .error(widget.id))
        check("Ask Why opens the Ask Agent sheet", await eventually(3) { self.app.askAgent.isOpen && self.window.attachedSheet != nil })
        let why = app.askAgent.selection
        check(
            "…with the error, its stack and the failed request",
            why.contains("widget broke") && why.contains("bundle.js") && why.contains("POST 500") && why.contains("/status/500"), String(why.prefix(600)))
        check("…and no secret", !secrets.contains { why.contains($0) }, why)
        check("…named for the error", app.askAgent.subject?.hasPrefix("A console error") == true, app.askAgent.subject ?? "none")
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }

        // (b) A request → the API client.
        guard let post = failedPost() else { return }
        browser.showConsoleArea(.network)
        let panel = browser.networkPanel
        panel.select(id: post.id)
        let menu = NSMenu()
        panel.menuNeedsUpdate(menu)
        let ids = menu.items.compactMap { $0.identifier?.rawValue }
        check(
            "the request's menu offers the API client, with credentials asked, and Ask Why",
            ids.contains("browserNetworkOpenInAPI") && ids.contains("browserNetworkOpenInAPICredentials") && ids.contains("browserNetworkAskWhy"), "\(ids)")
        var asked = 0
        let confirm = BrowserNetworkPanel.confirmAPICredentials
        BrowserNetworkPanel.confirmAPICredentials = { _ in
            asked += 1
            return false
        }
        defer { BrowserNetworkPanel.confirmAPICredentials = confirm }
        check("with credentials asks first, and declined does nothing", !panel.openInAPI(post, withCredentials: true) && asked == 1)
        if Settings.shared.apiEnabled {
            if let draft = await app.openBrowserRequestInAPI(post, of: session, withCredentials: false) {
                let text = (try? String(contentsOf: draft, encoding: .utf8)) ?? ""
                check("the request opens as an unsaved API request", app.apiWorkspace.isDraft(draft) && text.contains("/status/500"), draft.path)
                check("…with no secret in its file", !secrets.contains { text.contains($0) }, text)
                check("…its credentials left out and said", text.contains("left out") && !text.lowercased().contains("authorization:"), text)
                check("…opened in the editor", await eventually(3) { self.app.editor?.active?.url?.standardizedFileURL == draft.standardizedFileURL })
                check("the panel's notice says what was left out", app.apiWorkspace.importNotice?.summary.contains("left out") == true)
                app.apiWorkspace.discardDraft(draft)
            } else {
                check("the request opens in the API client", false)
            }
        }

        // (d) An element → an agent.
        let view = session.webView as? BrowserWebView
        let item = view?.askItem()
        check(
            "the page's right-click menu gets Ask an Agent About This Element…",
            view?.onAskAboutElement != nil && item?.identifier?.rawValue == BrowserWebView.askItemID
                && item?.title == "Ask an Agent About This Element…" && item?.image != nil)
        await app.askAboutElement(of: session, selector: "#login")
        check("Ask an Agent About This Element… opens the sheet", await eventually(3) { self.app.askAgent.isOpen })
        let about = app.askAgent.selection
        check(
            "…with its selector, box and HTML", about.contains("Selector: #login") && about.contains("<form") && about.contains("ada@example.com"),
            String(about.prefix(600)))
        check("…its password field masked", !about.contains(fieldSecret) && !secrets.contains { about.contains($0) }, about)
        check("…named for the element", app.askAgent.subject?.hasPrefix("<form>") == true, app.askAgent.subject ?? "none")
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }
    }
}
#endif
