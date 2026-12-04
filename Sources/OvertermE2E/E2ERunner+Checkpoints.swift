#if E2E
import AppKit
import Foundation

/// Per-turn checkpoints (ERA-N2), in the `diff` scenario's repository: an
/// agent's turn ending in the tab — its progress gone, through the pane's
/// own event path — checkpoints the checkout in the run's own support
/// folder, never in the repository; Since Checkpoint lists what changed
/// after it, untracked files too; Restore puts it back.
extension E2ERunner {
    func checkpointChecks(_ repo: URL) async {
        guard let tab = app.store.selected else { return check("a tab in the repository", false) }
        let diff = app.diff
        let key = ObjectIdentifier(tab.terminal)
        let before = tab.paneResumes[key]
        tab.paneResumes[key] = AgentResume(agent: .claude)
        defer { tab.paneResumes[key] = before }
        try? "kept\n".write(to: repo.appendingPathComponent("turn.txt"), atomically: true, encoding: .utf8)

        tab.terminal.onEvent?(.progress(active: true, failed: false))
        tab.terminal.onEvent?(.progress(active: false, failed: false))
        var list: [Checkpoint] = []
        check(
            "an agent's turn ending takes a checkpoint",
            await eventuallyAsync(10) {
                list = await Checkpoints.shared.list(at: repo)
                return list.count == 1
            }, "\(list)")
        check("of turn 1, by Claude", list.first?.title == "After turn 1" && list.first?.agent == Agent.claude.name, "\(list)")
        check(
            "kept in the run's support folder",
            Checkpoints.shared.base.path.hasPrefix(AppEnvironment.supportDirectory.path)
                && ((try? FileManager.default.contentsOfDirectory(atPath: Checkpoints.shared.base.path))?.count ?? 0) == 1)
        let refs = (try? await Git.run(["for-each-ref", "--format=%(refname)"], in: repo)) ?? ""
        check("nothing written in the repository's refs", !refs.contains("checkpoint"), refs)

        // The next turn breaks the file and leaves a new one.
        try? "broken\n".write(to: repo.appendingPathComponent("turn.txt"), atomically: true, encoding: .utf8)
        try? "junk\n".write(to: repo.appendingPathComponent("junk.txt"), atomically: true, encoding: .utf8)
        diff.choose(.checkpoint)
        check(
            "Since Checkpoint lists both, the untracked one too",
            await eventually { diff.shownScope == .checkpoint && diff.shownFiles.map(\.path) == ["junk.txt", "turn.txt"] }, "\(diff.shownFiles.map(\.path))")
        check("and says which checkpoint", diff.scopeNote?.hasPrefix("Since After turn 1 · \(Agent.claude.name) · ") == true, diff.scopeNote ?? "nil")
        check(
            "with the turn's diff", await eventually { diff.diffs["turn.txt"]?.lines.filter { $0.kind == .added }.map(\.text) == ["broken"] },
            "\(diff.diffs.keys.sorted())")

        let failed = await diff.restoreCheckpoint()
        let restored = (try? String(contentsOf: repo.appendingPathComponent("turn.txt"), encoding: .utf8)) == "kept\n"
        check("Restore puts the file back", failed == nil && restored, failed ?? "")
        check("and removes what came after", !FileManager.default.fileExists(atPath: repo.appendingPathComponent("junk.txt").path))
        let after = await Checkpoints.shared.list(at: repo)
        check("after keeping the checkout as it was first", after.first?.reason == .beforeRestore && after.count == 2, "\(after)")
        check("nothing since then", await eventually { diff.shownFiles.isEmpty }, "\(diff.shownFiles.map(\.path))")
        diff.choose(.uncommitted)
        try? FileManager.default.removeItem(at: repo.appendingPathComponent("turn.txt"))
    }
}
#endif
