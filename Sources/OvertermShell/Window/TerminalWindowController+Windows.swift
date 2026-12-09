import AppKit

/// More than one window (TERM-G3): File ▸ New Window, and what a window
/// asks of the others.
extension TerminalWindowController {
    /// The window holding tab `id`: this one when it is its own, else the
    /// window listing it, else this one.
    package func holder(of id: Tab.ID) -> TerminalWindowController {
        if store.tabs.contains(where: { $0.id == id }) { return self }
        return WindowList.owner(ofTab: id) ?? self
    }

    /// A new window beside `front`: a tab in the folder a new tab of the
    /// front window's would open in (Settings ▸ General), cascaded from it,
    /// saved with the others. Its tab joins no island: an island is a
    /// window's.
    @discardableResult
    package static func openWindow(beside front: TerminalWindowController?) -> TerminalWindowController {
        let controller = TerminalWindowController()
        controller.newTab(from: front?.store.selected?.terminal)
        controller.cascade(from: front)
        controller.autosaveSession()
        controller.showWindow(nil)
        return controller
    }

    /// Placed down and right of `front`'s window, at its size, the way
    /// macOS places a document's second window.
    package func cascade(from front: TerminalWindowController?) {
        guard let window, let frame = front?.window?.frame else { return }
        let area = (front?.window?.screen ?? NSScreen.main)?.visibleFrame
        window.setFrame(Self.cascaded(frame, within: area), display: false)
    }

    /// `frame` moved 24 pt right and down — back to the area's top left
    /// when that would leave it. A frame that fills the area (a small
    /// screen's) is made a step smaller first: at its full size every
    /// place it could go was the front window's own, so the new window
    /// opened exactly on top of it. Pure.
    package nonisolated static func cascaded(_ frame: NSRect, within area: NSRect?, step: CGFloat = 24) -> NSRect {
        guard let area else { return frame.offsetBy(dx: step, dy: -step) }
        let width = min(frame.width, max(area.width - step, step))
        let height = min(frame.height, max(area.height - step, step))
        var next = NSRect(x: frame.minX + step, y: frame.maxY - step - height, width: width, height: height)
        if next.maxX > area.maxX || next.minY < area.minY || next.maxY > area.maxY || next.minX < area.minX {
            next.origin = NSPoint(x: area.minX, y: area.maxY - next.height)
        }
        return next
    }
}
