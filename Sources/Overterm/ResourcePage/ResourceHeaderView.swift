import AppKit
import SwiftUI

/// What a list's quiet header is drawn with (docs/design-system.md, Lists
/// and charts): the theme's second text for its titles, its border for the
/// one rule under them.
package struct ResourceHeaderLook: Equatable {
    package var text: NSColor
    package var ground: NSColor
    package var rule: NSColor
    /// As `ChromeMetrics` scales them now.
    package var height: CGFloat
    package var textSize: CGFloat

    @MainActor package init(_ theme: ChromeTheme) {
        text = theme.text2NS
        ground = GhosttyRuntime.shared.backgroundColor
        rule = theme.borderNS
        height = ChromeMetrics.row(32)
        textSize = ChromeText.supporting.size
    }
}

/// A table's header without AppKit's rules between its titles: each title
/// over its column's words, a numeric column's over its numbers' right edge,
/// the sort's mark beside the one sorted by. The clicks, drags and resizes
/// are AppKit's still.
package final class ResourceHeaderView: NSTableHeaderView {
    /// A cell's room at each side, the list's cells' the same.
    package static let inset = ChromeSpace.regular

    private var look: ResourceHeaderLook?
    private var numeric: Set<String> = []

    package func show(_ look: ResourceHeaderLook, numeric: Set<String>) {
        guard look != self.look || numeric != self.numeric else { return }
        self.look = look
        self.numeric = numeric
        if frame.height != look.height {
            setFrameSize(NSSize(width: frame.width, height: look.height))
            // The scroll view gives the header its room from its height.
            tableView?.enclosingScrollView?.tile()
        }
        needsDisplay = true
    }

    package override func draw(_ dirtyRect: NSRect) {
        guard let look, let table = tableView else { return super.draw(dirtyRect) }
        look.ground.setFill()
        dirtyRect.intersection(bounds).fill()
        // The one dragged is drawn last, over the ones it passes.
        let order = table.tableColumns.indices.filter { $0 != draggedColumn } + (table.tableColumns.indices.contains(draggedColumn) ? [draggedColumn] : [])
        for index in order {
            let column = table.tableColumns[index]
            var frame = place(of: index)
            if index == draggedColumn {
                frame.origin.x += draggedDistance
                look.ground.setFill()
                frame.fill()
            }
            draw(column, in: frame, spill: draggedColumn == -1 ? spill(leftOf: index, look) : 0, look)
        }
        look.rule.setFill()
        NSRect(x: bounds.minX, y: isFlipped ? bounds.maxY - 1 : bounds.minY, width: bounds.width, height: 1).intersection(dirtyRect).fill()
    }

    /// A column's place in the header, as its cells': the first and last
    /// of an inset table stop short of where AppKit's header does.
    private func place(of index: Int) -> NSRect {
        var frame = headerRect(ofColumn: index)
        guard let table = tableView, table.numberOfRows > 0 else { return frame }
        // A group's row has no cells of its own: the last is an object's.
        let cell = table.frameOfCell(atColumn: index, row: table.numberOfRows - 1)
        guard cell.width > 0, abs(cell.width - frame.width) < 2 * ChromeSpace.page else { return frame }
        let from = convert(cell, from: table)
        frame.origin.x = from.minX
        frame.size.width = from.width
        return frame
    }

    /// What a numeric title may take of the column before it: a narrow
    /// column's "Restarts" stays whole over the empty end of "Status".
    private func spill(leftOf index: Int, _ look: ResourceHeaderLook) -> CGFloat {
        guard let table = tableView, index > 0, numeric.contains(table.tableColumns[index].identifier.rawValue) else { return 0 }
        let before = table.tableColumns[index - 1]
        guard !numeric.contains(before.identifier.rawValue) else { return 0 }
        let sorted = table.sortDescriptors.first?.key == before.identifier.rawValue
        let placed = Self.place(title: title(before, look).size(), mark: sorted ? Self.mark : 0, in: place(of: index - 1), numeric: false)
        return max(place(of: index - 1).maxX - (placed.mark ?? placed.title).maxX - Self.inset, 0)
    }

    private static let mark: CGFloat = 7

    private func title(_ column: NSTableColumn, _ look: ResourceHeaderLook) -> NSAttributedString {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        return NSAttributedString(
            string: column.title,
            attributes: [.font: NSFont.systemFont(ofSize: look.textSize, weight: .semibold), .foregroundColor: look.text, .paragraphStyle: style])
    }

    private func draw(_ column: NSTableColumn, in frame: NSRect, spill: CGFloat, _ look: ResourceHeaderLook) {
        let sorted = tableView?.sortDescriptors.first.flatMap { $0.key == column.identifier.rawValue ? $0.ascending : nil }
        let title = title(column, look)
        let placed = Self.place(title: title.size(), mark: sorted == nil ? 0 : Self.mark, in: frame, spill: spill, numeric: numeric.contains(column.identifier.rawValue))
        title.draw(with: placed.title, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        guard let sorted, let mark = placed.mark else { return }
        // A chevron: up for ascending, in the view's own direction.
        let up = sorted == isFlipped
        let path = NSBezierPath()
        path.move(to: NSPoint(x: mark.minX, y: up ? mark.maxY : mark.minY))
        path.line(to: NSPoint(x: mark.midX, y: up ? mark.minY : mark.maxY))
        path.line(to: NSPoint(x: mark.maxX, y: up ? mark.maxY : mark.minY))
        path.lineWidth = 1.5
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        look.text.setStroke()
        path.stroke()
    }

    /// Where a title and its sort mark stand in a column's header: from the
    /// left, the mark after the words; a numeric column's at the right edge,
    /// the mark before them, so the title stays over its numbers, reaching
    /// `spill` into the column before when its own is too narrow. Pure.
    package nonisolated static func place(title: CGSize, mark: CGFloat, in frame: CGRect, spill: CGFloat = 0, numeric: Bool) -> (title: CGRect, mark: CGRect?) {
        let room = frame.insetBy(dx: ChromeSpace.regular, dy: 0)
        let taken = mark > 0 ? mark + ChromeSpace.tight : 0
        let width = min(title.width.rounded(.up), max(room.width + (numeric ? spill : 0) - taken, 0))
        let x = numeric ? room.maxX - width : room.minX
        let words = CGRect(x: x, y: (frame.midY - title.height / 2).rounded(), width: width, height: title.height.rounded(.up))
        guard mark > 0 else { return (words, nil) }
        let height = mark * 4 / 7
        return (words, CGRect(x: numeric ? words.minX - taken : words.maxX + ChromeSpace.tight, y: frame.midY - height / 2, width: mark, height: height))
    }
}
