import AppKit
import Foundation

// MARK: New Task's Clone Dependencies (docs/design/disk/analysis.md, stage 6)

extension TerminalWindowController {
    /// The repository's dependency folders cloned into the new worktree
    /// (`TaskDependencyClone`), off the main thread, awaited before its tab
    /// opens: nothing installs over a half-made clone.
    package func cloneTaskDependencies(from repo: URL, into worktree: URL) async -> TaskDependencyClone.Report {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async { @Sendable in
                continuation.resume(returning: TaskDependencyClone.clone(from: repo, into: worktree))
            }
        }
    }

    /// What wasn't cloned, said over the window; nothing said when every
    /// folder was, or there was none.
    package func tellDependencyClone(_ report: TaskDependencyClone.Report, branch: String) {
        if let dependencyCloneRecorder { return dependencyCloneRecorder(report) }
        guard !report.refused.isEmpty, let window else { return }
        let alert = NSAlert()
        let count = report.refused.count
        alert.messageText = count == 1 ? "One dependency folder wasn't cloned into \(branch)" : "\(count) dependency folders weren't cloned into \(branch)"
        var lines = report.refused.map { "\($0.path): \($0.why)." }
        if !report.cloned.isEmpty { lines.append("Cloned: " + report.cloned.joined(separator: ", ") + ".") }
        alert.informativeText = lines.joined(separator: "\n")
        alert.addButton(withTitle: "OK")
        alert.beginSheetModal(for: window)
    }
}
