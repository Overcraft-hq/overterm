import AppKit

/// A window's panes' command records. A pane is known by its address, and
/// a closed one's is soon a new pane's: an entry counts only while it is
/// still the same pane, or the new one would take over what the old one
/// was running.
@MainActor
package struct PaneLedgers {
    private struct Entry {
        weak var pane: NSView?
        var blocks: PaneBlocks
    }

    private var entries: [ObjectIdentifier: Entry] = [:]

    package init() {}

    package var count: Int { entries.count }

    package subscript(pane: NSView) -> PaneBlocks? {
        get { entries[ObjectIdentifier(pane)].flatMap { $0.pane === pane ? $0.blocks : nil } }
        set {
            // Those whose pane went without being removed go too.
            entries = entries.filter { $0.value.pane != nil }
            entries[ObjectIdentifier(pane)] = newValue.map { Entry(pane: pane, blocks: $0) }
        }
    }

    @discardableResult
    package mutating func remove(_ pane: NSView) -> PaneBlocks? {
        let blocks = self[pane]
        entries[ObjectIdentifier(pane)] = nil
        return blocks
    }
}
