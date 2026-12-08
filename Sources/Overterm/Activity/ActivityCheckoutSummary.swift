import Foundation

/// What a tab group's processes come to, for its chip's tooltip (ACT-N5):
/// "4 processes, 2 servers, 1.2 GB, :3000 :5173 — CPU at most 40% in 15
/// min". A lookup in the census's latest snapshot, never a read of its
/// own: the panes it placed, their footprints and listening ports, and the
/// tabs' strips in the history ring. Nil where no pane of the tabs was
/// read. Pure.
package enum ActivityCheckoutSummary {
    package struct Summary: Equatable, Sendable {
        package var processes = 0
        /// Processes that listen on a TCP port.
        package var servers = 0
        package var memory: UInt64 = 0
        package var ports: [Int] = []
        /// The highest CPU any one of the tabs reached in the strips' 15
        /// minutes: the max of each tab's peak, not their sum.
        package var peakCPU: Double?
    }

    /// The ports named before "+N".
    package static let portLimit = 5

    package static func of(tabs: [UUID], in snapshot: ActivitySnapshot) -> Summary? {
        var seen: Set<ActivityProcessID> = []
        var summary = Summary()
        var ports: Set<Int> = []
        var read = false
        for tab in tabs {
            for pane in snapshot.panes(of: tab) {
                read = true
                for identity in pane.placed where seen.insert(identity).inserted {
                    guard snapshot.table.process(identity) != nil else { continue }
                    summary.processes += 1
                    let facts = snapshot.facts[identity]
                    summary.memory += facts?.usage?.footprint ?? 0
                    let listening = facts?.sockets?.records.filter(\.isListening).map { Int($0.localPort) } ?? []
                    if !listening.isEmpty {
                        summary.servers += 1
                        ports.formUnion(listening)
                    }
                }
            }
            if let strip = snapshot.history.cpuStrip(.tab(tab), now: snapshot.historyNow), let high = strip.compactMap({ $0 }).max() {
                summary.peakCPU = max(summary.peakCPU ?? 0, high)
            }
        }
        guard read else { return nil }
        summary.ports = ports.sorted()
        return summary
    }

    /// The tooltip's line.
    package static func text(_ summary: Summary) -> String {
        var parts = ["\(summary.processes) process\(summary.processes == 1 ? "" : "es")"]
        if summary.servers > 0 { parts.append("\(summary.servers) server\(summary.servers == 1 ? "" : "s")") }
        parts.append(bytes(summary.memory))
        if !summary.ports.isEmpty {
            let shown = summary.ports.prefix(portLimit).map { ":\($0)" }.joined(separator: " ")
            parts.append(summary.ports.count > portLimit ? "\(shown) +\(summary.ports.count - portLimit)" : shown)
        }
        var text = parts.joined(separator: ", ")
        if let cpu = summary.peakCPU { text += " — CPU at most " + String(format: "%.0f", cpu) + "% in 15 min" }
        return text
    }

    /// "1.2 GB", "640 MB", "12 KB": a footprint as Activity Monitor says
    /// it, the same in every locale.
    package static func bytes(_ value: UInt64) -> String {
        let value = Double(value)
        if value >= 1_073_741_824 { return String(format: "%.1f GB", value / 1_073_741_824) }
        if value >= 1_048_576 { return String(format: "%.0f MB", value / 1_048_576) }
        return String(format: "%.0f KB", value / 1_024)
    }
}
