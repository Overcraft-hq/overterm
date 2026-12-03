import AppKit
import Combine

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
            text: brief, command: nil, folder: root.path, targets: agents.isEmpty ? store.tabs.filter { $0.askableAgent != nil && !terraformAsking($0) } : agents,
            subject: count == 1 ? "1 conflicted file" : "\(count) conflicted files", diff: false, showsBrief: true)
    }

    /// The editor's conflict bar (GIT-N5): which files git holds in
    /// conflict, Mark Resolved staging through `DiffModel`, and the bar
    /// redrawn as the Conflicts group changes.
    package func wireEditorConflicts(_ editor: EditorViewController) {
        editor.isConflicted = { [weak self] url in self?.conflictedFile(at: url) != nil }
        editor.onMarkConflictResolved = { [weak self] url in
            guard let self, let file = self.conflictedFile(at: url) else { return NSSound.beep() }
            Task { @MainActor in await self.diff.markResolved(file) }
        }
        diff.$conflicts.dropFirst().receive(on: DispatchQueue.main)
            .sink { [weak editor] _ in editor?.updateConflictBar() }
            .store(in: &cancellables)
    }

    /// The conflicted file at `url`, as status lists it.
    package func conflictedFile(at url: URL) -> ChangedFile? {
        guard let root = diff.root else { return nil }
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path
        let path = url.standardizedFileURL.resolvingSymlinksInPath().path
        guard path.hasPrefix(base + "/") else { return nil }
        let relative = String(path.dropFirst(base.count + 1))
        return diff.files.first { $0.kind == .conflicted && $0.path == relative }
    }
}
