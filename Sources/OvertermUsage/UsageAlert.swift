import Foundation

/// Settings ▸ General ▸ Usage's "Notify when a limit is nearly used"
/// (AGT-N3): which quota windows say so now. Pure. A window notifies once
/// — the same window, by its reset — and only from figures that still
/// describe it: never one whose reset has passed since they were written,
/// never one with no reset to tell, and the notice says how old they are.
package enum UsageAlert {
    package struct Notice: Equatable, Sendable {
        /// The window it is about, by its reset: what was sent is kept by it.
        package let key: String
        package let title: String
        package let body: String
    }

    /// The notices due among `providers`, at `threshold` percent; none
    /// when it is nil (the setting's default, off) or when `sent` has them.
    package static func notices(_ providers: [UsageSnapshot], threshold: Int?, sent: Set<String>, now: Date = Date()) -> [Notice] {
        guard let threshold, threshold > 0 else { return [] }
        var due: [Notice] = []
        for snapshot in providers {
            for meter in snapshot.meters {
                // Rolled over, or no reset to know it hasn't: the figure
                // says nothing about the window running now.
                guard let resetsAt = meter.resetsAt, !meter.isSpent(now), meter.usedPercent >= Double(threshold) else { continue }
                let key = "\(snapshot.provider.rawValue)|\(meter.name)|\(Int(resetsAt.timeIntervalSince1970 / 60))"
                guard !sent.contains(key) else { continue }
                let age = snapshot.metersAsOf.map { "figures from \(UsageFormat.age($0, now: now))" } ?? "figures read just now"
                due.append(
                    Notice(
                        key: key, title: "\(snapshot.provider.name): \(meter.name) at \(meter.reading(now))",
                        body: "\(meter.resets(now).prefix(1).uppercased() + meter.resets(now).dropFirst()) — \(age), as \(snapshot.provider.name) wrote them down."
                    ))
            }
        }
        return due
    }
}
