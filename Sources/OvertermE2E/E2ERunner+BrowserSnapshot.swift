#if E2E
import AppKit
import WebKit

/// BROW-G7: an agent's snapshot reads a web component's open shadow root
/// and a same-origin frame, says checked, disabled and a select's choices,
/// and its refs click there; browser_wait waits for what comes later and
/// browser_press presses a key. The echo server's pages on localhost —
/// the one host the hosts scenario lists for agents.
extension E2ERunner {
    func browserSnapshotChecks() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        server.serve(
            "/frame.html", type: "text/html",
            body: Data("<html><body><button onclick=\"this.textContent='Framed clicked'\">Framed button</button></body></html>".utf8))
        server.serve(
            "/controls.html", type: "text/html",
            body: Data(
                """
                <html><head><title>Controls</title></head><body>
                <label><input type="checkbox" id="c" checked> Remember me</label>
                <button disabled>Not now</button>
                <select id="s"><option>Small</option><option selected>Medium</option></select>
                <input id="k" placeholder="Keys here">
                <div id="out"></div>
                <button id="later" onclick="setTimeout(() => { document.getElementById('out').textContent = 'Loaded later'; }, 600)">Load later</button>
                <x-panel></x-panel>
                <iframe src="/frame.html" width="300" height="80"></iframe>
                <script>
                customElements.define('x-panel', class extends HTMLElement {
                  constructor() {
                    super();
                    const root = this.attachShadow({mode: 'open'});
                    root.innerHTML = '<button id="sb">Shadow button</button>';
                    root.getElementById('sb').onclick = e => { e.target.textContent = 'Shadow clicked'; };
                  }
                });
                document.getElementById('k').addEventListener('keydown', e => { document.getElementById('out').textContent = 'key ' + e.key; });
                </script>
                </body></html>
                """.utf8))

        app.newTab(nil)
        guard let tab = app.store.selected else { return check("a tab", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        app.openInBrowser(URL(string: "http://localhost:\(server.port)/controls.html")!, for: tab)
        guard let workspace = app.browserWorkspaces[tab.id], let session = workspace.active else { return check("the tab has a browser", false) }
        check("the page loads", await eventually(5) { session.title == "Controls" && !session.isLoading })
        let pane = tab.terminal.processTag
        func tool(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool) {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { workspace }, pane: pane)
            let result = answer?["result"] as? [String: Any]
            return ((result?["content"] as? [[String: Any]])?.first?["text"] as? String ?? "", result?["isError"] as? Bool ?? (answer?["error"] != nil))
        }
        func ref(_ snapshot: String, _ name: String) -> String {
            snapshot.components(separatedBy: "\n").first { $0.contains("“\(name)”") }?.components(separatedBy: "[").dropFirst().first?
                .components(separatedBy: "]").first ?? ""
        }

        // The frame loads after the page: wait for its button first.
        let framed = await tool("browser_wait", ["text": "Framed button", "timeout": 5])
        check("browser_wait finds a same-origin frame's text", !framed.error, framed.text)
        let snapshot = await tool("browser_snapshot").text
        let lines = snapshot.components(separatedBy: "\n")
        check("a checked box says so", lines.contains { $0.contains("input[checkbox]") && $0.contains("(checked)") }, snapshot)
        check("a disabled button says so", lines.contains { $0.contains("“Not now”") && $0.contains("disabled") }, snapshot)
        check("a select lists its choices, the chosen marked", lines.contains { $0.contains("options: “Small”, “Medium” (selected)") }, snapshot)
        check("a web component's open shadow root is read", lines.contains { $0.contains("“Shadow button”") && $0.contains("in a component") }, snapshot)
        check("a same-origin frame is read", lines.contains { $0.contains("“Framed button”") && $0.contains("in a frame") }, snapshot)

        let shadow = await tool("browser_click", ["ref": ref(snapshot, "Shadow button")])
        check("a ref inside a shadow root clicks", shadow.text.contains("Shadow clicked"), String(shadow.text.prefix(400)))
        let inFrame = await tool("browser_click", ["ref": ref(shadow.text, "Framed button")])
        check("a ref inside a frame clicks", inFrame.text.contains("Framed clicked"), String(inFrame.text.prefix(400)))

        let pressed = await tool("browser_press", ["key": "a", "ref": ref(inFrame.text, "Keys here")])
        check("browser_press presses a key the page hears", pressed.text.contains("key a"), String(pressed.text.prefix(400)))
        _ = await tool("browser_click", ["ref": ref(pressed.text, "Load later")])
        let later = await tool("browser_wait", ["text": "Loaded later", "timeout": 5])
        check("browser_wait waits for what comes later", !later.error && later.text.contains("Loaded later"), later.text)
        let never = await tool("browser_wait", ["selector": "#never-there", "timeout": 1])
        check("…and says when it didn't come", never.error && never.text.contains("Waited") && never.text.contains("not found"), never.text)
    }
}
#endif
