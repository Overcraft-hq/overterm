#if E2E
import AppKit
import WebKit

/// BROW-N5, what agents did on a page: the console area's Agent tab lists
/// each browser call a pane's agent made — click with the element's ref and
/// name, type into a field by its label, evaluate, a refusal, a failure —
/// who asked, and how it ended; a password field's text and a script's
/// secret never shown. The ring over a clicked element is drawn in the
/// app's world, fixed, taking no events and moving nothing, and gone after
/// its time; `browser.showAgentActions` off draws none. The echo server's
/// page on localhost, called as the pane's agent calls (`MCPAsker`'s pane).
extension E2ERunner {
    func browserAgentActionsChecks(tab: Tab, workspace: BrowserWorkspace) async {
        guard let browser = app.browser else { return check("a browser", false) }
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let password = "hunter2-Quokka-Pass"
        server.serve(
            "/agent-actions.html", type: "text/html",
            body: Data(
                """
                <html><head><title>Agent actions</title></head><body>
                <button id="save" onclick="this.textContent='Saved'">Save</button>
                <label for="mail">Email</label><input id="mail">
                <label for="pw">Password</label><input id="pw" type="password">
                <p id="tail">The end</p>
                </body></html>
                """.utf8))
        let pane = tab.terminal.processTag
        func tool(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool) {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { workspace }, pane: pane)
            let result = answer?["result"] as? [String: Any]
            return ((result?["content"] as? [[String: Any]])?.first?["text"] as? String ?? "", result?["isError"] as? Bool ?? (answer?["error"] != nil))
        }
        func ref(_ snapshot: String, _ name: String) -> String {
            snapshot.components(separatedBy: "\n").first { $0.contains(name) }?.components(separatedBy: "[").dropFirst().first?
                .components(separatedBy: "]").first ?? ""
        }
        let shownBefore = workspace.activeIndex
        let ringDuration = BrowserAgentActions.ringDuration
        let session = workspace.newPage(URL(string: "http://localhost:\(server.port)/agent-actions.html"))
        defer {
            BrowserAgentActions.ringDuration = ringDuration
            Settings.shared.set("browser.showAgentActions", nil)
            Settings.shared.set("browser.agentHosts", nil)
            MCPApprovals.shared.inFront = nil
            AgentHostGate.shared.reset()
            browser.showConsoleArea(nil)
            if let index = workspace.pages.firstIndex(where: { $0 === session }) { workspace.close(index) }
            if workspace.pages.indices.contains(shownBefore) { workspace.select(shownBefore) }
        }
        check("the agent actions page loads", await eventually(5) { session.title == "Agent actions" && !session.isLoading }, session.title)
        browser.showConsoleArea(.agent)
        check(
            "the Agent tab shows, empty, for a page no agent touched",
            !browser.agentActionsPanel.isHidden && browser.agentButtonTitle.hasPrefix("▾ Agent")
                && browser.agentActionsPanel.lines.first?.hasPrefix("Nothing yet") == true,
            "\(browser.agentButtonTitle) \(browser.agentActionsPanel.lines)")

        let snapshot = await tool("browser_snapshot").text
        let save = ref(snapshot, "“Save”")
        // The snapshot names an input by its placeholder (none here); the row by its <label>.
        let mail = ref(snapshot, "input[text]")
        let field = ref(snapshot, "input[password]")
        check("the page's refs", !save.isEmpty && !mail.isEmpty && !field.isEmpty, snapshot)

        // Browser UX stage 3: the band names the agent while it drives the
        // page and a moment after; Take Over holds its calls until Give Back.
        check(
            "the driving band shows after the agent's call, naming it",
            await eventually(2) { browser.isDrivingBandShown && browser.drivingWords.contains("is using this page") }, browser.drivingWords)
        session.takeOver()
        check("…Take Over says so in the band", await eventually(2) { browser.takeOverButton.title == "Give Back" })
        let held = await tool("browser_snapshot")
        check("…and holds the agent's next call", held.error && held.text == BrowserDriving.takenOverRefusal, held.text)
        session.giveBack()
        check("…Give Back lets it run again", await tool("browser_snapshot").error == false)

        // The ring: drawn over the clicked button, in the app's world.
        BrowserAgentActions.ringDuration = 6
        let layout = "document.documentElement.scrollHeight + ',' + document.body.getBoundingClientRect().height + ',' + document.getElementById('tail').getBoundingClientRect().top"
        // The page fills its view (no doctype), and the Agent tab opened
        // above makes the view shorter: measured once that is laid out and
        // the page has the view's height, or the resize reads as the ring's.
        _ = await eventuallyAsync(5) {
            // The console's height is a constraint: laid out at the next pass.
            browser.view.layoutSubtreeIfNeeded()
            guard let height = try? await session.evaluate("String(window.innerHeight)"), let inner = Double(height) else { return false }
            return abs(inner - session.webView.bounds.height) < 1
        }
        let before = (try? await session.evaluate(layout)) ?? "?"
        let ringsBefore = session.agentRingsDrawn
        let clicked = await tool("browser_click", ["ref": save])
        check("the agent's click is done", !clicked.error && clicked.text.contains("Saved"), String(clicked.text.prefix(300)))
        let ring =
            (try? await session.evaluate(
                """
                (() => { const r = document.querySelectorAll('[data-overterm-agent-ring]');
                  if (r.length !== 1) return 'count ' + r.length;
                  const s = getComputedStyle(r[0]);
                  return [s.position, s.pointerEvents, r[0].shadowRoot === null, r[0].getAttribute('aria-hidden')].join(','); })()
                """)) ?? "?"
        check("a ring is drawn over the element it clicked", session.agentRingsDrawn == ringsBefore + 1, "\(session.agentRingsDrawn - ringsBefore)")
        check(
            "…fixed, taking no events, its box closed to the page's script, hidden from assistive tech",
            ring == "fixed,none,true,true", ring)
        let after = (try? await session.evaluate(layout)) ?? "!"
        check("…and the page's layout is as it was", before == after, "\(before) → \(after)")

        // Typed text: the field by its label, a password field's text masked.
        _ = await tool("browser_type", ["ref": mail, "text": "ada@example.com"])
        _ = await tool("browser_type", ["ref": field, "text": password, "submit": false])
        let typed = (try? await session.evaluate("document.getElementById('pw').value")) ?? ""
        check("the password field was typed into", typed == password, "\(typed.count) characters")
        _ = await tool("browser_evaluate", ["script": "const password = \"s3cret-Quokka\"; document.title"])
        _ = await tool("browser_click", ["ref": "e999"])

        let rows = session.agentActions.rows
        let actions = rows.map(\.action)
        check("the click is a row: its ref and name", actions.contains("click \(save) “Save”"), "\(actions)")
        check("typing names its field by its label", actions.contains("type into \(mail) “Email”: “ada@example.com”"), "\(actions)")
        check("a password field's text is masked", actions.contains("type into \(field) “Password”: ‹hidden›"), "\(actions)")
        check(
            "an evaluate's script is shown, its secret scrubbed",
            actions.contains { $0.hasPrefix("evaluate const password") } && !actions.joined().contains("s3cret-Quokka"), "\(actions)")
        check("a failed call says so", rows.last?.action == "click e999" && rows.last?.outcome.words == "failed", "\(rows.last.map(BrowserAgentActions.line) ?? "-")")
        check(
            "each row names the agent's tab and says done",
            rows.dropLast().allSatisfy { $0.asker.contains("in the tab “") && $0.outcome == .done }, "\(rows.map(\.asker)) \(rows.map(\.outcome.words))")
        // The tab follows the page's rows on the main queue's next turn.
        let listed = await eventually(3) { browser.agentActionsPanel.lines.count == session.agentActions.rows.count }
        let lines = browser.agentActionsPanel.lines
        check(
            "the Agent tab lists them, nothing typed into the password field in it",
            listed && lines.contains { $0.contains("click \(save) “Save”") } && !lines.joined().contains(password), "\(lines)")
        check(
            "…and its button counts the failure", await eventually(3) { browser.agentButtonTitle.contains("✕ 1") }, browser.agentButtonTitle)

        // The ring goes once its time is up.
        check(
            "the ring is removed after its time",
            await eventuallyAsync(9) { ((try? await session.evaluate("document.querySelectorAll('[data-overterm-agent-ring]').length")) ?? "?") == "0" })
        BrowserAgentActions.ringDuration = ringDuration

        // browser.showAgentActions off: rows still, no ring.
        Settings.shared.set("browser.showAgentActions", .bool(false))
        let ringsOff = session.agentRingsDrawn
        let countOff = session.agentActions.rows.count
        let snapshotOff = await tool("browser_snapshot").text
        _ = await tool("browser_click", ["ref": ref(snapshotOff, "“Saved”")])
        let ringNodes = (try? await session.evaluate("document.querySelectorAll('[data-overterm-agent-ring]').length")) ?? "?"
        check(
            "with browser.showAgentActions off no ring is drawn, the click still listed",
            session.agentRingsDrawn == ringsOff && ringNodes == "0" && session.agentActions.rows.count == countOff + 2
                && session.agentActions.rows.last?.action.hasPrefix("click ") == true,
            "\(session.agentRingsDrawn - ringsOff) rings, \(ringNodes) nodes, \(session.agentActions.rows.count - countOff) rows")
        Settings.shared.set("browser.showAgentActions", nil)

        // A refusal: a host off the list, declined on its card.
        Settings.shared.set("browser.agentHosts", .list(["localhost"]))
        MCPApprovals.shared.inFront = { _ in false }
        AgentHostGate.shared.reset()
        let refusing = Task { @MainActor in await tool("browser_navigate", ["url": "https://refused.example/orders?token=abc"]) }
        _ = await eventually(10) { MCPApprovals.shared.pending.contains { $0.confirmation.title.contains("refused.example") } }
        if let card = MCPApprovals.shared.pending.first(where: { $0.confirmation.title.contains("refused.example") }) {
            MCPApprovals.shared.answer(card.id, typed: nil)
        } else {
            check("the other host is asked", false, "\(MCPApprovals.shared.pending.map(\.summary))")
        }
        let refused = await refusing.value
        let last = session.agentActions.rows.last
        check(
            "a declined navigation is a refused row, its address without its query's secret",
            refused.error && last?.outcome.words == "refused" && last?.action.hasPrefix("navigate https://refused.example/") == true
                && last?.action.contains("abc") == false,
            last.map(BrowserAgentActions.line) ?? "-")
        check("…and the button counts it", await eventually(3) { browser.agentButtonTitle.contains("⊘ 1") }, browser.agentButtonTitle)
    }
}
#endif
