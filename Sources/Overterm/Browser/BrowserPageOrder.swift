import Foundation

/// Where a browser's pages go when some are pinned (pure): the pinned ones
/// always first, each side in its own order — Safari's tabs.
package enum BrowserPageOrder {
    /// Where a new page (or one moved in) goes: `after` — the place after
    /// the one showing — but never among the `pinned` first ones, unless it
    /// is pinned itself: then last of them.
    package static func insertion(after: Int, pinned: Int, isPinned: Bool) -> Int {
        isPinned ? pinned : max(after, pinned)
    }

    /// Where the page at `index` goes when it is pinned or unpinned, the
    /// first `pinned` pages being pinned: taken out and put back last of
    /// the pinned, or first of the rest.
    package static func place(of index: Int, pinning: Bool, pinned: Int) -> Int {
        pinning ? pinned : max(pinned - 1, 0)
    }

    /// The pages' order with the pinned ones first, each side kept in its
    /// order: the indices of `pins` as they go.
    package static func settled(_ pins: [Bool]) -> [Int] {
        pins.indices.filter { pins[$0] } + pins.indices.filter { !pins[$0] }
    }

    /// The order with the kept pages first (BROW-N8), then the pinned, then
    /// the rest, each run kept in its order: the indices as they go.
    package static func settled(_ pins: [Bool], kept: [Bool]) -> [Int] {
        let rank = pins.indices.map { kept.indices.contains($0) && kept[$0] ? 0 : pins[$0] ? 1 : 2 }
        return pins.indices.filter { rank[$0] == 0 } + pins.indices.filter { rank[$0] == 1 } + pins.indices.filter { rank[$0] == 2 }
    }
}
