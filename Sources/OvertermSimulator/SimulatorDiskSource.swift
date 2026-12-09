import Foundation

/// The simulators' rows for the Disk page's Tools (docs/design/disk/analysis.md,
/// 6.5): what `simctl` says of its devices and runtimes — `dataPathSize`,
/// `lastBootedAt`, `sizeBytes`, `deletable` — with nothing walked. Their
/// clean is simctl's own command, typed into a new tab and left for the
/// person's Return: `xcrun simctl delete unavailable`, a runtime's
/// `xcrun simctl runtime delete <id>`. An isolated run or a unit test runs
/// no simctl: a scenario's stand-in answers, else there are no rows.
package enum SimulatorDiskSource {
    /// A scenario's or a test's `simctl list -j devices` and
    /// `simctl runtime list -j`, in place of running them.
    package nonisolated(unsafe) static var standIn: (devices: String, runtimes: String)?

    package static func install() {
        DiskSource.storage.append(
            DiskSource(
                id: "simulators", name: "Simulators",
                roots: { [AppEnvironment.diskHome.appendingPathComponent("Library/Developer", isDirectory: true).path] },
                isAvailable: {
                    if AppEnvironment.isIsolated || AppEnvironment.isUnitTest { return standIn != nil }
                    return FileManager.default.isExecutableFile(atPath: "/usr/bin/xcrun")
                        && FileManager.default.fileExists(atPath: AppEnvironment.diskHome.appendingPathComponent("Library/Developer/CoreSimulator").path)
                },
                read: { rows(devices: json(["list", "-j", "devices"], \.devices), runtimes: json(["runtime", "list", "-j"], \.runtimes), home: AppEnvironment.diskHome.path) }))
    }

    /// simctl's answer, or the stand-in's. Blocking: on Disk's queue.
    static func json(_ arguments: [String], _ part: KeyPath<(devices: String, runtimes: String), String>) -> Data {
        if AppEnvironment.isIsolated || AppEnvironment.isUnitTest { return Data((standIn?[keyPath: part] ?? "").utf8) }
        let text = try? Git.runBlocking(
            URL(fileURLWithPath: "/usr/bin/xcrun"), ["simctl"] + arguments, in: FileManager.default.temporaryDirectory, success: [0], timeout: 20,
            outputLimit: 8_000_000)
        return Data((text ?? "").utf8)
    }

    struct DeviceList: Decodable {
        var devices: [String: [Device]]
    }

    struct Device: Decodable {
        var udid: String?
        var name: String?
        var isAvailable: Bool?
        var dataPathSize: Int64?
        var lastBootedAt: String?
        var lastUsedAt: String?
    }

    struct Runtime: Decodable {
        var identifier: String?
        var version: String?
        var platformIdentifier: String?
        var sizeBytes: Int64?
        var deletable: Bool?
        var lastUsedAt: String?
    }

    /// The rows from simctl's two answers, read defensively: a field
    /// missing leaves its row out, never a guess. Pure.
    package static func rows(devices: Data, runtimes: Data, home: String) -> [DiskSourceRow] {
        var rows: [DiskSourceRow] = []
        let dates = ISO8601DateFormatter()
        func date(_ text: String?) -> Date? { text.flatMap { dates.date(from: $0) } }
        if let list = try? JSONDecoder().decode(DeviceList.self, from: devices) {
            let all = list.devices.values.flatMap { $0 }
            let sized = all.compactMap(\.dataPathSize)
            if !sized.isEmpty {
                rows.append(
                    DiskSourceRow(
                        id: "devices", name: "Simulator devices (\(all.count))", bytes: sized.reduce(0, +),
                        note: "each device's apps and data — a device is deleted in Xcode's Devices window or with simctl",
                        path: (home as NSString).appendingPathComponent("Library/Developer/CoreSimulator/Devices"), why: "Nothing to do here: Xcode's Devices window",
                        lastUsed: all.compactMap { date($0.lastBootedAt ?? $0.lastUsedAt) }.max()))
            }
            let unavailable = all.filter { $0.isAvailable == false }
            if !unavailable.isEmpty {
                rows.append(
                    DiskSourceRow(
                        id: "unavailable", name: "Unavailable simulators (\(unavailable.count))", bytes: unavailable.compactMap(\.dataPathSize).reduce(0, +),
                        note: "devices whose runtime is gone: nothing launches them", command: "xcrun simctl delete unavailable"))
            }
        }
        if let list = try? JSONDecoder().decode([String: Runtime].self, from: runtimes) {
            for (key, runtime) in list.sorted(by: { $0.key < $1.key }) {
                guard let bytes = runtime.sizeBytes else { continue }
                let identifier = runtime.identifier ?? key
                let name = "\(platform(runtime.platformIdentifier)) \(runtime.version ?? "") runtime".replacingOccurrences(of: "  ", with: " ")
                let deletable = runtime.deletable == true && DiskSourceCheck.isIdentifier(identifier)
                rows.append(
                    DiskSourceRow(
                        id: "runtime:" + identifier, name: name, bytes: bytes, note: deletable ? "Xcode downloads it again, several GB, when a project needs it" : "",
                        command: deletable ? "xcrun simctl runtime delete \(identifier)" : nil, why: deletable ? "" : "Nothing to do here: Xcode's own, not deletable",
                        lastUsed: date(runtime.lastUsedAt), strong: deletable))
            }
        }
        return rows
    }

    /// `com.apple.platform.iphonesimulator` → "iOS".
    static func platform(_ identifier: String?) -> String {
        switch identifier {
        case "com.apple.platform.iphonesimulator": "iOS"
        case "com.apple.platform.appletvsimulator": "tvOS"
        case "com.apple.platform.watchsimulator": "watchOS"
        case "com.apple.platform.xrsimulator": "visionOS"
        default: "Simulator"
        }
    }
}
