import Foundation

/// The Disk page's Volume (docs/design/disk/analysis.md, 6.5): the home's
/// volume's figures, each labelled by where it comes from — the three
/// capacity keys macOS answers — and its local snapshots, read only where
/// `tmutil` answers without asking (D-19); never in a test run. Nothing
/// here changes anything: Time Machine removes its snapshots itself.
package struct DiskVolumeFacts: Equatable, Sendable {
    package var name: String
    package var total: Int64
    /// `volumeAvailableCapacityForImportantUsage`: what Finder says is available.
    package var important: Int64?
    /// `volumeAvailableCapacity`: free without what macOS would purge.
    package var plain: Int64?
    /// `volumeAvailableCapacityForOpportunisticUsage`: what a download that can wait gets.
    package var opportunistic: Int64?
    /// The local snapshots' names; nil: not read (a test run, or tmutil said nothing).
    package var snapshots: [String]?
    /// Why the snapshots weren't read.
    package var snapshotsNote: String?

    package init(
        name: String, total: Int64, important: Int64?, plain: Int64?, opportunistic: Int64?, snapshots: [String]? = nil, snapshotsNote: String? = nil
    ) {
        self.name = name
        self.total = total
        self.important = important
        self.plain = plain
        self.opportunistic = opportunistic
        self.snapshots = snapshots
        self.snapshotsNote = snapshotsNote
    }

    /// What is available, as the header says it.
    package var available: Int64? { important ?? plain }

    /// About this much is purgeable — said only past 1 GB (as `DiskSpace`).
    package var purgeable: Int64? {
        guard let important, let plain, important - plain > 1_000_000_000 else { return nil }
        return important - plain
    }

    /// Used: the total less what is available.
    package var used: Int64? { available.map { max(0, total - $0) } }

    /// Elsewhere on this Mac: what is used and Overterm didn't list — not
    /// read, only what remains of the used space (6.5).
    package func elsewhere(listed: Int64) -> Int64? { used.map { max(0, $0 - listed) } }

    /// The volume holding `url`, read now — the capacity keys, and the
    /// local snapshots by `tmutil listlocalsnapshots`, at most 5 s.
    /// Blocking: on Disk's queue.
    package static func read(at url: URL) -> DiskVolumeFacts? {
        let keys: Set<URLResourceKey> = [
            .volumeLocalizedNameKey, .volumeTotalCapacityKey, .volumeAvailableCapacityKey, .volumeAvailableCapacityForImportantUsageKey,
            .volumeAvailableCapacityForOpportunisticUsageKey,
        ]
        guard let values = try? url.resourceValues(forKeys: keys), let total = values.volumeTotalCapacity else { return nil }
        var facts = DiskVolumeFacts(
            name: values.volumeLocalizedName ?? "This Mac's disk", total: Int64(total), important: values.volumeAvailableCapacityForImportantUsage,
            plain: values.volumeAvailableCapacity.map(Int64.init), opportunistic: values.volumeAvailableCapacityForOpportunisticUsage)
        if let listed = try? Git.runBlocking(
            URL(fileURLWithPath: "/usr/bin/tmutil"), ["listlocalsnapshots", "/"], in: FileManager.default.temporaryDirectory, success: [0], timeout: 5,
            outputLimit: 200_000)
        {
            facts.snapshots = snapshots(listed)
        } else {
            facts.snapshotsNote = "tmutil didn't answer: the snapshots aren't read"
        }
        return facts
    }

    /// A test run's: the guard's stand-in free space, no snapshot read.
    package static func standIn(_ space: DiskSpace?) -> DiskVolumeFacts? {
        guard let space else { return nil }
        return DiskVolumeFacts(
            name: "Test volume", total: space.total, important: space.free, plain: space.plain, opportunistic: nil,
            snapshotsNote: "not read in a test run")
    }

    /// `tmutil listlocalsnapshots /`'s names: one a line, after its header.
    /// Pure.
    package static func snapshots(_ output: String) -> [String] {
        output.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { $0.hasPrefix("com.apple.") }
    }

    /// A snapshot's date from its name (`com.apple.TimeMachine.2026-12-08-101500.local`). Pure.
    package static func date(ofSnapshot name: String) -> Date? {
        let parts = name.split(separator: ".")
        guard let stamp = parts.first(where: { $0.count == 17 && $0.filter { $0 == "-" }.count == 3 }) else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd-HHmmss"
        return formatter.date(from: String(stamp))
    }
}
