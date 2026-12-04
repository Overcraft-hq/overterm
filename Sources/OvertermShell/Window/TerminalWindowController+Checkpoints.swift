import AppKit

/// Per-turn checkpoints (ERA-N2): one taken when an agent's turn ends in a
/// tab, and before Overterm types into an agent's tab — Ask Agent, Ask Why,
/// Send to Agent, an Inbox reply. Never waited for: the typing goes on, and
/// a checkpoint of an unchanged tree is none (`Checkpoints`).
extension TerminalWindowController {
    /// A pane's event, after the tab's activity took it: a turn's end in a
    /// tab with an agent is checkpointed.
    func checkpointIfTurnEnded(_ event: TerminalEvent, in tab: Tab, pane: TerminalView?, wasWorking: Bool) {
        guard Checkpoint.endsTurn(event, wasWorking: wasWorking, isWorking: tab.activity.isWorking), let agent = tab.askableAgent?.agent else { return }
        takeCheckpoint(in: tab, pane: pane, reason: .turnEnded, agent: agent)
    }

    /// Before Overterm types into `tab`'s agent.
    func checkpointBeforePrompt(in tab: Tab, pane: TerminalView?) {
        takeCheckpoint(in: tab, pane: pane, reason: .beforePrompt, agent: tab.askableAgent?.agent)
    }

    private func takeCheckpoint(in tab: Tab, pane: TerminalView?, reason: Checkpoint.Reason, agent: Agent?) {
        guard Settings.shared.checkpoints, let folder = Self.checkpointFolder(of: tab, pane: pane) else { return }
        Task { await Checkpoints.shared.take(at: folder, reason: reason, agent: agent?.name) }
    }

    /// Where the agent works: the folder it moved into, else the pane's.
    static func checkpointFolder(of tab: Tab, pane: TerminalView?) -> URL? {
        (tab.agentDirectory ?? pane?.workingDirectory ?? tab.workingDirectory).map { URL(fileURLWithPath: $0, isDirectory: true) }
    }
}
