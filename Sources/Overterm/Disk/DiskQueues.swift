import Foundation

/// The queue Disk's walks and moves run on: GCD threads, never a
/// Swift-concurrency thread a walk would hold for minutes (CLAUDE.md:
/// the cooperative pool starves). Its blocks are spelled `@Sendable`.
package enum DiskQueues {
    private static let key = DispatchSpecificKey<String>()
    /// A scan, a catalogue, a move: one at a time.
    package static let walk: DispatchQueue = {
        let queue = DispatchQueue(label: "overterm.disk.walk", qos: .utility)
        queue.setSpecific(key: key, value: "walk")
        return queue
    }()
    /// The caches' sizes, four at a time (`DiskPageModel.measureWidth`).
    package static let measure: DispatchQueue = {
        let queue = DispatchQueue(label: "overterm.disk.measure", qos: .utility, attributes: .concurrent)
        queue.setSpecific(key: key, value: "measure")
        return queue
    }()

    /// What Grew's checkpoints read and written, one at a time — never
    /// behind a walk on `walk`.
    package static let history: DispatchQueue = {
        let queue = DispatchQueue(label: "overterm.disk.history", qos: .utility)
        queue.setSpecific(key: key, value: "history")
        return queue
    }()

    /// A permanent delete (`DiskDelete`), one at a time — minutes for a
    /// big build folder, never behind a walk on `walk` nor holding one up.
    package static let remove: DispatchQueue = {
        let queue = DispatchQueue(label: "overterm.disk.remove", qos: .utility)
        queue.setSpecific(key: key, value: "remove")
        return queue
    }()

    /// The code runs on one of Disk's queues.
    package static var onDiskQueue: Bool { DispatchQueue.getSpecific(key: key) != nil }
}

/// A walk's stop flag, read from its threads.
package final class DiskCancel: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false

    package init() {}

    package var isCancelled: Bool { lock.withLock { cancelled } }

    package func cancel() { lock.withLock { cancelled = true } }
}
