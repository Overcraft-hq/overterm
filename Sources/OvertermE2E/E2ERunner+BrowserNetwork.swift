#if E2E
import AppKit
import WebKit

/// BROW-G6: a page's fetch and XHR requests are kept — method, address,
/// status, time — a secret query value masked, a failure said in the
/// console and counted on its strip, and `browser_network` gives an agent
/// the failures. The echo server's `/status/<code>` on 127.0.0.1.
extension E2ERunner {
    func browserNetworkChecks() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        // localhost: the hosts scenario lists only it for agents, so the tool reads without a question.
        let base = "http://localhost:\(server.port)"
        app.openInBrowser(URL(string: base + "/echo?start=1")!, for: tab)
        guard let workspace = app.browserWorkspaces[tab.id], let session = workspace.active else { return check("the tab has a browser", false) }
        check("the page loads", await eventually(5) { session.url?.path == "/echo" && !session.isLoading })
        for _ in 0..<50 {
            if (try? await session.evaluate("location.pathname")) == "/echo" { break }
            await pause(0.1)
        }

        _ = try? await session.evaluate(
            """
            fetch('/status/500?api_key=sekrit123')
              .then(() => new Promise(done => { const x = new XMLHttpRequest(); x.open('GET', '/status/404'); x.onloadend = done; x.send(); }))
              .then(() => fetch('/echo?fine=1'))
              .then(() => 1)
            """)
        let kept = await eventually(5) { session.network.count >= 3 }
        let lines = session.network.map(\.line)
        check("the page's fetch and XHR requests are kept", kept && lines.contains { $0.hasPrefix("GET \(base)/status/500") }, "\(lines)")
        check("…a secret query value masked", !lines.joined().contains("sekrit123") && lines.contains { $0.contains("api_key=••••••") }, "\(lines)")
        check("…the failures counted", session.failedRequests == 2, "\(session.failedRequests)")
        check("…and said in the console", session.console.contains { $0.level == "error" && $0.message.contains("/status/404 → 404") })

        let answer = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "browser_network", "arguments": [:] as [String: Any]]],
            browser: { workspace }, pane: tab.terminal.processTag)
        let text = (((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        check(
            "browser_network gives an agent the failures alone",
            text.contains("→ 500") && text.contains("→ 404") && !text.contains("fine=1") && !text.contains("sekrit123"), text)
    }
}
#endif
