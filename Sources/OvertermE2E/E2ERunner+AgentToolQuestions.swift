#if E2E
import AppKit
import Combine

/// The browser's and the simulator's acting tools ask first (`AgentToolGate`).
/// Every scenario's own agent calls are answered by `E2EToolQuestions`, as
/// a person would on the card — Allow for This Session, through
/// `MCPApprovals.answer`, the Inbox card's own path —; the `browser`
/// scenario's checks pause it and answer each question themselves.
@MainActor
package enum E2EToolQuestions {
    /// While true, tool questions wait for a check to answer them.
    package static var paused = false
    private static var watching: AnyCancellable?

    /// Whether a request is an agent tool's question.
    package static func isToolQuestion(_ request: MCPApprovals.Request) -> Bool {
        request.confirmation.choices.contains(AgentToolGate.allowSession)
    }

    /// Starts answering, for the run.
    package static func start() {
        guard watching == nil else { return }
        watching = MCPApprovals.shared.$pending.sink { _ in
            // `@Published` emits before the change: answer once it is in.
            Task { @MainActor in answerWaiting() }
        }
    }

    private static func answerWaiting() {
        guard !paused else { return }
        for request in MCPApprovals.shared.pending where isToolQuestion(request) {
            MCPApprovals.shared.answer(request.id, typed: AgentToolGate.allowSession)
        }
    }
}

extension E2ERunner {
    /// A question for `browser_click`, naming the tab; a second click while
    /// it is open waits on it rather than stacking a sheet; Deny refuses
    /// both; Allow for This Session lets two clicks through with one
    /// question; Always Allow is written to the setting, kept in its
    /// history, read again from the file and shown in Settings ▸ Agents.
    package func agentToolQuestionChecks(tab: Tab, workspace: BrowserWorkspace, session: BrowserSession) async {
        let pane = tab.terminal.processTag
        let gate = AgentToolGate.shared
        let key = AgentToolGate.settingKey
        E2EToolQuestions.paused = true
        MCPApprovals.shared.inFront = { _ in false }
        gate.reset()
        Settings.shared.set(key, nil)
        defer {
            Settings.shared.set(key, nil)
            gate.reset()
            MCPApprovals.shared.inFront = nil
            E2EToolQuestions.paused = false
        }
        func call(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, error: Bool) {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { workspace }, pane: pane)
            let result = answer?["result"] as? [String: Any]
            return ((result?["content"] as? [[String: Any]])?.first?["text"] as? String ?? "", result?["isError"] as? Bool ?? (answer?["error"] != nil))
        }
        func started(_ name: String, _ arguments: [String: Any]) -> Task<(text: String, error: Bool), Never> {
            Task { @MainActor in await call(name, arguments) }
        }
        func questions() -> [MCPApprovals.Request] { MCPApprovals.shared.pending.filter(E2EToolQuestions.isToolQuestion) }
        func question(_ title: String) async -> MCPApprovals.Request? {
            _ = await eventually(10) { questions().contains { $0.confirmation.title == title } }
            return questions().first { $0.confirmation.title == title }
        }
        let snapshot = await call("browser_snapshot")
        check("browser_snapshot reads, asking nothing", !snapshot.error && questions().isEmpty, snapshot.text.prefix(200).description)
        let ref =
            snapshot.text.components(separatedBy: "\n").first { $0.contains("“Click me”") }?.components(separatedBy: "[").dropFirst().first?
            .components(separatedBy: "]").first ?? ""
        let clickTitle = "Let the agent click on the page?"

        // Asked, naming the tab; a second click waits on the same question.
        let first = started("browser_click", ["ref": ref])
        guard let asked = await question(clickTitle) else { return check("browser_click is asked", false, "\(MCPApprovals.shared.pending.map(\.summary))") }
        check("browser_click is asked", true)
        check("…naming the tab and agent", asked.confirmation.asker?.contains("Asked through MCP") == true, asked.confirmation.asker ?? "-")
        check(
            "…offering Allow, Allow for This Session, Always Allow and Deny",
            asked.confirmation.button == AgentToolGate.allowOnce && asked.confirmation.choices == [AgentToolGate.allowSession, AgentToolGate.alwaysAllow]
                && asked.confirmation.cancel == AgentToolGate.deny)
        let second = started("browser_click", ["ref": ref])
        await pause(0.5)
        check("a second click while it is open stacks no second question", questions().count == 1, "\(questions().count)")
        MCPApprovals.shared.answer(asked.id, typed: nil)
        let denied = await first.value
        let deniedToo = await second.value
        check("Deny refuses it, the agent told plainly", denied.error && denied.text.contains("declined browser_click"), denied.text)
        check("…and the click that waited on it", deniedToo.error && deniedToo.text.contains("declined browser_click"), deniedToo.text)
        check("…nothing remembered", gate.sessionGrants[pane] == nil && questions().isEmpty)
        let deniedRow = session.agentActions.rows.last
        check("the page's Agent tab says it was denied", deniedRow?.permission == "denied", deniedRow.map(BrowserAgentActions.line) ?? "-")

        // Allow for This Session: two clicks, one question.
        let before = gate.questionsAsked
        let third = started("browser_click", ["ref": ref])
        if let again = await question(clickTitle) {
            MCPApprovals.shared.answer(again.id, typed: AgentToolGate.allowSession)
        } else {
            check("asked again after Deny", false)
        }
        let allowed = await third.value
        let fourth = await call("browser_click", ["ref": ref])
        check(
            "Allow for This Session lets two clicks through with one question",
            !allowed.error && !fourth.error && gate.questionsAsked == before + 1 && questions().isEmpty, "\(allowed.text.prefix(120)) / \(fourth.text.prefix(120))")
        let rows = session.agentActions.rows.suffix(2).map(\.permission)
        check("…the Agent tab says how", rows == ["allowed for this session", "allowed for this session earlier"], "\(rows)")

        // Always Allow: kept in the setting, its history, the file, Settings ▸ Agents.
        let hover = started("browser_hover", ["ref": ref])
        if let hoverQuestion = await question("Let the agent hover over the page?") {
            MCPApprovals.shared.answer(hoverQuestion.id, typed: AgentToolGate.alwaysAllow)
        } else {
            check("browser_hover is asked", false)
        }
        let hovered = await hover.value
        check("Always Allow lets it run", !hovered.error, hovered.text.prefix(200).description)
        check("…and is written to \(key)", Settings.shared.agentAlwaysAllowedTools == ["browser_hover"], "\(Settings.shared.agentAlwaysAllowedTools)")
        let event = Settings.shared.history.read().events.first { $0.key == key }
        check("…recorded in the security settings' history", event?.via == SettingsWriter.toolQuestion.name, "\(String(describing: event))")
        let reread = Settings(url: Settings.shared.url, watch: false)
        check("…survives: read again from the file", reread.agentAlwaysAllowedTools == ["browser_hover"], "\(reread.agentAlwaysAllowedTools)")
        let spec = SettingsSchema.byKey[key]
        check(
            "…shown in Settings ▸ Agents as a list, held when edited outside",
            spec?.section == .agents && spec?.heldWhenEditedOutside == true && SettingsSchema.specs(in: .agents).contains { $0.key == key })
        gate.reset()
        let asksBefore = gate.questionsAsked
        let hoverAgain = await call("browser_hover", ["ref": ref])
        check("…and a later hover asks nothing", !hoverAgain.error && gate.questionsAsked == asksBefore && questions().isEmpty, hoverAgain.text.prefix(120).description)
        check("…its row says always allowed", session.agentActions.rows.last?.permission == "always allowed in Settings")
        // The page as the scenario's own checks expect it: its button not clicked yet.
        _ = try? await session.evaluate("document.getElementById('b').textContent = 'Click me'; 1")
    }
}
#endif
