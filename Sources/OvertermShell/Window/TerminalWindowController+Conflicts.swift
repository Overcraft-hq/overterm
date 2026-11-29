import AppKit

/// Overgit's Conflicts group (GIT-U5): a conflicted file opened in the
/// editor at its first conflict, and the conflicts handed to the
/// checkout's agent — typed in, never sent, and never into a tab at a
/// Terraform ask (`type(_:intoAgent:)`).
extension TerminalWindowController {
    /// The editor at the first conflict marker; a file with none left (or
    /// deleted on one side) in the changes pane instead.
    package func openConflict(_ file: ChangedFile) {
        guard let root = diff.root else { return NSSound.beep() }
        let url = root.appendingPathComponent(file.path)
        guard FileManager.default.fileExists(atPath: url.path) else { return showChangedFile(file) }
        if let recorder = conflictOpenRecorder { return recorder(file.path, diff.firstConflictLine(of: file.path)) }
        openInEditor(url, line: diff.firstConflictLine(of: file.path))
    }

    /// Who the group's button names: the checkout's one agent tab.
    package func conflictAgentName() -> String? {
        guard let root = diff.root else { return nil }
        let agents = checkoutAgents(in: root)
        guard agents.count == 1 else { return nil }
        return agents.first?.agent?.name
    }

    /// The brief: one agent tab in the checkout gets it typed in; else Ask
    /// Agent's sheet, to pick one or start one there.
    package func askToResolveConflicts() {
        guard let root = diff.root, let conflicts = diff.conflicts, !conflicts.unresolved.isEmpty else { return NSSound.beep() }
        let brief = ConflictBrief.text(conflicts, branch: diff.branch)
        let agents = checkoutAgents(in: root)
        if let recorder = reviewNotesRecorder { return recorder(brief, agents) }
        if agents.count == 1, let agent = agents.first {
            type(AgentText(scrubbing: brief), intoAgent: agent)
            return
        }
        let count = conflicts.unresolved.count
        presentAskAgent(
            text: brief, command: nil, folder: root.path, targets: agents.isEmpty ? store.tabs.filter { $0.agent != nil && !terraformAsking($0) } : agents,
            subject: count == 1 ? "1 conflicted file" : "\(count) conflicted files", diff: false, showsBrief: true)
    }
}
