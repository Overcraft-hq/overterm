import Foundation

/// Where you have been, across tabs and panes, for Back and Forward: after
/// a jump to the tab that needs you, one key returns. As a browser's —
/// going somewhere new from the middle drops what was ahead.
///
/// Pure: places are ids; whether one is still open is the caller's to say,
/// when a step is taken, so nothing has to be told of a tab or pane closing.
package struct TabHistory: Equatable {
    package struct Place: Equatable, Sendable {
        package var tab: UUID
        /// The pane that had the keyboard (`TerminalView.processTag`).
        package var pane: String

        package init(tab: UUID, pane: String) {
            self.tab = tab
            self.pane = pane
        }
    }

    /// Older places than this many are forgotten.
    package static let limit = 50

    package private(set) var places: [Place] = []
    private var index = -1

    package init() {}

    package var current: Place? { places.indices.contains(index) ? places[index] : nil }

    /// You are at `place`. Nothing when you already were — a step taken
    /// here arrives as a visit too.
    package mutating func visit(_ place: Place) {
        guard place != current else { return }
        places.removeSubrange((index + 1)...)
        places.append(place)
        if places.count > Self.limit { places.removeFirst(places.count - Self.limit) }
        index = places.count - 1
    }

    /// The nearest place `offset` (−1 back, 1 forward) that is still
    /// somewhere else to go, and stands there. `open`: the place as it is
    /// now — nil when its tab closed, another pane of its tab when only the
    /// pane did. Nil, and nothing moves, when there is none.
    package mutating func step(_ offset: Int, open: (Place) -> Place?) -> Place? {
        guard let found = next(offset, open: open) else { return nil }
        index = found.index
        places[index] = found.place
        return found.place
    }

    /// Whether `step` would go somewhere.
    package func canStep(_ offset: Int, open: (Place) -> Place?) -> Bool { next(offset, open: open) != nil }

    private func next(_ offset: Int, open: (Place) -> Place?) -> (index: Int, place: Place)? {
        let here = current
        var i = index + offset
        while places.indices.contains(i) {
            if let place = open(places[i]), place != here { return (i, place) }
            i += offset
        }
        return nil
    }
}
