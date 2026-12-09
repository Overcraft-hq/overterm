import Foundation

/// A kept scan across launches (docs/design/disk/analysis.md, stage 6):
/// Checkouts shows each checkout's last whole reading from an earlier
/// launch, said with its age, until the census reads it again — the file
/// read once off the main thread the first time Checkouts or What Grew
/// shows, written on Disk's history queue when they stop following the
/// census, as a checkpoint is. Bytes by checkout and class only (D-14).
extension DiskPageModel {
    var keptFile: URL { DiskKept.file(in: AppEnvironment.diskScansDirectory) }

    /// The kept file read once; with `disk.keptReadings` off, nothing is.
    func readKept() {
        guard !keptRead, !readingKept else { return }
        guard Settings.shared.diskKeptReadings else {
            keptRead = true
            return
        }
        readingKept = true
        let file = keptFile
        let model = self
        DiskQueues.history.async { @Sendable in
            let list = DiskKept.load(from: file)
            DispatchQueue.main.async { @Sendable in
                MainActor.assumeIsolated {
                    model.readingKept = false
                    guard !model.keptRead else { return }
                    model.keptReadings = Dictionary(list.map { ($0.path, $0) }, uniquingKeysWith: { a, _ in a })
                    model.keptRead = true
                    model.showKept()
                }
            }
        }
    }

    /// Each wanted checkout the census hasn't read this launch: its kept
    /// reading, marked with its date — never over a reading of this launch.
    func showKept() {
        for path in wantedCheckouts where figures[path] == nil {
            guard let kept = keptReadings[path] else { continue }
            figures[path] = kept.figures
        }
    }

    /// What Checkouts or What Grew read whole this launch, kept for the next
    /// one — off the main thread, merged into the file by path; with
    /// `disk.keptReadings` off, the file goes.
    func keepReadings(now: Date = Date()) {
        guard !wantedCheckouts.isEmpty else { return }
        let file = keptFile
        guard Settings.shared.diskKeptReadings else {
            DiskQueues.history.async { @Sendable in DiskKept.forget(file) }
            return
        }
        var dates: [String: Date] = [:]
        for path in wantedCheckouts { dates[path] = figuresMade[path]?.at }
        let newer = DiskKept.readings(figures.filter { wantedCheckouts.contains($0.key) }, at: dates)
        guard !newer.isEmpty else { return }
        let model = self
        DiskQueues.history.async { @Sendable in
            guard let merged = DiskKept.merging(newer, into: DiskKept.load(from: file, now: now), now: now) else { return }
            DiskKept.save(merged, to: file)
            DispatchQueue.main.async { @Sendable in
                MainActor.assumeIsolated {
                    for reading in merged { model.keptReadings[reading.path] = reading }
                }
            }
        }
    }

    /// Under Checkouts while a row shows a kept reading: what the dates are.
    package var keptNote: String? {
        let kept = inScope.compactMap { figures[$0.path]?.kept }
        guard let oldest = kept.min() else { return nil }
        let count = kept.count
        return "\(count) checkout\(count == 1 ? "" : "s") shown as read \(Self.day(oldest)) or later — the last launch's readings, until each is read again"
    }

    /// A kept reading's age as its row says it: "3 min ago", "5 h ago",
    /// "2 d ago". Pure.
    package nonisolated static func keptAge(_ date: Date, now: Date = Date()) -> String {
        let seconds = max(0, now.timeIntervalSince(date))
        if seconds < 3_600 { return "\(max(1, Int(seconds / 60))) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3_600)) h ago" }
        return "\(Int(seconds / 86_400)) d ago"
    }
}
