import Combine
import Foundation
import notify

/// The low-disk guard: the home's volume's free space, one statfs a
/// minute while a window is on screen and on macOS's low-disk notice — never a walk —, said by the rail's
/// Activity button and the Disk page when it is under `disk.lowSpaceGB`.
/// It deletes nothing: pressed, it opens the Disk page with what could go. An isolated run reads only `override`.
@MainActor
package final class DiskSpaceGuard: ObservableObject {
    package static let shared = DiskSpaceGuard()

    @Published package private(set) var space: DiskSpace? {
        didSet { if space != oldValue { crossed() } }
    }
    /// The home's volume's name ("Macintosh HD"), as macOS says it.
    @Published package private(set) var homeName: String?
    /// The other volumes a known checkout is on (6.9), read with the
    /// home's: their name and figures, by device.
    @Published package private(set) var others: [DiskVolumeReading] = [] {
        didSet { if others != oldValue { crossed() } }
    }
    /// Each known checkout's device, as the last read found it: which
    /// volume a pane's failure is on, never a stat on the main thread.
    package private(set) var devices: [String: Int64] = [:]
    private var homeDevice: Int64?
    /// Every window's known checkouts: the volumes read beside the home's.
    package var checkouts: @MainActor () -> [String] = { [] }
    /// Volumes under the line, told once a crossing.
    private var crossings = DiskLowCrossings()
    /// A scenario's free space; an isolated run reads nothing else.
    package var override: DiskSpace? {
        didSet { if AppEnvironment.isIsolated { space = override } }
    }
    /// A scenario's other volumes; an isolated run reads none.
    package var othersOverride: [DiskVolumeReading] = [] {
        didSet { if AppEnvironment.isIsolated { others = othersOverride } }
    }
    private var timer: Timer?
    private var reading = false
    package static let period: TimeInterval = 60

    package init() {}

    /// Under the threshold now.
    package var level: DiskLevel {
        guard let space, Settings.shared.diskEnabled else { return .ok }
        return DiskLevel.of(free: space.free, thresholdGB: Settings.shared.diskLowSpaceGB)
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
            others = othersOverride
            return
        }
        guard Settings.shared.diskEnabled, !reading else { return }
        reading = true
        let home = AppEnvironment.diskHome
        let checkouts = checkouts()
        DiskQueues.measure.async { @Sendable in
            let read = DiskSpace.read(at: home)
            let found = DiskVolumeReading.others(home: home.path, checkouts: checkouts)
            Task { @MainActor in
                let guarded = DiskSpaceGuard.shared
                guarded.reading = false
                guarded.homeDevice = found.homeDevice
                guarded.devices = found.devices
                if guarded.homeName != found.homeName { guarded.homeName = found.homeName }
                if guarded.others != found.others { guarded.others = found.others }
                if guarded.space != read { guarded.space = read }
            }
        }
    }

    /// The volume `path` is on, as last read: another volume's reading when
    /// a known checkout there holds it, else the home's.
    package func reading(for path: String?) -> DiskVolumeReading? {
        if let path, let device = device(of: path), device != homeDevice, let other = others.first(where: { $0.device == device }) { return other }
        return space.map { DiskVolumeReading(key: "home", name: homeName, device: homeDevice, space: $0) }
    }

    /// The device of the known checkout holding `path`.
    private func device(of path: String) -> Int64? {
        let path = DiskCensus.standard(path)
        var best: (String, Int64)?
        for (checkout, device) in devices where DiskPaths.isInside(path, checkout) {
            if best.map({ checkout.count > $0.0.count }) ?? true { best = (checkout, device) }
        }
        return best?.1
    }

    /// The level of `reading` against the line.
    package func level(of reading: DiskVolumeReading?) -> DiskLevel {
        guard let reading, Settings.shared.diskEnabled else { return .ok }
        return DiskLevel.of(free: reading.space.free, thresholdGB: Settings.shared.diskLowSpaceGB)
    }

    /// Every volume read now: the home's first.
    package var readings: [DiskVolumeReading] {
        (space.map { [DiskVolumeReading(key: "home", name: homeName, device: homeDevice, space: $0)] } ?? []) + others
    }

    /// One notification a crossing (6.9): a volume that just went under
    /// the line, not again until it has been above it.
    private func crossed() {
        for volume in readings {
            let level = level(of: volume)
            guard crossings.update(volume.key, level: level) else { continue }
            let name = volume.name ?? (volume.key == "home" ? "Your disk" : "A volume")
            AttentionNotifier.notifyLowDisk(
                title: "Low disk: \(name)",
                body: "\(DiskBytes.text(volume.space.free)) available — under \(Int(Settings.shared.diskLowSpaceGB)) GB. The Disk page shows what could go; nothing is cleaned on its own.",
                volume: volume.key)
        }
        // A volume no longer read is no longer under the line.
        let keys = Set(readings.map(\.key))
        for gone in crossings.under where !keys.contains(gone) { _ = crossings.update(gone, level: .ok) }
    }

    /// What the rail's Activity button says beside its name while low.
    package var warning: String? {
        if let space, level != .ok { return "Low disk: \(DiskBytes.text(space.free)) available — the Disk page shows what could go" }
        if let other = others.first(where: { level(of: $0) != .ok }) {
            return "Low disk on \(other.name ?? "another volume"): \(DiskBytes.text(other.space.free)) available — the Disk page shows what could go"
        }
        return nil
    }
}

/// A volume's figures, as the guard read them: the home's (`key` "home")
/// or another a known checkout is on (6.9).
package struct DiskVolumeReading: Equatable, Sendable {
    /// "home", or "device:<n>".
    package var key: String
    package var name: String?
    package var device: Int64?
    package var space: DiskSpace

    package init(key: String, name: String?, device: Int64?, space: DiskSpace) {
        self.key = key
        self.name = name
        self.device = device
        self.space = space
    }

    /// What the guard's read found beside the home's figure: the home's
    /// name and device, each checkout's device, and every other volume's
    /// reading — one statfs a volume, never a walk. Blocking.
    package static func others(home: String, checkouts: [String]) -> (homeName: String?, homeDevice: Int64?, devices: [String: Int64], others: [DiskVolumeReading]) {
        let homeDevice = DiskIdentity.read(home)?.device
        var devices: [String: Int64] = [:]
        var others: [Int64: DiskVolumeReading] = [:]
        for checkout in checkouts.prefix(64) {
            let path = DiskCensus.standard(checkout)
            guard let device = DiskIdentity.read(path)?.device else { continue }
            devices[path] = device
            guard device != homeDevice, others[device] == nil, let space = DiskSpace.read(at: URL(fileURLWithPath: path)) else { continue }
            others[device] = DiskVolumeReading(key: "device:\(device)", name: name(of: path), device: device, space: space)
        }
        return (name(of: home), homeDevice, devices, others.values.sorted { $0.key < $1.key })
    }

    /// The volume's name, as Finder says it.
    package static func name(of path: String) -> String? {
        try? URL(fileURLWithPath: path).resourceValues(forKeys: [.volumeNameKey]).volumeName
    }
}
