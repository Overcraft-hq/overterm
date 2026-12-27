import Foundation

/// Settings ▸ General ▸ Usage's "Notify when a limit is nearly used"
/// (AGT-N3): which quota windows say so now. Pure. A window notifies once
/// — the same window, by its reset — and only from figures that still
/// describe it: never one whose reset has passed since they were written,
/// never one with no reset to tell, and the notice says how old they are.
package enum UsageAlert {
    /// A quota window, by when it resets.
    package struct Window: Equatable, Sendable {
        package let provider: UsageSnapshot.Provider
        package let name: String
        package let resetsAt: Date

        /// The same window told again: its reset is a few seconds or minutes
        /// off each time the agent writes it down, the next one's hours.
        package func isSame(as other: Window) -> Bool {
            provider == other.provider && name == other.name && abs(resetsAt.timeIntervalSince(other.resetsAt)) <= 600
        }
    }

    package struct Notice: Equatable, Sendable {
        /// The window it is about: what was sent is kept by it.
        package let window: Window
        package let key: String
        package let title: String
        package let body: String
    }

    /// The notices due among `providers`, at `threshold` percent; none
    /// when it is nil (the setting's default, off) or when `sent` has them.
    package static func notices(_ providers: [UsageSnapshot], threshold: Int?, sent: [Window], now: Date = Date()) -> [Notice] {
        guard let threshold, threshold > 0 else { return [] }
        var due: [Notice] = []
        for snapshot in providers {
            for meter in snapshot.meters {
                // Rolled over, or no reset to know it hasn't: the figure
                // says nothing about the window running now.
                guard let resetsAt = meter.resetsAt, !meter.isSpent(now), meter.usedPercent >= Double(threshold) else { continue }
                let window = Window(provider: snapshot.provider, name: meter.name, resetsAt: resetsAt)
                guard !sent.contains(where: window.isSame) else { continue }
                let age = snapshot.metersAsOf.map { "figures from \(UsageFormat.age($0, now: now))" } ?? "figures read just now"
                due.append(
                    Notice(
                        window: window, key: "\(snapshot.provider.rawValue)|\(meter.name)|\(Int(resetsAt.timeIntervalSince1970 / 60))",
                        title: "\(snapshot.provider.name): \(meter.name) at \(meter.reading(now))",
                        body: "\(meter.resets(now).prefix(1).uppercased() + meter.resets(now).dropFirst()) — \(age), as \(snapshot.provider.name) wrote them down."
                    ))
            }
        }
        return due
    }
}
