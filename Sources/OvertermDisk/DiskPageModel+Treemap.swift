import CoreGraphics
import Foundation

/// A treemap of one checkout (docs/design/disk/analysis.md, stage 6, D-15):
/// Folders' folder, when its reading is a checkout's — classed —, drawn
/// above its list as rectangles by size (`DiskTreemap`, squarified), each
/// coloured by its class. It is a picture of the list: the same rows, the
/// same selection, the same keys — ↑ ↓ through them largest first, ← →
/// to the tile beside, ↩ into a folder, Esc up — and the list stays what
/// VoiceOver reads. It reads nothing: the census's reading, as the list
/// shows it.
extension DiskPageModel {
    package nonisolated static let treemapKey = "disk.page.treemap"
    package nonisolated static let treemapOnlyCheckouts =
        "The treemap draws a checkout: open one in Folders (↩ on it in Checkouts, or the scope's) — m then draws it"
    package nonisolated static let treemapNotWithChanges = "The treemap draws the folder, not its changes: untick Changes first"

    /// Folders shows a checkout's reading: its items have classes.
    package var treemapOffered: Bool {
        section == .folders && scanned != nil && scannedClasses?.gitRead == true && !showsChanges
    }

    /// Drawn now: asked for, and offered.
    package var treemapShown: Bool { showsTreemap && treemapOffered }

    /// `m`: the treemap on or off; in Checkouts, the selected checkout
    /// opened in Folders with it. Nil: done, else why not.
    @discardableResult
    package func toggleTreemap() -> String? {
        if section == .checkouts {
            guard let id = selection.first, selection.count == 1, id.hasPrefix("checkout:") else { return Self.treemapOnlyCheckouts }
            setTreemap(true)
            show(String(id.dropFirst("checkout:".count)))
            said = "The treemap of this checkout, drawn once it is read"
            return nil
        }
        guard section == .folders else { return Self.treemapOnlyCheckouts }
        if showsTreemap {
            setTreemap(false)
            return nil
        }
        if showsChanges { return Self.treemapNotWithChanges }
        guard scanned != nil, scannedClasses?.gitRead == true else { return Self.treemapOnlyCheckouts }
        setTreemap(true)
        return nil
    }

    func setTreemap(_ on: Bool) {
        showsTreemap = on
        AppEnvironment.defaults.set(on, forKey: Self.treemapKey)
    }

    /// What the treemap lays out: the folder's items as the list has them,
    /// the smaller ones as one tile; nothing that wasn't read.
    package func treemapItems() -> [DiskTreemap.Item] {
        items().filter { $0.kind != .notRead && $0.size > 0 }.map { DiskTreemap.Item(id: $0.id, size: $0.size) }
    }

    /// The tiles at the size the view last drew them.
    package func treemapTiles() -> [DiskTreemap.Tile] {
        DiskTreemap.layout(treemapItems(), in: CGRect(origin: .zero, size: treemapSize))
    }

    /// ← → on the list while the treemap shows (`ResourceTable.fold`): the
    /// tile beside the selected one is selected. False: not taken.
    package func treemapStep(from id: String, right: Bool) -> Bool {
        guard treemapShown else { return false }
        let tiles = treemapTiles()
        guard let next = DiskTreemap.neighbour(of: id, right ? .right : .left, in: tiles) else { return true }
        selection = [next]
        return true
    }

    /// A press on a tile: selected; twice, a folder opened.
    package func pressTile(at point: CGPoint, open: Bool) {
        guard let tile = DiskTreemap.tile(at: point, in: treemapTiles()) else { return }
        selection = [tile.id]
        guard open, tile.id.hasPrefix("item:") else { return }
        let path = String(tile.id.dropFirst("item:".count))
        if scanned?.root.folder(at: path) != nil { self.open(path) }
    }
}
