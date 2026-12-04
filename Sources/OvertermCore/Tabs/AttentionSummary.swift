import Foundation

/// What waits on you, in the same words wherever it is counted (AGT-U5):
/// "2 waiting · 1 failed · 1 finished" — the strip's chip, the Inbox's
/// header, the Agents overview and the menu bar's tooltip. They count the
/// same marks, and four phrasings of one count ("3 need you", "3 waiting
/// for you"…) read as four different lists. Pure.
package struct AttentionSummary: Equatable, Sendable {
    package var waiting = 0
    package var failed = 0
    package var finished = 0

    package init(waiting: Int = 0, failed: Int = 0, finished: Int = 0) {
        self.waiting = waiting
        self.failed = failed
        self.finished = finished
    }

    /// Counted from the marks: `.none` counts for nothing.
    package init(marks: some Sequence<TabActivity.Mark>) {
        for mark in marks {
            switch mark {
            case .waiting: waiting += 1
            case .failed: failed += 1
            case .done: finished += 1
            case .none: break
            }
        }
    }

    package var total: Int { waiting + failed + finished }

    /// "2 waiting", "1 failed", "1 finished" — the ones that aren't zero, in
    /// the order they are dealt with.
    package var parts: [String] {
        [
            waiting > 0 ? "\(waiting) waiting" : nil,
            failed > 0 ? "\(failed) failed" : nil,
            finished > 0 ? "\(finished) finished" : nil,
        ].compactMap { $0 }
    }

    /// The parts joined, or `nothing` when every count is zero.
    package var text: String { parts.isEmpty ? Self.nothing : parts.joined(separator: " · ") }

    package static let nothing = "Nothing waiting"
}
