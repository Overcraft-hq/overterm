import Foundation

/// How much disk a checkout takes, and where.
package struct DiskReport: Equatable {
    package let root: URL
    package let total: UInt64
    package let files: Int
    /// The largest top-level entries, biggest first.
    package let largest: [(name: String, bytes: UInt64)]
    /// Stopped at the file limit: the numbers are a lower bound.
    package let partial: Bool

    package init(root: URL, total: UInt64, files: Int, largest: [(name: String, bytes: UInt64)], partial: Bool) {
        self.root = root
        self.total = total
        self.files = files
        self.largest = largest
        self.partial = partial
    }

    package static func == (a: DiskReport, b: DiskReport) -> Bool {
        a.root == b.root && a.total == b.total && a.files == b.files && a.partial == b.partial
            && a.largest.map(\.name) == b.largest.map(\.name) && a.largest.map(\.bytes) == b.largest.map(\.bytes)
    }

    /// The report a scan of the checkout makes: its total and its root's
    /// largest direct entries.
    package init(_ result: DiskScanResult, root: URL, top: Int = 6) {
        self.init(
            root: root, total: UInt64(max(0, result.root.size)), files: result.root.fileCount,
            largest: result.top.sorted { $0.value > $1.value || ($0.value == $1.value && $0.key < $1.key) }.prefix(top).map { (name: $0.key, bytes: UInt64(max(0, $0.value))) },
            partial: result.partial)
    }
}

/// A cancellation flag a background measurement checks.
package final class Cancellation: @unchecked Sendable {
    package init() {}

    private let lock = NSLock()
    private var value = false
    package var isCancelled: Bool { lock.withLock { value } }
    package func cancel() { lock.withLock { value = true } }
}

/// A checkout's size by its top-level entries: the one walk (`DiskWalk`),
/// bounded as a checkout's is (design 7.2), a hard link counted once.
package enum DiskUsage {
    /// A generous cap: a big monorepo with node_modules is a few hundred
    /// thousand files. Beyond it the report says "at least".
    package static let fileLimit = 2_000_000

    /// Walks `root` (not following symlinks), summing allocated sizes per
    /// top-level entry. Blocking and possibly long; call off main.
    package static func measure(_ root: URL, top: Int = 6, cancellation: Cancellation? = nil) -> DiskReport? {
        let limits = DiskScanner.Limits(seconds: DiskScanner.Limits.checkout.seconds, entries: fileLimit, depth: 4_096)
        guard
            let result = DiskWalk.scan(
                root: root.standardizedFileURL.path, options: DiskWalk.Options(limits: limits, clones: false), isCancelled: { cancellation?.isCancelled == true })
        else { return nil }
        return DiskReport(result, root: root, top: top)
    }
}
