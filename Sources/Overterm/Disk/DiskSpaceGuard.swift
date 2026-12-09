import Combine
import Foundation
import notify

/// The low-disk guard: the home's volume's free space, one statfs a
/// minute while a window is on screen and on macOS's low-disk notice — never a walk —, said by the rail's
/// Activity button and the Disk section when it is under
/// `activity.lowDiskGB`. It deletes nothing: pressed, it opens Activity ▸
/// Disk with what could go. An isolated run reads only `override`.
@MainActor
package final class DiskSpaceGuard: ObservableObject {
    package static let shared = DiskSpaceGuard()

    @Published package private(set) var space: DiskSpace?
    /// A scenario's free space; an isolated run reads nothing else.
    package var override: DiskSpace? {
        didSet { if AppEnvironment.isIsolated { space = override } }
    }
    private var timer: Timer?
    private var reading = false
    package static let period: TimeInterval = 60

    package init() {}

    /// Under the threshold now.
    package var level: DiskLevel {
        guard let space, Settings.shared.activityEnabled else { return .ok }
        return DiskLevel.of(free: space.free, thresholdGB: Settings.shared.activityLowDiskGB)
    }

    /// Windows on screen, by owner: the guard reads only while one is
    /// (design 6.9) — every minute, and on the system's low-disk notice.
    private var visibleWindows: Set<ObjectIdentifier> = []
    private var lowDiskToken: Int32?

    /// The guard's reading started: kept for callers from before the
    /// visibility rule; a window says it shows through `window(_:visible:)`.
    package func start() { listenForLowDisk() }

    /// Whether `window` is on screen now: the minute's read runs while any
    /// is, and stops with the last.
    package func window(_ window: AnyObject, visible: Bool) {
        let key = ObjectIdentifier(window)
        let before = !visibleWindows.isEmpty
        if visible { visibleWindows.insert(key) } else { visibleWindows.remove(key) }
        let now = !visibleWindows.isEmpty
        guard now != before else { return }
        if now {
            read()
            let timer = Timer(timeInterval: Self.period, repeats: true) { _ in
                Task { @MainActor in DiskSpaceGuard.shared.read() }
            }
            timer.tolerance = 10
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        } else {
            timer?.invalidate()
            timer = nil
        }
    }

    /// Reads on a timer now — the tests' check that a hidden app reads nothing.
    package var isTicking: Bool { timer != nil }

    /// macOS's own low-disk notice (`com.apple.system.lowdiskspace`): a
    /// read when it comes, visible or not. Registered once.
    private func listenForLowDisk() {
        guard lowDiskToken == nil, !AppEnvironment.isIsolated else { return }
        lowDiskToken = Self.registerLowDisk()
    }

    /// The handler is built here, outside the main actor: the system calls
    /// it on its own queue (CLAUDE.md, Apple completion handlers).
    private nonisolated static func registerLowDisk() -> Int32? {
        var token: Int32 = 0
        let handler: @Sendable (Int32) -> Void = { _ in
            Task { @MainActor in DiskSpaceGuard.shared.read() }
        }
        let status = notify_register_dispatch("com.apple.system.lowdiskspace", &token, DispatchQueue.global(qos: .utility), handler)
        return status == NOTIFY_STATUS_OK ? token : nil
    }

    /// One read now, off the main thread.
    package func read() {
        if AppEnvironment.isIsolated {
            space = override
            return
        }
        guard Settings.shared.activityEnabled, !reading else { return }
        reading = true
        let home = AppEnvironment.diskHome
        DiskQueues.measure.async { @Sendable in
            let read = DiskSpace.read(at: home)
            Task { @MainActor in
                let guarded = DiskSpaceGuard.shared
                guarded.reading = false
                if guarded.space != read { guarded.space = read }
            }
        }
    }

    /// What the rail's Activity button says beside its name while low.
    package var warning: String? {
        guard let space else { return nil }
        switch level {
        case .ok: return nil
        case .low, .critical: return "Low disk: \(DiskBytes.text(space.free)) available — Activity ▸ Disk shows what could go"
        }
    }
}
