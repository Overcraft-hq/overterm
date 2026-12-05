import AppKit

/// MCP-U5: an agent started by hand in a pane gets none of Overterm's
/// tools. Its pane's header says so (`AgentBridgeHint`) with Copy for the
/// line Overterm would type to start it with them — the same as a new
/// agent tab's (`agentCommand`: Settings ▸ Agents' arguments, the bridge,
/// Terraform's guard). Overterm never restarts the agent itself: that
/// would end its session and type into the pane.
extension TerminalWindowController {
    /// The hint for `pane`, from the agent the census found in it (nil:
    /// none runs there).
    package func noteBridgeHint(_ agent: Agent?, identity: ActivityProcessID?, command: String, in pane: TerminalView, of tab: Tab) {
        var hint: AgentBridgeHint?
        if let agent, let identity {
            hint = AgentBridgeHint.of(
                agent, identity: identity, command: command, tabAgent: tab.agent,
                serving: BrowserBridge.shared.isServing)
        }
        blocks(of: pane).noteBridgeHint(hint)
    }

    /// The line that starts `agent` in `pane`'s folder with Overterm's tools.
    package func bridgeLine(for agent: Agent, in pane: TerminalView) -> String {
        let folder = URL(fileURLWithPath: pane.workingDirectory ?? NSHomeDirectory())
        return agentCommand(agent, in: folder).command
    }

    package func copyBridgeLine(_ hint: AgentBridgeHint, in pane: TerminalView) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(bridgeLine(for: hint.agent, in: pane), forType: .string)
        blocks(of: pane).say(hint.copied, done: true)
    }
}
