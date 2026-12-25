#if E2E
import AppKit
import WebKit

/// BROW-N8, run inside the `browser` scenario: a page kept while switching
/// tabs — still shown in another tab's browser, the same web view and
/// history; no agent of either tab reaching it (their calls refused, their
/// lists without it), the person's own Ask refused too; the window's session
/// keeping it, brought back in another window; a closing tab leaving it in
/// the window; then Move to Tab ▸ — the page in the other tab's browser,
/// history and script state intact, that tab's agents seeing it and the old
/// tab's not. Pages are an echo server's on 127.0.0.1.
extension E2ERunner {
    /// An MCP tool's text and whether it is an error, called as the agent in `tab`'s pane calls it.
    private func keepToolCall(_ tab: Tab, _ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool) {
        guard let port = BrowserBridge.shared.port else { return ("no bridge", true) }
        let tag = tab.terminal.processTag
        let endpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(tag)")!
        func post(_ body: [String: Any]) async -> [String: Any]? {
            var request = URLRequest(url: endpoint)
            request.httpMethod = "POST"
            request.timeoutInterval = 30
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
            request.setValue("Bearer \(BrowserBridge.shared.token(forPane: tag))", forHTTPHeaderField: "Authorization")
            request.httpBody = try? JSONSerialization.data(withJSONObject: body)
            guard let (data, _) = try? await URLSession.shared.data(for: request) else { return nil }
            return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        }
        _ = await post(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2025-06-18"]])
        let answer = await post(["jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": ["name": name, "arguments": arguments]])
        let result = answer?["result"] as? [String: Any]
        let text = ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(answer as Any)"
        return (text, result?["isError"] as? Bool ?? false)
    }

    func browserKeepChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the keep checks' echo server starts", false, "\(error)") }
        defer { server.stop() }
        let base = server.baseURL
        if app.store.showingOverlay != nil { app.hideOverlay() }
        app.store.select(tab)
        if app.browserItem?.isCollapsed != false { app.toggleBrowser(nil) }
        let marker = "keep\(Int.random(in: 100_000...999_999))"
        let firstURL = URL(string: base + "/cookie/get?\(marker)=1")!
        let secondURL = URL(string: base + "/cookie/get?\(marker)=2")!
        app.openInBrowser(firstURL, for: tab, newPage: true)
        guard let column = app.browser, let tabWorkspace = app.browserWorkspaces[tab.id], let page = tabWorkspace.active, page.url == firstURL
        else { return check("a page to keep in the tab's column", false) }
        check("it loads", await eventually(5) { !page.isLoading && page.webView.url == firstURL })
        page.load(secondURL)
        check("…and a second address in it", await eventually(5) { !page.isLoading && page.webView.url == secondURL })
        let web = page.webView
        let history = web.backForwardList.backList.count
        _ = try? await page.evaluate("window.__kept = '\(marker)'; 1")

        // The page's menu offers both verbs.
        let menu = column.tabMenu(for: tabWorkspace.activeIndex)
        let keepItem = menu?.items.first { $0.identifier?.rawValue == "browserTabKeep" }
        check("the page's menu has Keep While Switching Tabs, off", keepItem?.title == BrowserKeptPage.keepTitle && keepItem?.state == .off)
        check("…and Move to Tab ▸", menu?.items.contains { $0.identifier?.rawValue == "browserTabMoveToTab" && $0.submenu != nil } == true)

        // Kept: first in the strip, marked.
        check("kept", app.setBrowserPageKept(page, true) && page.isKept)
        check(
            "first in the strip, marked kept", await eventually(2) { tabWorkspace.pages.first === page && column.strip.kept.first == true },
            "\(tabWorkspace.pages.map { "\($0.url?.query ?? "-") pin \($0.isPinned) kept \($0.isKept)" }), strip \(column.strip.kept)")
        let keptMenu = column.tabMenu(for: 0)?.items.first { $0.identifier?.rawValue == "browserTabKeep" }
        check("…the item ticked", keptMenu?.state == .on)

        // Another tab: the page still shows, as itself.
        app.newTab(nil)
        guard let other = app.store.selected, other !== tab else { return check("another tab", false) }
        check(
            "another tab's browser shows the kept page",
            await eventually(5) {
                self.app.browserWorkspaces[other.id]?.active === page && column.workspace === self.app.browserWorkspaces[other.id]
            }, "\(app.browserWorkspaces[other.id]?.pages.map(\.url) as Any)")
        check("…no longer in the first tab's", !tabWorkspace.pages.contains { $0 === page })
        check("…the same web view, in the column", await eventually(3) { page.webView === web && web.isDescendant(of: column.view) })
        check("…not loaded again: its history", web.backForwardList.backList.count == history && web.url == secondURL)

        // No agent reaches it.
        let snapshot = await keepToolCall(other, "browser_snapshot")
        check("an agent's browser_snapshot from the other tab is refused", snapshot.error && snapshot.text == BrowserKeptPage.agentRefusal, snapshot.text)
        let shot = await keepToolCall(other, "browser_screenshot")
        check("…and its screenshot", shot.error && shot.text == BrowserKeptPage.agentRefusal, shot.text)
        let storage = await keepToolCall(other, "browser_storage")
        check("…and its storage read", storage.error && storage.text == BrowserKeptPage.agentRefusal, storage.text)
        let otherTabs = await keepToolCall(other, "browser_tabs")
        check("…its browser_tabs doesn't list it", !otherTabs.text.contains(marker) && otherTabs.text.contains(BrowserKeptPage.tabsNote), otherTabs.text)
        let firstTabs = await keepToolCall(tab, "browser_tabs")
        check("…nor does the first tab's", !firstTabs.text.contains(marker), firstTabs.text)
        check("nothing recorded on its Agent tab", page.agentActions.rows.isEmpty)
        // The person's own Ask an Agent is refused too.
        app.askAboutPage(page)
        await pause(0.8)
        check("✦ on a kept page asks no agent", app.window?.attachedSheet == nil)

        // The window's session keeps it, no tab's.
        app.saveSession(to: SessionState.defaultURL)
        let saved = SessionState.load()
        check("saved as the window's kept page", saved?.keptBrowserPages?.pages.contains(secondURL.absoluteString) == true, "\(saved?.keptBrowserPages as Any)")
        check("…showing", saved?.keptBrowserPages?.open == true)
        let tabPages = (saved?.tabs ?? []).flatMap { $0.browserPages ?? [] }
        check("…and with no tab", !tabPages.contains(secondURL.absoluteString), "\(tabPages)")
        if let part = saved?.keptBrowserPages {
            let window = TerminalWindowController.openWindow(beside: app)
            window.restoreKeptBrowserPages(part)
            if window.browserItem?.isCollapsed != false { window.toggleBrowser(nil) }
            check(
                "brought back kept in another window's browser",
                await eventually(5) { window.keptBrowserPages.contains { $0.url == secondURL } }, "\(window.keptBrowserPages.map(\.url))")
            for workspace in window.browserWorkspaces.values { workspace.closeAll() }
            window.window?.close()
            app.window?.makeKeyAndOrderFront(nil)
        }

        // A closing tab leaves it in the window.
        app.closeTabsWithoutAsking([other])
        check(
            "the tab closing leaves the kept page in the window, showing",
            await eventually(5) { column.workspace?.active === page && page.isKept && page.webView === web }, "\(column.workspace?.pages.map(\.url) as Any)")
        app.store.select(tab)
        check("back in the first tab's browser", await eventually(3) { tabWorkspace.pages.first === page && tabWorkspace.active === page })

        // Turned off: it stays here, and this tab's agents see it.
        check("no longer kept", app.setBrowserPageKept(page, false) && !page.isKept && tabWorkspace.pages.contains { $0 === page })
        let seen = await keepToolCall(tab, "browser_tabs")
        check("…the tab's agent lists it now", seen.text.contains("\(marker)=2"), seen.text)

        // Move to Tab ▸.
        app.newTab(nil)
        guard let target = app.store.selected, target !== tab else { return check("a tab to move to", false) }
        app.store.select(tab)
        _ = await eventually(3) { column.workspace === tabWorkspace }
        let rows =
            column.tabMenu(for: tabWorkspace.pages.firstIndex { $0 === page } ?? 0)?.items.first {
                $0.identifier?.rawValue == "browserTabMoveToTab"
            }?.submenu?.items.map(\.title) ?? []
        check("Move to Tab ▸ lists the other tabs by title", rows.contains(target.title) && rows.count == app.store.tabs.count - 1, "\(rows)")
        check("moved to the other tab", app.movePage(page, toTab: target))
        let targetWorkspace = app.browserWorkspaces[target.id]
        check("in that tab's browser, showing there", targetWorkspace?.active === page && !tabWorkspace.pages.contains { $0 === page })
        check("…the same web view: its history", page.webView === web && web.backForwardList.backList.count == history && web.url == secondURL)
        let state = (try? await page.evaluate("window.__kept")) ?? ""
        check("…and its script state", state == marker, state)
        let theirs = await keepToolCall(target, "browser_tabs")
        check("that tab's agent lists it", theirs.text.contains("\(marker)=2"), theirs.text)
        let gone = await keepToolCall(tab, "browser_tabs")
        check("the old tab's agent no longer does", !gone.text.contains(marker), gone.text)
        app.store.select(target)
        check("selected, the column shows it", await eventually(3) { column.session === page && web.isDescendant(of: column.view) })

        // Left as found.
        app.store.select(tab)
        app.closeTabsWithoutAsking([target])
        app.closeBrowser()
    }
}
#endif
