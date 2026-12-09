import Combine
import Foundation

/// The panes whose command failed for want of space (disk design 6.3, 6.9,
/// stage 4), by pane tag: the header's label ("disk full — 180 MB") and
/// the volume it was on — gone when that volume has room again. Memory
/// only; nothing is read for it but the guard's figures and, on a failed
/// command's end, that pane's screen.
@MainActor
package final class DiskPaneMarks: ObservableObject {
    package static let shared = DiskPaneMarks()

    package struct Mark: Equatable, Sendable {
        /// The header's words.
        package var label: String
        /// The volume (`DiskVolumeReading.key`) it ran out on.
        package var volume: String?
        /// What the volume had when the command failed.
        package var available: Int64?
        package var at: Date

        package init(label: String, volume: String?, available: Int64? = nil, at: Date = Date()) {
            self.label = label
            self.volume = volume
            self.available = available
            self.at = at
        }

        /// Room again (6.9): above the low-space line and 1 GB more than
        /// the volume had when the command failed — a failure with room
        /// already (a quota, a container's own disk) stays until it grows.
        package func roomy(free: Int64, lineGB: Double) -> Bool {
            let line = Int64(lineGB * 1_000_000_000)
            return free >= max(line, (available ?? 0) + DiskFailure.availableLine)
        }
    }

    @Published package private(set) var marks: [String: Mark] = [:]

    package init() {}

    package func mark(_ tag: String, _ mark: Mark) {
        if marks[tag] != mark { marks[tag] = mark }
    }

    package func clear(_ tag: String) {
        if marks[tag] != nil { marks[tag] = nil }
    }

    /// The marks whose volume has room again (`roomy` says), taken off:
    /// their tags.
    @discardableResult
    package func clear(where roomy: (Mark) -> Bool) -> [String] {
        let gone = marks.filter { roomy($0.value) }.map(\.key)
        for tag in gone { marks[tag] = nil }
        return gone
    }

    /// The tests' marks, none.
    package func resetForTesting() { marks = [:] }
}
