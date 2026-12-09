import AppKit

/// What a removal's question says it gives back (design 6.3): Remove
/// Worktree…, Clean Up Merged, Finish Task and Archive Task gain "Frees
/// about 3.9 GB; 3.2 GB of it build output." from the census — its kept
/// reading when fresh, else a walk waited for at most `wait` seconds,
/// then left out. The question never waits longer than that.
extension TerminalWindowController {
    package nonisolated static let freesWait: TimeInterval = 2

    /// The line for `checkouts` removed together; nil when not every one
    /// was read in time.
    package func diskFreesLine(_ checkouts: [URL], wait: TimeInterval = freesWait, done: @escaping @MainActor (String?) -> Void) {
        let paths = checkouts.map { DiskCensus.standard($0.path) }.filter { FileManager.default.fileExists(atPath: $0) }
        guard !paths.isEmpty else { return done(nil) }
        var reports: [String: DiskClassReport] = [:]
        var answered = 0
        for path in paths {
            DiskCensus.shared.await(path, as: .checkout(top: path), within: wait) { reading in
                answered += 1
                if let report = reading?.report { reports[path] = report }
                guard answered == paths.count else { return }
                done(reports.count == paths.count ? DiskClassReport.removalLine(paths.compactMap { reports[$0] }) : nil)
            }
        }
    }
}
