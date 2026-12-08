#if E2E
import AppKit
import WebKit

/// Browser Stage 3: the window's Browser Page over the body. Opened by its
/// command, a page loaded, parked while hidden and back when shown, kept
/// across a tab switch and its ✕ (which asks nothing), saved with the window
/// and brought back into another window as the next launch would; a Private
/// Page's cookie in its own store and nowhere else, gone when it closes; and
/// no agent's `browser_tabs` lists the page's pages. Pages are an echo
/// server's on 127.0.0.1: nothing leaves the machine.
extension E2ERunner {
    package func browserPageScenario() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }

        // The right slot and the columns, before.
        func columns() -> [Bool] { [app.sidebarItem, app.editorItem, app.diffItem, app.browserItem].map { $0?.isCollapsed ?? true } }
        let columnsBefore = columns()
        let slotWidthBefore = app.browserItem?.viewController.view.frame.width

        app.toggleBrowserPage(nil)
        check("Browser Page shows over the body", await eventually(3) { self.app.store.showingOverlay == .browser })
        check("…in the strip", app.store.openOverlays.contains(.browser))
        guard let controller = app.browserPageHost.controller else { return check("the page has its browser", false) }
        check("its own browser, not the column's", controller !== app.browser)
        check("no zoom button: it is the whole body", controller.zoomButton.isHidden && controller.isZoomed)

        let first = URL(string: base + "/cookie/get?page=docs")!
        app.showBrowserPage(first)
        guard let workspace = app.browserPageHost.workspace, let page = workspace.active else { return check("the page has a page", false) }
        check("it loads a local page", await eventually(5) { page.url == first && !page.isLoading })
        check("its web view is in the page", await eventually(3) { page.webView.isDescendant(of: controller.view) })
        check("…which is no tab's browser", !app.browserWorkspaces.values.contains { $0 === workspace })
        check("Develop acts on the page's page while it shows", app.developPage === page)
        check("the right slot is untouched", columns() == columnsBefore, "\(columns()) vs \(columnsBefore)")
        check(
            "…and the column keeps its width", app.browserItem?.viewController.view.frame.width == slotWidthBefore,
            "\(String(describing: app.browserItem?.viewController.view.frame.width))")

        // Hidden: parked off screen; shown: back in the page.
        app.hideOverlay()
        check("hidden, its page is parked", await eventually(3) { BrowserParking.shared.holds(page.webView) })
        check("…and Develop goes back to the tab's", app.developPage !== page)
        app.toggleBrowserPage(nil)
        check("shown again, its page is back", await eventually(3) { page.webView.isDescendant(of: controller.view) && workspace.active === page })

        // A tab switch leaves it alone.
        app.newTab(nil)
        check("a tab switch keeps its pages", workspace.pages.count == 1 && workspace.active === page)
        app.store.select(tab)

        // Saved with the window.
        let saved = await eventually(4) { SessionState.load()?.browserPage?.pages == [first.absoluteString] }
        check("its pages are saved with the window", saved, "\(String(describing: SessionState.load()?.browserPage))")
        check("…and that it was in the strip", SessionState.load()?.browserPage?.open == true)

        // ⌘K's rows.
        let rows = app.browserPagePaletteItems().map(\.title)
        check("⌘K offers the page, a Private Page and an address", ["Browser Page", "New Private Page", "Open in the Browser Page…"].allSatisfy(rows.contains), "\(rows)")

        await browserPageAgentChecks(tab: tab, pageURL: first)
        await browserPagePrivateChecks(base: base)
        await browserPageMoveChecks(tab: tab, base: base)
        await browserPageTabsChecks(base: base)

        // Its ✕: nothing asked, the pages kept behind it.
        check("its ✕ asks nothing", app.pages[.browser]?.mayClose == nil)
        app.closeOverlay(.browser)
        check("closed, it leaves the strip", !app.store.openOverlays.contains(.browser) && app.store.showingOverlay == nil)
        check("…its pages kept, parked", workspace.pages.contains { $0 === page } && BrowserParking.shared.holds(page.webView))

        await browserPageRestoreChecks(pageURL: first)
        workspace.closeAll()
    }

    /// No pane's bridge reaches the page: `browser_tabs` over HTTP, as an
    /// agent in the tab calls it, never lists the page's pages.
    private func browserPageAgentChecks(tab: Tab, pageURL: URL) async {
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
        check("an agent's browser_tabs answers", !text.isEmpty, "\(String(describing: answer))")
        check("…and never lists the Browser Page's pages", !text.contains(pageURL.query ?? "page=docs"), text)
        check("the pane's browser is its tab's, never the window's", app.agentBrowser(forPane: tag) as AnyObject? !== app.browserPageHost.workspace)

        // Every tool that takes a tab index, over every index past the
        // tab's own pages — where the Browser Page's would be if a tool
        // could reach them: none lists, reads, selects or closes one, and
        // no tool offered moves a page anywhere.
        let listed = await post(["jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": [:]])
        let names = (((listed?["result"] as? [String: Any])?["tools"] as? [[String: Any]]) ?? []).compactMap { $0["name"] as? String }
        check(
            "no tool offered moves a page or names the Browser Page",
            !names.isEmpty && !names.contains { $0.contains("move") || $0.contains("browser_page") || $0.contains("adopt") }, "\(names)")
        guard let pageWorkspace = app.browserPageHost.workspace else { return check("the Browser Page has its pages", false) }
        let pagesBefore = pageWorkspace.pages.map { ObjectIdentifier($0) }
        let activeBefore = pageWorkspace.activeIndex
        let own = app.browserWorkspaces[tab.id]?.pages.count ?? 0
        var said: [String] = []
        for index in own..<(own + pageWorkspace.pages.count + 2) {
            for (name, key) in [("browser_tab_select", "index"), ("browser_network", "tab"), ("browser_network_request", "tab"), ("browser_tab_close", "index")] {
                var arguments: [String: Any] = [key: index]
                if name == "browser_network_request" { arguments["id"] = 1 }
                let answer = await post(["jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": ["name": name, "arguments": arguments]])
                said.append((((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(answer as Any)")
            }
        }
        check("…no index reaches the Browser Page's pages", !said.contains { $0.contains(pageURL.query ?? "page=docs") }, said.joined(separator: "\n"))
        check(
            "…which are all still there, as they were",
            pageWorkspace.pages.map { ObjectIdentifier($0) } == pagesBefore && pageWorkspace.activeIndex == activeBefore
                && !app.browserWorkspaces.values.contains { $0 === pageWorkspace })
    }

    /// A Private Page: its own store, in memory; its cookie nowhere else,
    /// not in the session, gone when it closes.
    private func browserPagePrivateChecks(base: String) async {
        let marker = "privatepage\(Int.random(in: 100_000...999_999))"
        let setURL = URL(string: base + "/cookie/set?\(marker)=yes")!
        let showing = app.store.showingOverlay
        app.showBrowserPage()
        app.newPrivateBrowserPage(nil)
        guard let workspace = app.browserPageHost.workspace, let page = workspace.active, page.isPrivate else {
            return check(
                "New Private Page opens one on the Browser Page", false,
                "showing before \(String(describing: showing)), now \(String(describing: app.store.showingOverlay)); pages \(app.browserPageHost.workspace?.pages.map(\.isPrivate) ?? []) active \(app.browserPageHost.workspace?.activeIndex ?? -1); column \(app.browser?.workspace?.pages.map(\.isPrivate) ?? [])"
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
    private func browserPageRestoreChecks(pageURL: URL) async {
        app.showBrowserPage()
        app.saveSession(to: SessionState.defaultURL)
        guard let saved = SessionState.load()?.browserPage else { return check("the page's part of the session", false) }
        let other = TerminalWindowController.openWindow(beside: app)
        defer { other.window?.close() }
        other.restoreBrowserPage(saved)
        check("restored, it is in the strip", other.store.openOverlays.contains(.browser) && other.store.showingOverlay == nil)
        check("…its pages not loaded while it is hidden", other.browserPageHost.workspace == nil)
        other.toggleBrowserPage(nil)
        guard let workspace = other.browserPageHost.workspace, let page = workspace.active else { return check("shown, its pages come back", false) }
        check("shown, its pages come back", workspace.pages.map(\.url) == [pageURL], "\(workspace.pages.map(\.url))")
        check("…and load", await eventually(5) { page.url == pageURL && !page.isLoading })
        check("…in that window's page", await eventually(3) { other.browserPageHost.controller.map { page.webView.isDescendant(of: $0.view) } == true })
        workspace.closeAll()
    }
}
#endif
