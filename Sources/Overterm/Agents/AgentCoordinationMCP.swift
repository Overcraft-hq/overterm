import Foundation

/// The bridge's coordination tools (ERA-N8), behind `agents.coordination`
/// — held when edited outside the page: an agent says what it is doing
/// (`set_status`, one line on its card in the Agents overview and in its
/// tab's tooltip) and asks the person a question with choices
/// (`ask_user`, the Inbox's card or the pane's sheet, as an MCP write is
/// asked — `MCPApprovals`; the choice pressed goes back). The other
/// worktrees' state is git's tool, `git_worktrees` (`GitMCP`).
///
/// **Where.** Every call is its pane's (`MCPAsker.pane`, the bridge's path
/// that only the pane's token opens): a line is set on that pane's tab, a
/// question asked for that pane, named by its tab and agent. A pane no
/// window has gets nothing.
///
/// **Whose words.** What an agent sends is shown as its own — one line,
/// every character visible, credentials masked (`AgentStatusLine`,
/// `AgentQuestion`) — under a label that says so; never as Overterm's,
/// and nothing it says runs or presses anything.
@MainActor
package enum AgentCoordinationMCP {
    package static let names = ["set_status", "ask_user"]

    package static func handles(_ name: String) -> Bool { names.contains(name) }

    package static let instructions =
        "Coordination with the person (Overterm): set_status sets one short line about what you are doing now, shown on your tab's card and tooltip as your words — set it when your task changes, clear it with an empty text. ask_user asks the person a question with 2 to 4 short choices and waits (up to 10 minutes) for the one they press; use it only for a decision you can't make yourself, never for a write another tool already asks about."

    package static let tools: [[String: Any]] = [
        [
            "name": "set_status",
            "description":
                "Sets your tab's one-line status (at most 140 characters), shown to the person as your words on your card in the Agents overview and in your tab's tooltip. An empty text clears it.",
            "inputSchema": [
                "type": "object", "properties": ["text": ["type": "string", "description": "What you are doing now, in a few words."]],
                "required": ["text"],
            ] as [String: Any],
        ],
        [
            "name": "ask_user",
            "description":
                "Asks the person a question and waits for their answer: an Inbox card (or a sheet on your tab when they are looking at it) with a button for each choice and Not Now. Returns the choice pressed. One question at a time per pane.",
            "inputSchema": [
                "type": "object",
                "properties": [
                    "question": ["type": "string", "description": "The question, with what the person needs to decide it (at most 1,000 characters)."],
                    "choices": [
                        "type": "array", "items": ["type": "string"], "minItems": 2, "maxItems": 4,
                        "description": "2 to 4 short answers (at most 60 characters each), each a button.",
                    ] as [String: Any],
                ],
                "required": ["question", "choices"],
            ] as [String: Any],
        ],
    ]

    /// Sets the provider, after git's (`OvertermFeatures.install`).
    package nonisolated static func install() {
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { handles($0) }, enabled: { $0.agentCoordination },
                unavailable: "Status lines and questions to the person are off — Settings ▸ Agents.",
                tools: { tools }, instructions: { _ in instructions },
                call: { name, arguments, context in try await call(name, arguments, pane: context.pane) },
                said: { AgentText.scrub($0.localizedDescription) }))
    }

    /// The tab a pane is in — the windows answer; a test's stand-in.
    package static var tabOfPane: (String) -> Tab? = { MCPAsker.tab(ofPane: $0) }
    /// How a question is asked: `MCPApprovals`, a test's stand-in.
    package static var ask: (AgentQuestion, String) async -> MCPApprovals.Outcome = { question, pane in
        await MCPApprovals.shared.ask(question: question, pane: pane)
    }
    /// Whether a pane has a question waiting already.
    package static var asking: (String) -> Bool = { MCPApprovals.shared.asksQuestion(pane: $0) }
    /// Panes whose question is on its way to `MCPApprovals`: held from the
    /// check to the answer, so two calls at once can't both ask.
    private static var reserved: Set<String> = []

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard names.contains(name) else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name).") }
        guard let pane, let tab = tabOfPane(pane) else {
            return BrowserMCP.errorResult("These tools answer for the Overterm pane you run in, and this call came from a pane no window has.")
        }
        switch name {
        case "set_status":
            guard let raw = arguments["text"] as? String else { throw BrowserMCP.ToolError(message: "set_status needs “text” (empty clears).") }
            guard let text = AgentStatusLine.cleaned(raw) else {
                tab.agentStatus = nil
                return BrowserMCP.textResult("Status cleared.")
            }
            tab.agentStatus = AgentStatusLine(text: text, pane: pane)
            return BrowserMCP.textResult("Status set: “\(text)”.")
        default:
            let question: AgentQuestion
            switch AgentQuestion.parse(arguments) {
            case .success(let parsed): question = parsed
            case .failure(let error): throw BrowserMCP.ToolError(message: error.message)
            }
            guard !asking(pane), reserved.insert(pane).inserted else { return BrowserMCP.errorResult(AgentQuestion.alreadyAsking) }
            defer { reserved.remove(pane) }
            switch await ask(question, pane) {
            case .allowed(let choice) where question.choices.contains(choice): return BrowserMCP.textResult(AgentQuestion.answered(choice))
            case .allowed, .declined: return BrowserMCP.textResult(AgentQuestion.dismissed)
            case .timedOut: return BrowserMCP.errorResult(AgentQuestion.timedOut(MCPApprovals.timeoutWords))
            case .closed: return BrowserMCP.errorResult(MCPApprovals.closedMessage)
            }
        }
    }
}
