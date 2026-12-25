#if E2E
import AppKit
import WebKit

/// Browser UX stage 5: one browser in two sizes. ⌥⌘L shows the column's own
/// browser full size over the body — the same controller, pages and web
/// views, the column shut and given back after —; a page opened there starts
/// locked (🔒, `browser.newPageAccess`'s default), no agent's `browser_tabs`
/// lists it, and its unlock lets the tab's agents see it; ⤢ goes back beside
/// the terminal; a session of before's Browser Page comes back locked; a
/// Private Page's cookie in its own store and nowhere else. Pages are an
/// echo server's on 127.0.0.1: nothing leaves the machine.
extension E2ERunner {
    package func browserPageScenario() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }
        if app.browserItem?.isCollapsed != false { app.toggleBrowser(nil) }
        _ = await eventually(3) { self.app.browserItem?.isCollapsed == false }

        app.toggleBrowserPage(nil)
        check("the browser shows full size over the body", await eventually(3) { self.app.store.showingOverlay == .browser })
        check("…in the strip, as Browser", app.store.openOverlays.contains(.browser))
        guard let controller = app.browserPageHost.controller else { return check("full size has the browser", false) }
        check("the same browser as beside the terminal, never a second", controller === app.browser && app.isBrowserFullSize)
        check("…the column shut while it is full size", await eventually(3) { self.app.browserItem?.isCollapsed == true })
        check("⤢ is there to go back, and no × of its own", !controller.zoomButton.isHidden && controller.isZoomed && !controller.showsClose)

        let first = URL(string: base + "/cookie/get?page=docs")!
        app.showBrowserPage(first)
        guard let workspace = app.browserWorkspace(for: tab), let page = workspace.active
        else { return check("the page opens in the tab's browser", false) }
        check("it loads a local page", await eventually(5) { page.url == first && !page.isLoading })
        check("its web view shows full size", await eventually(3) { page.webView.isDescendant(of: controller.view) && controller.view.window != nil })
        check("a page opened full size starts locked", page.isKept, "browser.newPageAccess: \(Settings.shared.browserNewPageAccess)")
        check("Develop acts on it", app.developPage === page)
        await browserPageAgentChecks(tab: tab, pageURL: first, locked: true)
        check("unlocked by its own verb", app.moveBrowserPage(page) && !page.isKept)
        await browserPageAgentChecks(tab: tab, pageURL: first, locked: false)

        // ⤢: beside the terminal again, the same page showing.
        app.toggleBrowserSize()
        check("⤢ puts it beside the terminal", await eventually(3) { self.app.store.showingOverlay == nil && self.app.browserItem?.isCollapsed == false })
        check("…the same page, the same web view", await eventually(3) { page.webView.isDescendant(of: controller.view) && controller.view.window != nil })
        check("…and the controller back in the column", app.browserColumn?.isLent == false)

        // ⌘K's rows.
        let rows = app.browserPagePaletteItems().map(\.title)
        check("⌘K offers full size, a Private Page and an address", ["Browser Full Size", "New Private Page", "Open Full Size…"].allSatisfy(rows.contains), "\(rows)")

        await browserPagePrivateChecks(base: base)
        if app.store.showingOverlay == .browser { app.closeOverlay(.browser) }
        await browserPageMoveChecks(tab: tab, base: base)
        if app.store.showingOverlay == .browser { app.closeOverlay(.browser) }
        await browserPageTabsChecks(base: base)
        if app.store.showingOverlay == .browser { app.closeOverlay(.browser) }
        await browserPageRestoreChecks(tab: tab, pageURL: URL(string: base + "/cookie/get?page=restored")!)
        if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) }
        check("its ✕ asks nothing", app.pages[.browser]?.mayClose == nil)
        app.closeTabsWithoutAsking([tab])
    }

    /// What the tab's agent's `browser_tabs` lists over the bridge: never a
    /// locked page, an unlocked one always.
    private func browserPageAgentChecks(tab: Tab, pageURL: URL, locked: Bool) async {
        guard let port = BrowserBridge.shared.port else { return check("the bridge listens", false) }
        let tag = tab.terminal.processTag
        let endpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(tag)")!
        func post(_ body: [String: Any]) async -> [String: Any]? {
            var request = URLRequest(url: endpoint)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
            request.setValue("Bearer \(BrowserBridge.shared.token(forPane: tag))", forHTTPHeaderField: "Authorization")
            request.httpBody = try? JSONSerialization.data(withJSONObject: body)
            guard let (data, _) = try? await URLSession.shared.data(for: request) else { return nil }
            return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        }
        _ = await post(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2025-06-18"]])
        let answer = await post(["jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": ["name": "browser_tabs", "arguments": [:]]])
        let text = (((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        let query = pageURL.query ?? "page=docs"
        if locked {
            check("an agent's browser_tabs never lists a locked page", !text.contains(query), text)
        } else {
            check("…unlocked, the tab's agent's browser_tabs lists it", text.contains(query), text)
        }
        check("the pane's browser is its tab's", app.agentBrowser(forPane: tag) as AnyObject? === app.browserWorkspaces[tab.id])
    }

    private func browserPagePrivateChecks(base: String) async {
        let marker = "privatepage\(Int.random(in: 100_000...999_999))"
        let setURL = URL(string: base + "/cookie/set?\(marker)=yes")!
        let showing = app.store.showingOverlay
        app.showBrowserPage()
        app.newPrivateBrowserPage(nil)
        guard let workspace = app.browserPageHost.controller?.workspace, let page = workspace.active, page.isPrivate else {
            return check(
                "New Private Page opens one full size", false,
                "showing before \(String(describing: showing)), now \(String(describing: app.store.showingOverlay)); pages \(app.browserPageHost.controller?.workspace?.pages.map(\.isPrivate) ?? [])"
            )
        }
        // The strip is redrawn on the main queue's next turn: waited for, read safely.
        let marked = await eventually(3) {
            let titles = self.app.browserPageHost.controller?.strip.titles ?? []
            return titles.indices.contains(workspace.activeIndex) && titles[workspace.activeIndex].hasPrefix(BrowserTabStrip.privateMark)
        }
        check("its tab says it is private", marked, "\(self.app.browserPageHost.controller?.strip.titles ?? [])")
        page.load(setURL)
        check("it loads", await eventually(5) { page.url == setURL && !page.isLoading })
        let store = page.webView.configuration.websiteDataStore
        check("its store is its own, in memory", !store.isPersistent && store !== BrowserDataStores.shared)
        let own = await eventuallyAsync(5) { await store.httpCookieStore.allCookies().contains { $0.name == marker } }
        check("its cookie is in its own store", own)
        let shared = await BrowserDataStores.shared.httpCookieStore.allCookies()
        check("…and not in the shared one", !shared.contains { $0.name == marker })
        app.saveSession(to: SessionState.defaultURL)
        let file = (try? String(contentsOf: SessionState.defaultURL, encoding: .utf8)) ?? ""
        check("never in the session", !file.contains(marker))

        workspace.close(workspace.activeIndex)
        check("closed, it isn't offered to reopen", !workspace.closedPages.contains { $0.absoluteString.contains(marker) })
        let fresh = workspace.newPrivatePage(URL(string: base + "/cookie/get?after=1")!)
        _ = await eventually(5) { !fresh.isLoading && fresh.url?.query == "after=1" }
        var body = ""
        for _ in 0..<30 {
            body = (try? await fresh.evaluate("document.body.innerText")) ?? ""
            if !body.isEmpty { break }
            await pause(0.1)
        }
        check("a new Private Page has none of its cookies", !body.contains(marker), body)
        workspace.close(workspace.pages.firstIndex { $0 === fresh } ?? workspace.activeIndex)
        check("nothing of it in the support folder", !Self.folderHolds(AppEnvironment.supportDirectory, marker))
    }

    /// Whether any file under `folder` (bounded) holds `text`.
    private static func folderHolds(_ folder: URL, _ text: String) -> Bool {
        guard let walk = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey]) else { return false }
        let needle = Data(text.utf8)
        var seen = 0
        for case let file as URL in walk {
            seen += 1
            if seen > 5000 { break }
            let values = try? file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            guard values?.isRegularFile == true, (values?.fileSize ?? 0) < 20_000_000, let data = try? Data(contentsOf: file) else { continue }
            if data.range(of: needle) != nil { return true }
        }
        return false
    }

    /// The session's part brought back in another window, as the next
    /// launch would: in the strip, nothing read until it shows, then its page.
    /// A session of before's Browser Page: its pages come back locked in
    /// the browser, the full size in the strip as it was.
    private func browserPageRestoreChecks(tab: Tab, pageURL: URL) async {
        let saved = BrowserPageSession(pages: [pageURL.absoluteString], active: 0, open: true)
        app.restoreBrowserPage(saved, kept: nil)
        check("a saved Browser Page puts the full size in the strip", app.store.openOverlays.contains(.browser))
        if app.browserItem?.isCollapsed != false { app.toggleBrowser(nil) }
        app.showSelectedBrowser()
        guard let workspace = app.browserWorkspace(for: tab) else { return check("the tab's browser", false) }
        let restored = await eventually(5) { workspace.pages.contains { $0.url == pageURL && $0.isKept } }
        check("…and its page comes back locked, nothing lost", restored, "\(workspace.pages.map { "\($0.url?.absoluteString ?? "-") kept \($0.isKept)" })")
        for index in workspace.pages.indices.reversed() where workspace.pages[index].url == pageURL {
            workspace.close(index)
        }
        app.closeOverlay(.browser)
    }
}
#endif
