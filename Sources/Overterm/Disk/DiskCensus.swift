import Combine
import Foundation

/// One census of the disk for the app (docs/design/disk/analysis.md, 7.1):
/// readers say which roots they want, keyed by owner as `ActivityMonitor`'s
/// wants are; a root wanted by two windows' Big Files and a Tab Info is
/// walked once and its tree shared. Nothing is read when nothing wants it.
/// Walks run one at a time on `DiskQueues.walk` — a GCD queue, never a
/// Swift `Task` — and their results hop to the main actor as values.
@MainActor
package final class DiskCensus: ObservableObject {
    package static let shared = DiskCensus()

    /// What a root is read as.
    package enum Kind: Equatable, Sendable {
        /// A checkout (or a folder inside one): bounded as a checkout,
        /// then classed against git (`DiskClassify`).
        case checkout(top: String, limits: DiskScanner.Limits = .checkout)
        /// A folder the person chose: a chosen folder's bounds, no classes.
        case folder(limits: DiskScanner.Limits = DiskScanner.Limits())

        package var limits: DiskScanner.Limits {
            switch self {
            case .checkout(_, let limits), .folder(let limits): limits
            }
        }
    }

    /// A root as last read.
    package struct Reading: @unchecked Sendable {
        package var root: String
        package var result: DiskScanResult
        package var classes: DiskClassify.Classes
        /// Classes laid over the tree; nil for a folder outside every checkout.
        package var report: DiskClassReport?
        package var at: Date
        /// Something changed under it since (`markStale`).
        package var stale = false

        package init(root: String, result: DiskScanResult, classes: DiskClassify.Classes, report: DiskClassReport?, at: Date, stale: Bool = false) {
            self.root = root
            self.result = result
            self.classes = classes
            self.report = report
            self.at = at
            self.stale = stale
        }

        /// A folder's class, inside a classed reading.
        package func diskClass(of path: String) -> DiskClass? { classes.byPath[path] }
    }

    /// The readings, by root path.
    @Published package private(set) var readings: [String: Reading] = [:]
    /// Roots being walked now: files and bytes seen so far.
    @Published package private(set) var progress: [String: DiskProgress] = [:]
    /// Paths sized together (`size`), by key.
    @Published package private(set) var sizes: [String: DiskTotal] = [:]

    private struct Want {
        weak var owner: AnyObject?
        var roots: [String: Kind]
    }
    private var wants: [ObjectIdentifier: Want] = [:]
    private var walking: [String: DiskCancel] = [:]
    private struct Waiter {
        /// A question's: given up after its seconds. Untimed: a reader's own
        /// scan, answered nil when its walk is stopped.
        var timed: Bool
        var answer: @MainActor (Reading?) -> Void
    }
    private var waiting: [String: [Waiter]] = [:]
    private var sizing: Set<String> = []
    private var sizedAt: [String: Date] = [:]

    /// Walks started — the tests' count.
    package private(set) var walks = 0
    /// A reading older than this is walked again when wanted.
    package var maxAge: TimeInterval = 60
    /// How a root is walked: the tests' own bounds and identities.
    package var walker:
        @Sendable (_ root: String, _ kind: Kind, _ isCancelled: @escaping @Sendable () -> Bool, _ progress: @escaping @Sendable (Int, Int64) -> Void)
            -> DiskScanResult? = DiskCensus.liveWalk
    /// How a checkout's folders are classed.
    package var git: DiskClassify.Git = .live
    /// The last reading's walk and classing, in seconds: what `diskPerf` says.
    package private(set) var lastTimes: (walk: TimeInterval, classify: TimeInterval) = (0, 0)
    /// Each walk calls this from where it runs, saying whether that is one
    /// of Disk's GCD queues — the tests' check that no walk holds a
    /// Swift-concurrency thread.
    package var walkStarted: (@Sendable (Bool) -> Void)?

    package init() {}

    private nonisolated static func liveWalk(
        _ root: String, _ kind: Kind, _ isCancelled: @escaping @Sendable () -> Bool, _ progress: @escaping @Sendable (Int, Int64) -> Void
    ) -> DiskScanResult? {
        DiskScanner.scan(root: root, home: AppEnvironment.diskHome.path, limits: kind.limits, isCancelled: isCancelled, progress: progress)
    }

    // MARK: Wants

    /// `owner` wants `root` read: walked now unless a fresh reading is kept
    /// or a walk of it is going. Wanting again adds the root.
    package func want(_ root: String, as kind: Kind, owner: AnyObject) {
        let root = Self.standard(root)
        let key = ObjectIdentifier(owner)
        var want = wants[key] ?? Want(owner: owner, roots: [:])
        want.roots[root] = kind
        wants[key] = want
        read(root, as: kind)
    }

    /// `owner` no longer wants `root` (nil: anything); a walk nobody else
    /// wants is stopped.
    package func unwant(_ owner: AnyObject, root: String? = nil) {
        let key = ObjectIdentifier(owner)
        if let root {
            wants[key]?.roots[Self.standard(root)] = nil
            if wants[key]?.roots.isEmpty ?? false { wants[key] = nil }
        } else {
            wants[key] = nil
        }
        stopUnwanted()
    }

    /// What `owner` wants now: the tests' check that a hidden page wants nothing.
    package func wanted(by owner: AnyObject) -> Set<String> {
        Set(wants[ObjectIdentifier(owner)]?.roots.keys.map { $0 } ?? [])
    }

    /// Whether anybody wants `root` now.
    package func isWanted(_ root: String) -> Bool {
        prune()
        return wants.values.contains { $0.roots[Self.standard(root)] != nil }
    }

    private func prune() { wants = wants.filter { $0.value.owner != nil } }

    private func stopUnwanted() {
        prune()
        for (root, cancel) in walking where !wants.values.contains(where: { $0.roots[root] != nil }) && !(waiting[root] ?? []).contains(where: \.timed) {
            cancel.cancel()
            walking[root] = nil
            progress[root] = nil
            answerWaiting(root, nil)
        }
    }

    // MARK: Reading

    /// A kept reading of `root`, fresh or not.
    package func reading(of root: String) -> Reading? { readings[Self.standard(root)] }

    /// The kept reading covering `path`: its own, or the nearest root above
    /// it that was read, with the folder inside.
    package func reading(covering path: String) -> (reading: Reading, folder: DiskFolder)? {
        let path = Self.standard(path)
        var best: Reading?
        for reading in readings.values where DiskPaths.isInside(path, reading.root) {
            if best.map({ reading.root.count > $0.root.count }) ?? true { best = reading }
        }
        guard let best, let folder = best.result.root.folder(at: path) ?? (path == best.root ? best.result.root : nil) else { return nil }
        return (best, folder)
    }

    /// Read `root` again now, whatever is kept.
    package func refresh(_ root: String, as kind: Kind) {
        let root = Self.standard(root)
        if var kept = readings[root] {
            kept.stale = true
            readings[root] = kept
        }
        read(root, as: kind)
    }

    /// Something changed under `path`: every reading holding it is stale,
    /// read again when next wanted (never by itself).
    package func markStale(_ path: String) {
        let path = Self.standard(path)
        for (root, reading) in readings where DiskPaths.isInside(path, root) || DiskPaths.isInside(root, path) {
            guard !reading.stale else { continue }
            var kept = reading
            kept.stale = true
            readings[root] = kept
        }
    }

    /// The reading of `root` for a question: the kept one if fresh, else a
    /// walk waited for at most `within` seconds — `done(nil)` then, and the
    /// question goes without it (design 6.3: it never waits for a walk).
    /// `within` nil: a reader's own read, waited for until it ends or is
    /// stopped; `fresh`: walked again whatever is kept (the person's Scan).
    package func await(
        _ root: String, as kind: Kind, within seconds: TimeInterval?, fresh: Bool = false, done: @escaping @MainActor (Reading?) -> Void
    ) {
        let root = Self.standard(root)
        if !fresh, let kept = readings[root], isFresh(kept) {
            done(kept)
            return
        }
        var answered = false
        let answer: @MainActor (Reading?) -> Void = { reading in
            guard !answered else { return }
            answered = true
            done(reading)
        }
        waiting[root, default: []].append(Waiter(timed: seconds != nil, answer: answer))
        if fresh, var kept = readings[root] {
            kept.stale = true
            readings[root] = kept
        }
        read(root, as: kind)
        guard let seconds else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in
            MainActor.assumeIsolated {
                answer(nil)
                guard let self else { return }
                self.waiting[root]?.removeAll { $0.timed }
                if self.waiting[root]?.isEmpty ?? false { self.waiting[root] = nil }
                self.stopUnwanted()
            }
        }
    }

    private func isFresh(_ reading: Reading) -> Bool { !reading.stale && Date().timeIntervalSince(reading.at) < maxAge }

    private func read(_ root: String, as kind: Kind) {
        if let kept = readings[root], isFresh(kept) {
            answerWaiting(root, kept)
            return
        }
        guard walking[root] == nil else { return }
        let cancel = DiskCancel()
        walking[root] = cancel
        progress[root] = DiskProgress(files: 0, bytes: 0)
        walks += 1
        let walker = walker
        let git = git
        let observe = walkStarted
        let census = self
        DiskQueues.walk.async { @Sendable in
            observe?(DiskQueues.onDiskQueue)
            guard !cancel.isCancelled else { return }
            let progress: @Sendable (Int, Int64) -> Void = { files, bytes in
                Task { @MainActor in
                    guard !cancel.isCancelled, census.walking[root] === cancel else { return }
                    census.progress[root] = DiskProgress(files: files, bytes: bytes)
                }
            }
            let began = Date()
            guard let result = walker(root, kind, { cancel.isCancelled }, progress) else {
                Task { @MainActor in census.finished(root, nil, cancel: cancel) }
                return
            }
            let walked = Date()
            var classes = DiskClassify.Classes()
            var report: DiskClassReport?
            if case .checkout(let top, _) = kind, !cancel.isCancelled {
                classes = DiskClassify.classify(result, checkout: top, git: git)
                let tracked = classes.tracked
                report = DiskClassReport(result, classes: classes.byPath, tracksInside: { tracked.contains($0) })
            }
            let reading = Reading(root: root, result: result, classes: classes, report: report, at: Date())
            let times = (walk: walked.timeIntervalSince(began), classify: Date().timeIntervalSince(walked))
            Task { @MainActor in
                census.lastTimes = times
                census.finished(root, reading, cancel: cancel)
            }
        }
    }

    private func finished(_ root: String, _ reading: Reading?, cancel: DiskCancel) {
        guard walking[root] === cancel else { return }
        walking[root] = nil
        progress[root] = nil
        if let reading, !cancel.isCancelled {
            for path in reading.classes.byPath.keys { reading.result.root.folder(at: path)?.diskClass = reading.classes.byPath[path] }
            readings[root] = reading
        }
        answerWaiting(root, cancel.isCancelled ? nil : reading)
    }

    private func answerWaiting(_ root: String, _ reading: Reading?) {
        guard let waiters = waiting.removeValue(forKey: root) else { return }
        for waiter in waiters { waiter.answer(reading) }
    }

    /// The tree changed in place (a Move to Trash): published again.
    package func changed(_ root: String) {
        let root = Self.standard(root)
        guard let reading = readings[root] else { return }
        readings[root] = reading
    }

    // MARK: Sizes

    /// `paths` sized together under `key` — a hard link once, no tree kept
    /// — when what is kept is older than `maxAge`; on Disk's measuring
    /// queue, bounded by `seconds`.
    package func size(_ paths: [String], key: String, seconds: TimeInterval = 60) {
        if let at = sizedAt[key], Date().timeIntervalSince(at) < maxAge { return }
        guard !sizing.contains(key) else { return }
        sizing.insert(key)
        let observe = walkStarted
        let census = self
        DiskQueues.measure.async { @Sendable in
            observe?(DiskQueues.onDiskQueue)
            let total = DiskWalk.total(paths, deadline: Date().addingTimeInterval(seconds)) ?? DiskTotal(bytes: 0, files: 0, partial: false)
            Task { @MainActor in
                census.sizing.remove(key)
                census.sizedAt[key] = Date()
                census.sizes[key] = total
            }
        }
    }

    /// The catalogue's sizes, shared by every window's Caches: a cache's
    /// paths measured once and kept for `cacheAge` (the merged ten
    /// minutes), by the row's id. Blocking — called on Disk's queues.
    private nonisolated static let sizedLock = NSLock()
    private nonisolated(unsafe) static var sizedCache: [String: (at: Date, paths: [String], total: DiskTotal?)] = [:]
    package nonisolated static let cacheAge: TimeInterval = 600

    /// `paths` sized together, a kept answer of the same paths reused while
    /// younger than `cacheAge` unless `fresh`; a cancelled walk is not kept.
    package nonisolated static func sized(
        _ paths: [String], key: String, seconds: TimeInterval, fresh: Bool = false, isCancelled: @escaping () -> Bool = { false }
    ) -> DiskTotal? {
        if !fresh, let kept = sizedLock.withLock({ sizedCache[key] }), kept.paths == paths, Date().timeIntervalSince(kept.at) < cacheAge { return kept.total }
        let total = DiskWalk.total(paths, deadline: Date().addingTimeInterval(seconds), isCancelled: isCancelled)
        if !isCancelled() { sizedLock.withLock { sizedCache[key] = (Date(), paths, total) } }
        return total
    }

    /// The tests' catalogue, measured again.
    package nonisolated static func forgetSizes() { sizedLock.withLock { sizedCache = [:] } }

    // MARK: Paths

    package nonisolated static func standard(_ path: String) -> String {
        let standard = (path as NSString).standardizingPath
        return standard.count > 1 && standard.hasSuffix("/") ? String(standard.dropLast()) : standard
    }

    /// The tests' census, empty.
    package func resetForTesting() {
        for cancel in walking.values { cancel.cancel() }
        walking = [:]
        wants = [:]
        readings = [:]
        progress = [:]
        sizes = [:]
        sizedAt = [:]
        waiting = [:]
        walks = 0
    }
}

/// A walk's progress: files and bytes seen so far.
package struct DiskProgress: Equatable, Sendable {
    package var files: Int
    package var bytes: Int64

    package init(files: Int, bytes: Int64) {
        self.files = files
        self.bytes = bytes
    }
}

/// Path containment, by components — never a walk up comparing with "/".
package enum DiskPaths {
    package static func isInside(_ path: String, _ folder: String) -> Bool {
        path == folder || path.hasPrefix(folder.hasSuffix("/") ? folder : folder + "/")
    }
}
