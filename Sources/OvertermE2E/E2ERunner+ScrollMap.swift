#if E2E
import AppKit

/// The scroll map dragged and its marks said (TERM-U7), in the `blocks`
/// scenario: a drag to the top and to the bottom moves the real viewport
/// there, steps asked before libghostty answers counted once; a click on
/// the failure's mark puts its command at the top; the mark says the
/// command and its exit.
extension E2ERunner {
    func scrollMapChecks(_ pane: TerminalView, blocks: PaneBlocks, bad: CommandBlock) async {
        // What the map's own closure does with the rows it is given.
        func press(_ fraction: Double, dragging: Bool, tolerance: Double = 0) {
            let lines = blocks.mapScroll(toFraction: fraction, dragging: dragging, tolerance: tolerance)
            if lines != 0 { pane.perform(binding: "scroll_page_lines:\(lines)") }
        }
        let bottom = blocks.ledger.lastOffset
        check("the map's pane has scrollback to drag through", bottom > 0, "total \(blocks.ledger.total) rows \(blocks.ledger.rows)")

        // A drag in several steps, none waited for: the last one wins.
        press(0.6, dragging: true)
        press(0.3, dragging: true)
        press(0, dragging: true)
        blocks.mapScrollEnded()
        check(
            "a drag up the map takes the viewport to the top",
            await eventually(5) {
                pane.drawNow()
                return blocks.ledger.offset == 0
            }, "offset \(blocks.ledger.offset)")
        press(0.2, dragging: true)
        press(1, dragging: true)
        blocks.mapScrollEnded()
        check(
            "and down it to the bottom",
            await eventually(5) {
                pane.drawNow()
                return blocks.ledger.offset == blocks.ledger.lastOffset
            }, "offset \(blocks.ledger.offset) of \(blocks.ledger.lastOffset)")

        // A click near the failure's mark: its command at the top.
        guard let mark = blocks.ledger.blocks.first(where: { $0.id == bad.id }), let place = blocks.ledger.position(of: mark) else {
            return check("the failure has a mark", false)
        }
        press(Swift.max(0, place.lowerBound - 0.004), dragging: false, tolerance: 0.01)
        blocks.mapScrollEnded()
        let target = blocks.ledger.offset(top: mark.startRow)
        check(
            "a click on a mark goes to its command",
            await eventually(5) {
                pane.drawNow()
                return blocks.ledger.offset == target
            }, "offset \(blocks.ledger.offset), its first row \(mark.startRow) → \(target)")
        check(
            "the mark says its command and how it went", mark.mapLabel.contains("exit 3") && mark.mapLabel.hasPrefix("sh -c"),
            mark.mapLabel)
        pane.perform(binding: "scroll_to_bottom")
        _ = await eventually(5) {
            pane.drawNow()
            return blocks.ledger.offset == blocks.ledger.lastOffset
        }
    }
}
#endif
