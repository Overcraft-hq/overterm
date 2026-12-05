#if E2E
import AppKit

/// ERA-N8 in the real app, through the bridge's own dispatch from a pane:
/// `set_status` on the tab's tooltip and its Agents card as the agent's
/// words; `ask_user` held as an MCP request — the Inbox's card with the
/// choices, the tab marked, the choice pressed going back — and as the
/// pane's sheet when its window is in front; `git_worktrees` (in the
/// pull request scenario) with the files' names only when allowed.
extension E2ERunner {
    private func coordinationCall(_ name: String, _ arguments: [String: Any], pane: String) async -> (text: String, isError: Bool) {
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
        let answer = await BrowserMCP.handle(message, browser: { nil }, pane: pane)
        let result = answer?["result"] as? [String: Any]
        let text = ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        return (text, answer?["error"] != nil || result?["isError"] as? Bool == true)
    }

    private func coordinationListed() async -> [String] {
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
        return ((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
    }

    func agentCoordinationChecks(tab: Tab) async {
        let pane = tab.terminal.processTag
        let approvals = MCPApprovals.shared
        check("agents are offered set_status and ask_user", AgentCoordinationMCP.names.allSatisfy((await coordinationListed()).contains))

        // The status line: the tab's tooltip and its card, as the agent's words.
        let set = await coordinationCall("set_status", ["text": "Running\nthe tests"], pane: pane)
        check("set_status sets the pane's tab's line", !set.isError && tab.agentStatus?.text == "Running the tests", set.text)
        check("the tab's tooltip says it as the agent's", TabItemView.tooltip(tab).contains("Its agent says: “Running the tests”"), TabItemView.tooltip(tab))
        await app.refreshAgentOverview()
        check("its Agents card carries it", app.overview.cards.first { $0.id == tab.id }?.status?.text == "Running the tests")
        _ = await coordinationCall("set_status", ["text": ""], pane: pane)
        check("an empty text clears it", tab.agentStatus == nil)

        // A question: the Inbox's card with the choices, the tab marked.
        approvals.inFront = { _ in false }
        defer { approvals.inFront = nil }
        let arguments: [String: Any] = ["question": "Keep the old API?", "choices": ["Keep it", "Drop it"]]
        let asking = Task { @MainActor in await self.coordinationCall("ask_user", arguments, pane: pane) }
        check("ask_user waits as a request", await eventually(5) { approvals.pending.contains { $0.question != nil } })
        check("its tab is marked waiting", await eventually(3) { tab.activity.mark == .waiting && tab.activity.fromMCP }, "\(tab.activity)")
        let again = await coordinationCall("ask_user", arguments, pane: pane)
        check("one question at a time a pane", again.isError && again.text == AgentQuestion.alreadyAsking, again.text)
        if app.inboxItem?.isCollapsed != false { app.toggleInbox(nil) }
        check(
            "the Inbox's card has the agent's question and its choices",
            await eventually(3) {
                let entry = self.app.inbox.entries.first { $0.id == tab.id }
                return entry?.approval?.question?.choices == ["Keep it", "Drop it"] && entry?.approval?.confirmation.detail == "Keep the old API?"
                    && entry?.approval?.confirmation.asker?.contains("Asked through MCP by") == true
            }, "\(app.inbox.entries.map(\.headline))")
        if let card = approvals.pending.first(where: { $0.question != nil }) { approvals.answer(card.id, typed: "Drop it") }
        let answered = await asking.value
        check("the choice pressed goes back to the agent", !answered.isError && answered.text == AgentQuestion.answered("Drop it"), answered.text)
        check("answered, its mark goes", await eventually(3) { !tab.activity.fromMCP })
        if app.inboxItem?.isCollapsed == false { app.toggleInbox(nil) }

        // In front: the pane's sheet, a button a choice.
        approvals.inFront = { _ in true }
        let sheetAsk = Task { @MainActor in await self.coordinationCall("ask_user", arguments, pane: pane) }
        check("in front, the question is the pane's sheet", await eventually(5) { self.window.attachedSheet != nil })
        check(
            "the sheet says the words are the agent's", sheetTexts().contains { $0.contains(AgentQuestion.wordsNote) && $0.contains("Keep the old API?") },
            "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: NSApplication.ModalResponse(rawValue: 1001)) }
        let onSheet = await sheetAsk.value
        check("the sheet's second button is the second choice", onSheet.text == AgentQuestion.answered("Drop it"), onSheet.text)

        Settings.shared.set("agents.coordination", .bool(false))
        let off = await coordinationListed()
        check("switched off, the tools go", AgentCoordinationMCP.names.allSatisfy { !off.contains($0) })
        check("and a call is refused", (await coordinationCall("set_status", ["text": "x"], pane: pane)).isError)
        Settings.shared.set("agents.coordination", nil)
    }

    func gitWorktreesChecks(pane: String) async {
        let hidden = await coordinationCall("git_worktrees", [:], pane: pane)
        check(
            "git_worktrees lists the repository's worktrees, the pane's marked",
            !hidden.isError && hidden.text.contains("[feat/pr] (yours)") && hidden.text.contains("[done]") && hidden.text.contains("(main worktree)"),
            hidden.text)
        check("without the setting, no file's name", hidden.text.contains("aren't shared") && !hidden.text.contains("Files changed"), hidden.text)
        Settings.shared.set("agents.worktreeFileNames", .bool(true))
        let named = await coordinationCall("git_worktrees", [:], pane: pane)
        check("with it, the changed files' names", named.text.contains("Files changed"), named.text)
        Settings.shared.set("agents.worktreeFileNames", nil)
    }
}
#endif
