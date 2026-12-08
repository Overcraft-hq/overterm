#if E2E
import AppKit
import WebKit

/// Stage 9, agents' browser tools at Safari's level: a page of the echo
/// server's (127.0.0.1, the scenario's own) with open and closed shadow
/// roots, a same-origin frame, a checked and disabled box, a select, a
/// hover tooltip, a form, text that comes late, a confirm and a prompt,
/// stored values and cookies. Every tool over the bridge, as the pane's
/// agent calls it; no cookie value, no stored value unasked.
extension E2ERunner {
    func browserAgentToolsChecks(workspace: BrowserWorkspace, tool: (String, [String: Any]) async -> String) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let cookieValue = "cookie-visible-value-1618"
        let httpOnlyValue = "httponly-value-1414"
        let tokenValue = "stored-token-value-2718"
        let plainValue = "stored-plain-value-3141"
        let page = """
            <html><head><title>Agent tools</title></head><body>
            <h1>Agent tools</h1>
            <div id="open-host"></div><div id="closed-host"></div>
            <label><input type="checkbox" id="agree" checked disabled> Agree</label>
            <select id="country" onchange="document.getElementById('chosen').textContent = 'Chose ' + this.value">
              <option value="fr">France</option><option value="tr">Turkey</option></select>
            <p id="chosen"></p>
            <button id="hov" onmouseenter="document.getElementById('tip').textContent = 'Tooltip shown'">Hover me</button><p id="tip"></p>
            <form onsubmit="event.preventDefault(); document.getElementById('sent').textContent = 'Submitted: ' + document.getElementById('word').value">
              <input id="word" placeholder="Word"></form><p id="sent"></p>
            <button id="conf" onclick="document.getElementById('answer').textContent = 'Confirmed: ' + confirm('Really delete?')">Delete all</button>
            <button id="prom" onclick="document.getElementById('answer').textContent = 'Hello ' + prompt('Your name?', 'Ada')">Name me</button>
            <p id="answer"></p>
            <iframe src="/agent-frame.html" style="height: 60px"></iframe>
            <div style="height: 3000px"></div><p>The end</p>
            <script>
            const open = document.getElementById('open-host').attachShadow({mode: 'open'});
            const b = document.createElement('button');
            b.textContent = 'Shadow button';
            b.addEventListener('click', () => { b.textContent = 'Shadow clicked'; });
            open.appendChild(b);
            const closed = document.getElementById('closed-host').attachShadow({mode: 'closed'});
            const s = document.createElement('span');
            s.textContent = 'Closed root text';
            closed.appendChild(s);
            setTimeout(() => { const p = document.createElement('p'); p.textContent = 'Ready now'; document.body.appendChild(p); }, 700);
            localStorage.setItem('plainNote', '\(plainValue)');
            localStorage.setItem('authToken', '\(tokenValue)');
            document.cookie = 'visible_c=\(cookieValue); path=/';
            </script></body></html>
            """
        server.serve("/agent-tools.html", type: "text/html", body: Data(page.utf8))
        server.serve("/agent-frame.html", type: "text/html", body: Data("<html><body><button>Frame button</button></body></html>".utf8))
        let shownBefore = workspace.activeIndex
        let session = workspace.newPage(URL(string: "\(server.baseURL)/agent-tools.html"))
        let store = session.webView.configuration.websiteDataStore.httpCookieStore
        let httpOnly = HTTPCookie(properties: [
            .name: "server_sid", .value: httpOnlyValue, .domain: "127.0.0.1", .path: "/", HTTPCookiePropertyKey("HttpOnly"): "TRUE",
        ])
        if let httpOnly { await store.setCookie(httpOnly) }
        let gateAsk = BrowserStorageGate.shared.ask
        var asked: [WriteConfirmation] = []
        BrowserStorageGate.shared.reset()
        BrowserStorageGate.shared.ask = { question in
            asked.append(question)
            return ""
        }
        defer {
            BrowserStorageGate.shared.ask = gateAsk
            BrowserStorageGate.shared.reset()
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        check("the tools' page loads", await eventually(5) { session.title == "Agent tools" && !session.isLoading }, session.title)
        let secrets = [cookieValue, httpOnlyValue, tokenValue]
        func clean(_ text: String) -> Bool { !secrets.contains { text.contains($0) } }
        func ref(_ text: String, _ name: String) -> String {
            text.components(separatedBy: "\n").first { $0.contains("“\(name)") }?.components(separatedBy: "[").dropFirst().first?
                .components(separatedBy: "]").first ?? ""
        }

        let snapshot = await tool("browser_snapshot", [:])
        check(
            "the snapshot goes into an open shadow root and a same-origin frame",
            snapshot.contains("“Shadow button” (in a component)") && snapshot.contains("“Frame button” (in a frame)")
                && snapshot.contains("(read through"), snapshot)
        check(
            "…with each control's state and a select's options",
            snapshot.contains("(disabled, checked)") && snapshot.contains("options: “France” (selected), “Turkey”"), snapshot)
        if BrowserAgentWorld.readsClosedShadowRoots {
            check("…and, on macOS 27, a closed shadow root", snapshot.contains("Closed root text"), snapshot)
        }
        check("…and no cookie value", clean(snapshot), snapshot)
        let shadowClicked = await tool("browser_click", ["ref": ref(snapshot, "Shadow button")])
        check("a ref inside a shadow root is clicked", shadowClicked.contains("Shadow clicked"), String(shadowClicked.prefix(600)))

        let waited = await tool("browser_wait", ["text": "Ready now", "timeout": 5])
        check("browser_wait waits for text that comes late", waited.contains("Ready now"), String(waited.prefix(300)))
        let timedOut = await tool("browser_wait", ["selector": "#never-there", "timeout": 0.5])
        check("…bounded: a selector that never shows is said", timedOut.contains("Waited") && timedOut.contains("not found"), timedOut)

        let hovered = await tool("browser_hover", ["ref": ref(snapshot, "Hover me")])
        check("browser_hover fires the page's mouseenter", hovered.contains("Tooltip shown"), String(hovered.prefix(600)))

        let field = ref(snapshot, "Word")
        _ = await tool("browser_press", ["key": "o", "ref": field])
        _ = await tool("browser_press", ["key": "k"])
        let submitted = await tool("browser_press", ["key": "Enter"])
        check(
            "browser_press types into the focused field and Enter submits its form",
            submitted.hasPrefix("Pressed Enter (submitted).") && submitted.contains("Submitted: ok"), String(submitted.prefix(600)))

        let chosen = await tool("browser_select", ["ref": ref(snapshot, "France"), "values": ["Turkey"]])
        check("browser_select picks an option and the page hears change", chosen.contains("Chose tr"), String(chosen.prefix(600)))

        let scrolled = await tool("browser_scroll", ["to": "bottom"])
        check("browser_scroll goes to the bottom", scrolled.hasPrefix("Scrolled to y=") && scrolled.contains("(the bottom)"), String(scrolled.prefix(200)))

        let confirming = await tool("browser_click", ["ref": ref(snapshot, "Delete all")])
        check(
            "a click that opens confirm() returns the dialog, not a hang",
            confirming.contains("asks to confirm: “Really delete?”"), confirming)
        check(
            "…shown to the person too, as a sheet where the page shows",
            session.pendingAgentDialog != nil && (BrowserParking.shared.holds(session.webView) || session.webView.window?.attachedSheet != nil))
        let blocked = await tool("browser_snapshot", [:])
        check("…other tools say the page is paused on it", blocked.hasPrefix("The page is paused on a dialog."), blocked)
        let confirmed = await tool("browser_dialog", ["accept": true])
        let sheetGone = await eventually(2) { session.webView.window?.attachedSheet == nil }
        check(
            "browser_dialog answers it, the sheet goes",
            confirmed.contains("Confirmed: true") && session.pendingAgentDialog == nil
                && sheetGone, String(confirmed.prefix(400)))
        _ = await tool("browser_click", ["ref": ref(snapshot, "Name me")])
        let prompted = await tool("browser_dialog", [:])
        check("a prompt is read with its default", prompted.contains("Your name?") && prompted.contains("default “Ada”"), prompted)
        let named = await tool("browser_dialog", ["accept": true, "text": "Grace"])
        check("…and answered with text", named.contains("Hello Grace"), String(named.prefix(400)))

        let cookies = await tool("browser_cookies", [:])
        check(
            "browser_cookies lists names and flags, never a value, no HttpOnly one",
            cookies.contains("visible_c") && !cookies.contains("server_sid") && cookies.contains("HttpOnly not listed") && clean(cookies), cookies)

        let sneaky = await tool("browser_evaluate", ["script": "window['local' + 'Stor' + 'age'].getItem('plainNote')"])
        check(
            "an evaluate that reaches storage unnamed gets its value masked", !sneaky.contains(plainValue) && sneaky.contains("masked") && asked.isEmpty,
            sneaky)
        let named2 = await tool("browser_evaluate", ["script": "document.cookie"])
        check(
            "an evaluate naming document.cookie is asked, and the cookie's value never comes back",
            asked.count == 1 && asked.last?.scope == server.baseURL && clean(named2), "\(asked.count): \(named2)")
        let keys = await tool("browser_storage", [:])
        check("browser_storage lists keys without asking again", keys.contains("authToken") && keys.contains("plainNote") && !keys.contains(plainValue) && asked.count == 1, keys)
        let values = await tool("browser_storage", ["values": true])
        check(
            "…its values once allowed, a secret-named one masked",
            values.contains(plainValue) && values.contains("authToken (23 characters): ••••••") && clean(values), values)
        let set = await tool("browser_storage_set", ["kind": "local", "key": "flag", "value": "on"])
        let stored = await tool("browser_evaluate", ["script": "localStorage.getItem('flag')"])
        check("browser_storage_set is asked every time, then writes", asked.count == 2 && set.contains("Set “flag”") && stored == "on", "\(asked.count) \(set) \(stored)")

        let viewport = await tool("set_viewport_size", ["width": 390, "height": 844])
        check("a viewport tool is answered plainly: no tool, the person's Device Mode", viewport.contains("Device Mode") && viewport.contains("no viewport-size"), viewport)

        check("no dialog's sheet is left on the window", session.pendingAgentDialog == nil && window.attachedSheet == nil, "\(window.attachedSheet.map { "\($0)" } ?? "none")")
        if let httpOnly { await store.deleteCookie(httpOnly) }
        for cookie in await store.allCookies() where cookie.name == "visible_c" { await store.deleteCookie(cookie) }
    }
}
#endif
