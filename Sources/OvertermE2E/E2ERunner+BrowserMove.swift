#if E2E
import AppKit
import WebKit

/// Browser Stage 5, run inside the `browserPage` scenario: a page moved from
/// a tab's column to the Browser Page and back — the same object and web
/// view, its history, its script state and console with it, its inspector
/// open again docked in the new place; the two workspaces' lists; an agent
/// in the tab no longer listing it (and a call of its in flight ended with
/// the moved sentence), then listing it again once it is back; the verbs'
/// words; the session following where it lives, brought back in another
/// window. Pages are the echo server's on 127.0.0.1.
extension E2ERunner {
    /// An MCP tool's text, called as the agent in `tab`'s pane calls it.
    private func browserToolText(_ tab: Tab, _ name: String, _ arguments: [String: Any] = [:]) async -> String {
        guard let port = BrowserBridge.shared.port else { return "no bridge" }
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
        return (((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(answer as Any)"
    }

    func browserPageMoveChecks(tab: Tab, base: String) async {
        if app.store.showingOverlay != nil { app.hideOverlay() }
        app.store.select(tab)
        let marker = "move\(Int.random(in: 100_000...999_999))"
        let firstURL = URL(string: base + "/cookie/get?\(marker)=1")!
        let secondURL = URL(string: base + "/cookie/get?\(marker)=2")!
        app.openInBrowser(firstURL, for: tab, newPage: true)
        guard let column = app.browser, let tabWorkspace = app.browserWorkspaces[tab.id], let page = tabWorkspace.active, page.url == firstURL
        else { return check("a page in the tab's column", false) }
        check("it loads", await eventually(5) { !page.isLoading && page.webView.url == firstURL })
        page.load(secondURL)
        check("…and a second address in it", await eventually(5) { !page.isLoading && page.webView.url == secondURL })
        let web = page.webView
        let history = web.backForwardList.backList.count
        _ = try? await page.evaluate("window.__moved = '\(marker)'; console.log('before the move \(marker)'); 1")
        check("its console has the line", await eventually(3) { page.console.contains { $0.message.contains("before the move \(marker)") } })
        let consoleCount = page.console.count

        // The inspector open in the column.
        column.showInspector()
        check("the inspector opens in the column", await eventually(5) { BrowserInspector(web).isOpen })

        // The verbs, with an agent in the tab: they say what it means.
        let resumeKey = ObjectIdentifier(tab.terminal)
        let resumeBefore = tab.paneResumes[resumeKey]
        tab.paneResumes[resumeKey] = AgentResume(agent: .codex)
        defer { tab.paneResumes[resumeKey] = resumeBefore }
        let outWords = BrowserMove.title(.toBrowserPage, tabHasAgent: true)
        check("the verb out says agents lose it", app.browserMove(for: page)?.title == outWords, app.browserMove(for: page)?.title ?? "none")
        let menuItem = column.tabMenu(for: tabWorkspace.activeIndex)?.items.first { $0.identifier?.rawValue == "browserTabMove" }
        check("…in the page's tab menu", menuItem?.title == outWords, menuItem?.title ?? "no item")
        column.updateMoveButton()
        check("…and on the toolbar", !column.moveButton.isHidden && column.moveButton.toolTip == outWords, column.moveButton.toolTip ?? "")
        let thisTabRow = BrowserPanel.sections(app.browserPanelInputs()).first { $0.id == .thisTab }?.rows.first { $0.url == secondURL }
        check("…and on the panel's row", thisTabRow.flatMap { app.browserPanelActions.moveTitle($0) } == outWords)
        check("…and in ⌘K", app.browserMovePaletteItems().map(\.title) == [outWords], "\(app.browserMovePaletteItems().map(\.title))")
        check("the agent lists it before", await browserToolText(tab, "browser_tabs").contains("\(marker)=2"))

        // An agent's call in flight on it, then the move.
        let call = Task { @MainActor in
            await self.browserToolText(tab, "browser_evaluate", ["script": "new Promise(r => setTimeout(() => r('late'), 8000))"])
        }
        await pause(0.8)
        check("moved to the Browser Page", app.moveBrowserPage(page))
        let said = await call.value
        check("the call in flight ends saying the person moved it", said.contains("moved this page out of this tab"), said)

        guard let pageWorkspace = app.browserPageHost.workspace, let host = app.browserPageHost.controller else {
            return check("the Browser Page holds it", false)
        }
        check("the Browser Page shows, on the moved page", app.store.showingOverlay == .browser && pageWorkspace.active === page)
        check("out of the tab's list", !tabWorkspace.pages.contains { $0 === page })
        check("the same web view, in the page's view", await eventually(3) { page.webView === web && web.isDescendant(of: host.view) })
        check("not loaded again: its history", web.backForwardList.backList.count == history && web.url == secondURL, "\(web.backForwardList.backList.count) vs \(history)")
        let state = (try? await page.evaluate("window.__moved")) ?? ""
        check("…and its script state", state == marker, state)
        check("…and its console", page.console.count >= consoleCount && page.console.contains { $0.message.contains("before the move \(marker)") })
        check(
            "the inspector open again, docked in the page", await eventually(8) { BrowserInspector(web).isOpen && web.superview === host.pageContainer },
            "open \(BrowserInspector(web).isOpen), wanted \(page.inspectorWanted)")
        let tabs = await browserToolText(tab, "browser_tabs")
        check("the agent's browser_tabs no longer lists it", !tabs.contains("\(marker)=2"), tabs)
        check("…nor does any tool of its reach it", app.agentBrowser(forPane: tab.terminal.processTag) as AnyObject? !== pageWorkspace)
        app.hideOverlay()
        app.showBrowserPage()

        // The verb back.
        let inWords = BrowserMove.title(.toTab, tabHasAgent: true)
        check("the verb back says agents will see it", app.browserMove(for: page)?.title == inWords, app.browserMove(for: page)?.title ?? "none")
        let pageRow = BrowserPanel.sections(app.browserPanelInputs()).first { $0.id == .browserPage }?.rows.first { $0.url == secondURL }
        check("…on the panel's Browser Page row", pageRow.flatMap { app.browserPanelActions.moveTitle($0) } == inWords)
        check("…in ⌘K while the page shows", app.browserMovePaletteItems().map(\.title) == [inWords])

        // The session, while it is on the Browser Page; and brought back.
        app.saveSession(to: SessionState.defaultURL)
        let saved = SessionState.load()
        check("saved with the window's page", saved?.browserPage?.pages.contains(secondURL.absoluteString) == true, "\(saved?.browserPage as Any)")
        let tabPages = (saved?.tabs ?? []).flatMap { $0.browserPages ?? [] }
        check("…and no longer with any tab", !tabPages.contains(secondURL.absoluteString), "\(tabPages)")
        if let part = saved?.browserPage {
            let other = TerminalWindowController.openWindow(beside: app)
            other.restoreBrowserPage(part)
            other.toggleBrowserPage(nil)
            let restored = other.browserPageHost.workspace?.pages.map(\.url) ?? []
            check("brought back on another window's Browser Page", restored.contains(secondURL), "\(restored)")
            other.browserPageHost.workspace?.closeAll()
            other.window?.close()
        }

        // Back into the tab.
        check("moved back into this tab", app.moveBrowserPage(page))
        check("the column shows it, the page gone", app.store.showingOverlay == nil && tabWorkspace.active === page && !pageWorkspace.pages.contains { $0 === page })
        check("the same web view, in the column", await eventually(3) { page.webView === web && web.isDescendant(of: column.view) })
        check("…its history still", web.backForwardList.backList.count == history && web.url == secondURL)
        check("the inspector open again in the column", await eventually(8) { BrowserInspector(web).isOpen && web.superview === column.pageContainer })
        let back = await browserToolText(tab, "browser_tabs")
        check("the agent lists it again", back.contains("\(marker)=2"), back)
        app.saveSession(to: SessionState.defaultURL)
        let again = SessionState.load()
        check(
            "saved with the tab again, not the page",
            !(again?.browserPage?.pages ?? []).contains(secondURL.absoluteString)
                && (again?.tabs ?? []).contains { ($0.browserPages ?? []).contains(secondURL.absoluteString) })

        // Left as found: the inspector shut, the column narrow, the page closed.
        if BrowserInspector(web).isOpen { column.toggleInspector() }
        if app.zoomedColumn == .browser { app.setZoomed(nil) }
        if let index = tabWorkspace.pages.firstIndex(where: { $0 === page }) { tabWorkspace.close(index) }
        app.closeBrowser()
    }
}
#endif
