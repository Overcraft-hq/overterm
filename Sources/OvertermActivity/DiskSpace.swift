import Combine
import Foundation

/// The room on the volume the home is on: `free` is what is available
/// for important use — macOS's own figure, purgeable space counted in —,
/// said "available", never "free" (design 3.3); `plain` the volume's
/// figure without what macOS could purge, which `df` says.
package struct DiskSpace: Equatable, Sendable {
    package var free: Int64
    package var total: Int64
    package var plain: Int64?

    package init(free: Int64, total: Int64, plain: Int64? = nil) {
        self.free = free
        self.total = total
        self.plain = plain
    }

    /// About this much of what is available is purgeable — only said
    /// past 1 GB: the two figures move by hundreds of MB on their own.
    package var purgeable: Int64? {
        guard let plain, free - plain > 1_000_000_000 else { return nil }
        return free - plain
    }

    /// The volume holding `url`, read once; nil when it doesn't answer.
    package static func read(at url: URL) -> DiskSpace? {
        let keys: Set<URLResourceKey> = [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey, .volumeTotalCapacityKey]
        guard let values = try? url.resourceValues(forKeys: keys), let total = values.volumeTotalCapacity else { return nil }
        let plain = values.volumeAvailableCapacity.map(Int64.init)
        let free = values.volumeAvailableCapacityForImportantUsage ?? plain
        guard let free else { return nil }
        return DiskSpace(free: free, total: Int64(total), plain: plain)
    }

    /// "42.1 GB available of 494.4 GB, about 3 GB of it purgeable".
    package var said: String {
        "\(DiskBytes.text(free)) available of \(DiskBytes.text(total))" + (purgeable.map { ", about \(DiskBytes.text($0)) of it purgeable" } ?? "")
    }

    /// The share used, 0…1.
    package var used: Double { total > 0 ? min(1, max(0, Double(total - free) / Double(total))) : 0 }
}

/// How low the free space is against `activity.lowDiskGB` (Signalbox's
/// guard): low under it, critical under half of it. Pure.
package enum DiskLevel: String, Equatable, Sendable {
    case ok, low, critical

    package static func of(free: Int64, thresholdGB: Double) -> DiskLevel {
        let threshold = Int64(max(0, thresholdGB) * 1_000_000_000)
        if free < threshold / 2 { return .critical }
        if free < threshold { return .low }
        return .ok
    }
}

/// The low-disk guard: the home's volume's free space, one statfs a
/// minute while Activity is on — never a walk —, said by the rail's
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

    /// Reads every minute from now on; once is enough to call.
    package func start() {
        guard timer == nil else { return }
        read()
        let timer = Timer(timeInterval: Self.period, repeats: true) { _ in
            Task { @MainActor in DiskSpaceGuard.shared.read() }
        }
        timer.tolerance = 10
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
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
        Task.detached(priority: .utility) {
            let read = DiskSpace.read(at: home)
            await MainActor.run {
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
