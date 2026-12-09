import CoreGraphics
import Foundation

// MARK: - A treemap of one checkout (docs/design/disk/analysis.md, stage 6, D-15)

/// One folder's items laid out as rectangles whose areas are their sizes,
/// squarified (Bruls, Huizing and van Wijk): the largest first, each row
/// along the shorter side, a tile added to a row only while that keeps the
/// row's worst aspect ratio from getting worse. One level at a time — a
/// folder opens into its own map, as the list opens it — so a checkout is
/// a dozen tiles, never ten thousand slivers. Pure: geometry from sizes,
/// nothing read.
package enum DiskTreemap {
    /// A thing to lay out: its id and its size in bytes.
    package struct Item: Equatable, Sendable {
        package var id: String
        package var size: Int64

        package init(id: String, size: Int64) {
            self.id = id
            self.size = size
        }
    }

    /// An item's place.
    package struct Tile: Equatable, Sendable {
        package var id: String
        package var rect: CGRect
        /// Its place in the order laid out: largest first.
        package var order: Int

        package init(id: String, rect: CGRect, order: Int) {
            self.id = id
            self.rect = rect
            self.order = order
        }
    }

    /// Where an arrow key goes.
    package enum Direction: Sendable { case left, right, up, down }

    /// The items over `rect`, largest first; nothing of size 0 or less,
    /// nothing in an empty rectangle. The tiles cover `rect` exactly, and
    /// each one's area is its share of it.
    package static func layout(_ items: [Item], in rect: CGRect) -> [Tile] {
        let shown = items.filter { $0.size > 0 }.sorted { $0.size == $1.size ? $0.id < $1.id : $0.size > $1.size }
        guard !shown.isEmpty, rect.width > 0, rect.height > 0 else { return [] }
        let total = shown.reduce(0.0) { $0 + Double($1.size) }
        let scale = Double(rect.width * rect.height) / total
        let areas = shown.map { Double($0.size) * scale }
        var tiles: [Tile] = []
        tiles.reserveCapacity(shown.count)
        var free = rect
        var start = 0
        while start < shown.count {
            let side = Double(min(free.width, free.height))
            var end = start + 1
            var rowArea = areas[start]
            while end < shown.count {
                let grown = rowArea + areas[end]
                guard worst(areas[start...end], sum: grown, side: side) <= worst(areas[start..<end], sum: rowArea, side: side) else { break }
                rowArea = grown
                end += 1
            }
            let last = end == shown.count
            // The row along the shorter side; the last row takes what is left exactly.
            if free.width >= free.height {
                let width = last ? free.width : CGFloat(rowArea / Double(free.height))
                var y = free.minY
                for index in start..<end {
                    let height = index == end - 1 ? free.maxY - y : CGFloat(areas[index] / Double(width))
                    tiles.append(Tile(id: shown[index].id, rect: CGRect(x: free.minX, y: y, width: width, height: height), order: index))
                    y += height
                }
                free = CGRect(x: free.minX + width, y: free.minY, width: max(0, free.width - width), height: free.height)
            } else {
                let height = last ? free.height : CGFloat(rowArea / Double(free.width))
                var x = free.minX
                for index in start..<end {
                    let width = index == end - 1 ? free.maxX - x : CGFloat(areas[index] / Double(height))
                    tiles.append(Tile(id: shown[index].id, rect: CGRect(x: x, y: free.minY, width: width, height: height), order: index))
                    x += width
                }
                free = CGRect(x: free.minX, y: free.minY + height, width: free.width, height: max(0, free.height - height))
            }
            start = end
        }
        return tiles
    }

    /// A row's worst aspect ratio, laid along a side of `side`.
    private static func worst(_ row: ArraySlice<Double>, sum: Double, side: Double) -> Double {
        guard sum > 0, side > 0, let largest = row.max(), let smallest = row.min(), smallest > 0 else { return .infinity }
        let side2 = side * side
        let sum2 = sum * sum
        return max(side2 * largest / sum2, sum2 / (side2 * smallest))
    }

    /// The tile under `point`; nil: none.
    package static func tile(at point: CGPoint, in tiles: [Tile]) -> Tile? {
        tiles.first { $0.rect.contains(point) }
    }

    /// The tile an arrow key goes to from `id`: the nearest whose middle
    /// lies that way, those beside it first; nil when there is none that
    /// way. Without `id` among the tiles: the largest.
    package static func neighbour(of id: String?, _ direction: Direction, in tiles: [Tile]) -> String? {
        guard let from = tiles.first(where: { $0.id == id }) else { return tiles.min { $0.order < $1.order }?.id }
        let here = from.rect
        let slack: CGFloat = 0.5
        var best: (id: String, score: CGFloat)?
        for tile in tiles where tile.id != from.id {
            let there = tile.rect
            let gap: CGFloat
            let offset: CGFloat
            let overlaps: Bool
            switch direction {
            case .right:
                guard there.minX >= here.maxX - slack else { continue }
                gap = there.minX - here.maxX
                offset = abs(there.midY - here.midY)
                overlaps = there.minY < here.maxY && there.maxY > here.minY
            case .left:
                guard there.maxX <= here.minX + slack else { continue }
                gap = here.minX - there.maxX
                offset = abs(there.midY - here.midY)
                overlaps = there.minY < here.maxY && there.maxY > here.minY
            case .down:
                guard there.minY >= here.maxY - slack else { continue }
                gap = there.minY - here.maxY
                offset = abs(there.midX - here.midX)
                overlaps = there.minX < here.maxX && there.maxX > here.minX
            case .up:
                guard there.maxY <= here.minY + slack else { continue }
                gap = here.minY - there.maxY
                offset = abs(there.midX - here.midX)
                overlaps = there.minX < here.maxX && there.maxX > here.minX
            }
            // Beside it before anything diagonal; then the nearest edge; then the nearest middle.
            let score = (overlaps ? 0 : 1_000_000) + max(0, gap) * 4 + offset
            if best.map({ score < $0.score }) ?? true { best = (tile.id, score) }
        }
        return best?.id
    }
}
