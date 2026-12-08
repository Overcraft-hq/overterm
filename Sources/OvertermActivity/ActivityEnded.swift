import Foundation

/// A process of a tab as the next rows remember it (ACT-N6): its name, its
/// tab, when it started, and the most CPU and memory read of it while the
/// page showed — carried from one build to the next, so one that ends is
/// listed with them whatever the filter shows.
package struct ActivityTabProcess: Equatable, Sendable {
    package var identity: ActivityProcessID
    package var name: String
    package var tab: UUID?
    package var tabTitle: String?
    package var started: Date
    package var peakCPU: Double?
    package var peakMemory: UInt64?

    package init(
        identity: ActivityProcessID, name: String, tab: UUID?, tabTitle: String?, started: Date, peakCPU: Double? = nil, peakMemory: UInt64? = nil
    ) {
        self.identity = identity
        self.name = name
        self.tab = tab
        self.tabTitle = tabTitle
        self.started = started
        self.peakCPU = peakCPU
        self.peakMemory = peakMemory
    }

    /// `row` as remembered, over what was remembered of it before: its
    /// peaks the higher of the two. Pure.
    package static func remembered(_ row: ActivityProcessRow, before: ActivityTabProcess?) -> ActivityTabProcess {
        var kept = before ?? ActivityTabProcess(identity: row.identity, name: row.name, tab: row.tab, tabTitle: row.tabTitle, started: row.started)
        kept.name = row.name
        kept.tab = row.tab ?? kept.tab
        kept.tabTitle = row.tabTitle ?? kept.tabTitle
        if let cpu = row.cpu { kept.peakCPU = max(kept.peakCPU ?? 0, cpu) }
        if let memory = row.memory { kept.peakMemory = max(kept.peakMemory ?? 0, memory) }
        return kept
    }

    /// The peaks raised by what the history kept of it (`ActivityRing`'s
    /// cells: each one's highest CPU, its footprint). Pure.
    package func raised(by points: [ActivityRing.Point]) -> ActivityTabProcess {
        var raised = self
        for point in points where !point.isBreak {
            raised.peakCPU = max(raised.peakCPU ?? 0, Double(point.cpu))
            if !point.memory.isNaN, point.memory > 0 { raised.peakMemory = max(raised.peakMemory ?? 0, UInt64(point.memory)) }
        }
        return raised
    }
}

/// A process of a tab that ended in the last 15 minutes (ACT-N6): kept in
/// memory only, never written; listed by the page's Ended button.
package struct ActivityEndedProcess: Equatable, Identifiable, Sendable {
    package var process: ActivityTabProcess
    /// The census it was first missing from: it ended before this.
    package var ended: Date

    package init(process: ActivityTabProcess, ended: Date) {
        self.process = process
        self.ended = ended
    }

    package var id: String { process.identity.id }

    /// How long it lived, at most.
    package var lifetime: TimeInterval { max(ended.timeIntervalSince(process.started), 0) }

    /// How long it is kept: the history's window.
    package static let window: TimeInterval = 15 * 60
    /// The most kept.
    package static let limit = 300

    /// `kept` with `adding` before it, newest first, none older than the
    /// window at `now`, none twice, at most `limit`. Pure.
    package static func kept(_ kept: [ActivityEndedProcess], adding: [ActivityEndedProcess], now: Date) -> [ActivityEndedProcess] {
        var seen: Set<String> = []
        var list: [ActivityEndedProcess] = []
        for item in adding.sorted(by: { $0.ended > $1.ended }) + kept where now.timeIntervalSince(item.ended) < window {
            guard seen.insert(item.id).inserted else { continue }
            list.append(item)
            if list.count == limit { break }
        }
        return list
    }

    /// "3 min 20 s", "45 s", "2 h 5 min". Pure.
    package static func duration(_ seconds: TimeInterval) -> String {
        let total = Int(max(seconds, 0).rounded())
        if total < 60 { return "\(total) s" }
        if total < 3_600 { return total % 60 == 0 ? "\(total / 60) min" : "\(total / 60) min \(total % 60) s" }
        let minutes = (total % 3_600) / 60
        return minutes == 0 ? "\(total / 3_600) h" : "\(total / 3_600) h \(minutes) min"
    }

    /// Its line under its name: "lived 3 min 20 s · ended 14:02 · CPU at
    /// most 98.0% · memory at most 1.2 GB".
    package var summary: String {
        var words = ["lived \(Self.duration(lifetime))", "ended \(ActivityRows.clock(ended))"]
        if let cpu = process.peakCPU { words.append("CPU at most \(ActivityRows.percent(cpu))%") }
        if let memory = process.peakMemory { words.append("memory at most \(ActivityRows.bytes(memory))") }
        return words.joined(separator: " · ")
    }
}
