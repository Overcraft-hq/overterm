import Foundation

/// An agent running in a pane without Overterm's tools (MCP-U5): one
/// started by hand — `claude` typed into a plain tab — gets no bridge,
/// though everything it needs is in the pane's environment
/// (`OVERTERM_MCP_*`). The pane's header says so and offers the line that
/// starts it with them (`AgentLaunch`), to copy; the agent is never
/// restarted for you — that would end its session and type into the pane.
///
/// Which runs lack the bridge, from what the census reads of them:
/// - Claude Code: argv without `--mcp-config`.
/// - Codex: argv without its `mcp_servers.<serverName>` override.
/// - opencode, Gemini CLI: the bridge is an environment variable, which
///   the census doesn't read: said when the tab isn't one Overterm
///   started for that agent.
/// - pi: never — it has no MCP.
/// None when the bridge doesn't serve (`serving`), or the command
/// wasn't read. Pure.
package struct AgentBridgeHint: Equatable, Sendable {
    package let agent: Agent
    /// The run it is about: dismissed for that run only.
    package let identity: ActivityProcessID

    package init(agent: Agent, identity: ActivityProcessID) {
        self.agent = agent
        self.identity = identity
    }

    package var text: String { "\(agent.name) has no Overterm tools" }

    package var help: String {
        "\(agent.name) was started without Overterm's tools (browser, notes, Docker, Kubernetes…). Copy the line that starts it with them, quit \(agent.name) and run it here"
    }

    /// What the header says once the line is copied.
    package var copied: String { "Copied: quit \(agent.name), then paste the line here to start it with Overterm's tools" }

    /// The hint for `agent` running in a pane, if it lacks the bridge.
    /// `command`: its argv, masked, as the census read it ("" unread);
    /// `tabAgent`: the agent the tab was started for (`Tab.agent`);
    /// `serving`: the bridge serves (`BrowserBridge.isServing`).
    package static func of(
        _ agent: Agent, identity: ActivityProcessID, command: String, tabAgent: Agent?, serving: Bool
    ) -> AgentBridgeHint? {
        guard serving, lacksBridge(agent, command: command, tabAgent: tabAgent) else { return nil }
        return AgentBridgeHint(agent: agent, identity: identity)
    }

    package static func lacksBridge(_ agent: Agent, command: String, tabAgent: Agent?) -> Bool {
        switch agent {
        case .pi:
            return false
        case .claude:
            return !command.isEmpty && !words(command).contains { $0 == "--mcp-config" || $0.hasPrefix("--mcp-config=") }
        case .codex:
            return !command.isEmpty && !command.contains("mcp_servers.\(AgentLaunch.serverName).")
        case .opencode, .gemini:
            return tabAgent != agent
        }
    }

    private static func words(_ command: String) -> [Substring] {
        command.split(whereSeparator: { $0 == " " || $0 == "\t" })
    }
}
