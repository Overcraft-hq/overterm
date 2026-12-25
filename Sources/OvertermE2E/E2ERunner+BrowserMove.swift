#if E2E
import AppKit
import WebKit

/// Browser UX stage 5, run inside the `browserPage` scenario: a page locked
/// and unlocked where it is (what Move did) — the same object and web view,
/// its history, script state and console with it; an agent in the tab no
/// longer listing it (a call of its in flight ended, saying so), then
/// listing it again; the verb's words in the panel and ⌘K. Pages are the
/// echo server's on 127.0.0.1.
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

        // The lock's verbs, with an agent in the tab: they say what it means.
        let resumeKey = ObjectIdentifier(tab.terminal)
        let resumeBefore = tab.paneResumes[resumeKey]
        tab.paneResumes[resumeKey] = AgentResume(agent: .codex)
        defer { tab.paneResumes[resumeKey] = resumeBefore }
        let outWords = BrowserMove.title(.toBrowserPage, tabHasAgent: true)
        check("the lock says agents lose it", app.browserMove(for: page)?.title == outWords, app.browserMove(for: page)?.title ?? "none")
        let thisTabRow = BrowserPanel.sections(app.browserPanelInputs()).first { $0.id == .thisTab }?.rows.first { $0.url == secondURL }
        check("…and on the panel's row", thisTabRow.flatMap { app.browserPanelActions.moveTitle($0) } == outWords)
        check("…and in ⌘K", app.browserMovePaletteItems().map(\.title) == [outWords], "\(app.browserMovePaletteItems().map(\.title))")
        check("the agent lists it before", await browserToolText(tab, "browser_tabs").contains("\(marker)=2"))
        // An agent's call in flight on it, then the lock.
        let call = Task { @MainActor in
            await self.browserToolText(tab, "browser_evaluate", ["script": "new Promise(r => setTimeout(() => r('late'), 8000))"])
        }
        // Locked only once the call runs on the page: its end is the lock's, not a refusal at the door.
        check("the agent's call runs on the page", await eventually(10) { page.drivingCalls > 0 && page.driving?.running == true })
        check("locked by its own verb", app.moveBrowserPage(page) && page.isKept)
        let said = await call.value
        check("the call in flight ends saying the page is locked", said.contains("locked"), said)
        check("the same object and web view, nothing loaded again", tabWorkspace.pages.contains { $0 === page } && page.webView === web)
        check("…its history and script state with it", web.backForwardList.backList.count == history)
        let state = try? await page.evaluate("window.__moved")
        check("…its script's state", (state ?? "").contains(marker), state ?? "nil")
        check("…its console with it", page.console.count >= consoleCount)
        check("the tab's agent no longer lists it", await !browserToolText(tab, "browser_tabs").contains("\(marker)=2"))
        check("its tab shows 🔒", await eventually(3) { column.strip.kept.contains(true) })
        check("unlocked again", app.moveBrowserPage(page) && !page.isKept)
        check("…and the agent lists it again", await browserToolText(tab, "browser_tabs").contains("\(marker)=2"))
        if BrowserInspector(web).isOpen { column.toggleInspector() }
        if let index = tabWorkspace.pages.firstIndex(where: { $0 === page }) { tabWorkspace.close(index) }
    }
}
#endif
