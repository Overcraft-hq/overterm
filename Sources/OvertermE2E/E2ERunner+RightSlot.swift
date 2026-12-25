#if E2E
import AppKit

/// The right slot (`RightSlot`): its card resizes by its divider, whatever
/// it shows.
extension E2ERunner {
    /// Drags the right card's left edge — the gap before it, where the
    /// divider's grab band is — `by` points left, as a hand does, and
    /// says whether the card widened by that much. With the editor, the
    /// browser and the Inbox shut before it, the press went to the shut
    /// Inbox's divider and moved nothing (`GapSplitView.mouseDown`).
    @discardableResult
    func rightSlotDrags(_ what: String, by distance: CGFloat = 80) async -> Bool {
        guard let item = app.diffItem, !item.isCollapsed, let card = item.viewController.view.superview else {
            check("\(what): the right slot is open", false)
            return false
        }
        // Opened by an animation: measured once it has its width.
        var settled = card.frame
        for _ in 0..<20 {
            await pause(0.2)
            app.split.view.layoutSubtreeIfNeeded()
            if card.frame == settled, card.frame.width >= item.minimumThickness - 1 { break }
            settled = card.frame
        }
        app.split.view.layoutSubtreeIfNeeded()
        let before = card.frame.width
        let splitView = app.split.splitView
        // The card's own margin is the gap's right half: the press lands in it.
        let x = card.frame.minX + CardColumn.margin / 2
        let start = splitView.convert(NSPoint(x: x, y: splitView.bounds.midY), to: nil)
        await queuedDrag(from: start, to: NSPoint(x: start.x - distance, y: start.y))
        app.split.view.layoutSubtreeIfNeeded()
        let widened = abs(card.frame.width - before - distance) < 3
        let columns = app.split.splitViewItems.map { item -> String in
            guard !item.isCollapsed, let frame = item.viewController.view.superview?.frame else { return "shut" }
            return "\(Int(frame.minX))+\(Int(frame.width))"
        }
        check(
            "\(what): the right card widens by its divider", widened,
            "\(before) → \(card.frame.width), the press answered by \(Self.answering(window, at: start)); columns \(columns.joined(separator: " "))")
        return widened
    }
}
#endif
