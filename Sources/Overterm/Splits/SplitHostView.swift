import AppKit
import SwiftUI

/// One tab's panes, laid out from its SplitTree: each pane a TerminalView,
/// 1 pt dividers (the view's own background shows through the gaps) that
/// can be grabbed a few points either side, and the panes without the
/// keyboard dimmed so the focused one stands out.
@MainActor
package final class SplitHostView: NSView {
    package static let dividerThickness: CGFloat = 1
    /// The bar across the top of every pane (`PaneHeaderView`).
    /// Settings ▸ Appearance ▸ Density moves it (ChromeMetrics); 38 by default.
    package static var headerHeight: CGFloat { ChromeMetrics.paneHeaderHeight }
    /// Presentation mode (⇧⌃⌘P) hides every pane's header.
    package nonisolated(unsafe) static var presenting = false
    /// Settings ▸ Appearance ▸ Pane headers: "Only when a tab is split".
    package static var headersOnlyWhenSplit: Bool { Settings.shared.string("appearance.paneHeaders") == "whenSplit" }
    /// "On hover": the terminal has the whole pane, and its header comes over
    /// its top while the pointer is there — or stays, taking its room, while
    /// it holds something that must be read (`PaneHeaderNeed`).
    package static var headersOnHover: Bool { Settings.shared.string("appearance.paneHeaders") == "hover" }
    /// How far from the 1 pt line a divider can still be grabbed.
    private static let grab: CGFloat = 4

    package private(set) var tree: SplitTree<TerminalView>?
    package private(set) var focused: TerminalView?
    /// Shown alone, filling the tab (toggle_split_zoom).
    package private(set) var zoomed: TerminalView?
    /// A divider was dragged: the split at `path` wants `ratio`.
    package var onRatioChange: (([Bool], Double) -> Void)?

    /// Tab peek scales the whole host into a card with a layer transform:
    /// pixels move, no frame changes, so no surface is resized and nothing
    /// reflows. AppKit resets a layer-backed view's transform whenever it
    /// syncs the layer to the view's geometry — it had silently undone the
    /// scale on every host but the first — so the host owns it and puts it
    /// back after each layout.
    package var peekTransform = CATransform3DIdentity {
        didSet { layer?.transform = peekTransform }
    }

    private func restorePeekTransform() {
        guard let layer, !CATransform3DEqualToTransform(layer.transform, peekTransform) else { return }
        // Not mid-flight: the settling animation owns the transform until it
        // lands, and this would snap it to the end.
        guard layer.animation(forKey: "transform") == nil else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.transform = peekTransform
        CATransaction.commit()
    }

    /// Makes a pane's header. The host frames it and nothing more: what
    /// goes in it needs the tab, its group and the window's actions, none
    /// of which a view over TerminalViews should know about.
    package var makeHeader: ((TerminalView) -> NSView)?
    /// The same for the scroll map down a pane's right edge. A view of its
    /// own rather than part of the header: one covering the whole pane
    /// would sit between the terminal and the mouse.
    package var makeScrollMap: ((TerminalView) -> NSView)?
    /// And the ring around a failed command's output, which covers the
    /// grid and takes no clicks.
    package var makeBlockFrame: ((TerminalView) -> NSView)?

    private var dividers: [SplitTree<TerminalView>.Divider] = []
    private var headers: [ObjectIdentifier: NSView] = [:]
    private var maps: [ObjectIdentifier: NSView] = [:]
    private var frames: [ObjectIdentifier: NSView] = [:]
    private var dims: [ObjectIdentifier: NSView] = [:]
    /// What each header has to say, as it last told the host.
    private var needs: [ObjectIdentifier: PaneHeaderNeed] = [:]
    /// The pane whose top the pointer is at, with headers on hover.
    private var hoveredPane: ObjectIdentifier?
    private var headerTracking: NSTrackingArea?
    /// The frame round a pane Mirror Keys types into (TERM-N8).
    private var mirrorFrames: [ObjectIdentifier: NSView] = [:]
    private var visible = true
    /// Scaled into a tab peek card, which draws a header of its own: ours
    /// would be a second one, at a size nobody can read.
    private var previewing = false
    /// Over the panes without the keyboard; Settings can change it.
    package var dimColor: NSColor {
        didSet { dims.values.forEach { $0.layer?.backgroundColor = dimColor.cgColor } }
    }

    /// Between the panes, where the terminal's background shows through.
    package var dividerColor: NSColor {
        didSet { layer?.backgroundColor = dividerColor.cgColor }
    }

    package init(dividerColor: NSColor, dimColor: NSColor) {
        self.dimColor = dimColor
        self.dividerColor = dividerColor
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = dividerColor.cgColor
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    package override var isFlipped: Bool { true }
    /// A divider is grabbed on the first click, in a background window too
    /// (as NSSplitView's are); without this the click only activated it.
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    package func update(tree: SplitTree<TerminalView>, focused: TerminalView?, zoomed: TerminalView?) {
        self.tree = tree
        self.focused = focused
        self.zoomed = zoomed.flatMap { tree.contains($0) ? $0 : nil }
        let panes = tree.leaves
        for pane in panes where pane.superview !== self {
            pane.translatesAutoresizingMaskIntoConstraints = true
            addSubview(pane, positioned: .below, relativeTo: nil)
        }
        for case let pane as TerminalView in subviews where !panes.contains(where: { $0 === pane }) {
            pane.removeFromSuperview()
        }
        for (id, dim) in dims where !panes.contains(where: { ObjectIdentifier($0) == id }) {
            dim.removeFromSuperview()
            dims[id] = nil
        }
        for (id, header) in headers where !panes.contains(where: { ObjectIdentifier($0) == id }) {
            header.removeFromSuperview()
            headers[id] = nil
            needs[id] = nil
        }
        for (id, map) in maps where !panes.contains(where: { ObjectIdentifier($0) == id }) {
            map.removeFromSuperview()
            maps[id] = nil
        }
        for (id, frame) in frames where !panes.contains(where: { ObjectIdentifier($0) == id }) {
            frame.removeFromSuperview()
            frames[id] = nil
        }
        for (id, frame) in mirrorFrames where !panes.contains(where: { ObjectIdentifier($0) == id }) {
            frame.removeFromSuperview()
            mirrorFrames[id] = nil
        }
        applyVisibility()
        needsLayout = true
        layoutSubtreeIfNeeded()
        restorePeekTransform()
    }

    /// The tab shown or hidden; hidden panes are occluded (libghostty stops
    /// rendering them).
    package func setVisible(_ visible: Bool) {
        self.visible = visible
        previewing = false
        isHidden = !visible
        if visible { needsLayout = true }
        applyVisibility()
    }

    /// Shown for tab peek without waking the renderer: the peek draws these
    /// panes itself, at its own cadence.
    package func setPreviewing(_ previewing: Bool) {
        visible = previewing
        self.previewing = previewing
        isHidden = !previewing
        headers.values.forEach { $0.isHidden = previewing }
        maps.values.forEach { $0.isHidden = previewing }
        frames.values.forEach { $0.isHidden = previewing }
        if previewing { mirrorFrames.values.forEach { $0.isHidden = true } } else { needsLayout = true }
        for pane in tree?.leaves ?? [] {
            pane.setPreviewing(previewing && (zoomed == nil || pane === zoomed))
        }
    }

    private func applyVisibility() {
        for pane in tree?.leaves ?? [] {
            pane.setVisible(visible && (zoomed == nil || pane === zoomed))
        }
    }

    package override func layout() {
        super.layout()
        // The panes moved: the translucent window's ground follows them.
        defer { window?.groundChanged() }
        guard let tree else { return }
        if let zoomed {
            place(zoomed, in: bounds, header: true)
            dividers = []
            dims.values.forEach { $0.isHidden = true }
            for (id, header) in headers { header.isHidden = previewing || id != ObjectIdentifier(zoomed) }
            for (id, map) in maps { map.isHidden = previewing || id != ObjectIdentifier(zoomed) }
            for (id, frame) in frames { frame.isHidden = previewing || id != ObjectIdentifier(zoomed) }
            for (id, frame) in mirrorFrames where id != ObjectIdentifier(zoomed) { frame.isHidden = true }
            placeMirrorFrame(zoomed, in: bounds)
        } else {
            let (panes, dividers) = tree.layout(in: bounds, divider: Self.dividerThickness)
            self.dividers = dividers
            let dimming = panes.count > 1
            // Settings ▸ Appearance ▸ Pane headers: a lone pane can go without.
            let headed = !Self.presenting && (panes.count > 1 || !Self.headersOnlyWhenSplit)
            for (pane, rect) in panes {
                place(pane, in: rect, header: headed)
                let dim = dimView(for: pane)
                dim.frame = rect
                dim.isHidden = !dimming || pane === focused
                placeMirrorFrame(pane, in: rect)
            }
        }
        window?.invalidateCursorRects(for: self)
        restorePeekTransform()
    }

    /// After layout, before display — AppKit writes the layer's geometry
    /// from the view's between the two, which is where the scale was lost.
    package override func viewWillDraw() {
        super.viewWillDraw()
        restorePeekTransform()
    }

    /// The pane's header across the top of its rect, the terminal under it.
    /// The terminal is the one that shrinks — the header is chrome, and a
    /// pane's share of the tab should not depend on whether it has one.
    private func place(_ pane: TerminalView, in rect: CGRect, header headed: Bool) {
        guard let header = headerView(for: pane) else {
            pane.frame = rect
            return
        }
        let floats = floats(pane)
        let height = headed && !floats ? Self.headerHeight : 0
        header.isHidden = previewing || !headed
        header.frame = CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: headed ? Self.headerHeight : 0)
        showHeader(header, of: pane)
        let body = CGRect(
            x: rect.minX, y: rect.minY + height,
            width: rect.width, height: max(rect.height - height, 0))
        pane.frame = body
        // Over the terminal's right edge, not beside it — the map is for
        // while you scroll, and insetting the grid for it would cost every
        // pane two columns forever.
        if let frame = chrome(for: pane, in: &frames, make: makeBlockFrame) {
            frame.isHidden = previewing
            frame.frame = body
        }
        if let map = mapView(for: pane) {
            map.isHidden = previewing
            map.frame = CGRect(
                x: body.maxX - ScrollMapView.width, y: body.minY, width: ScrollMapView.width, height: body.height)
        }
    }

    private func mapView(for pane: TerminalView) -> NSView? {
        chrome(for: pane, in: &maps, make: makeScrollMap)
    }

    /// A piece of chrome over a pane, made once and kept with it.
    private func chrome(
        for pane: TerminalView, in store: inout [ObjectIdentifier: NSView], make: ((TerminalView) -> NSView)?
    ) -> NSView? {
        if let existing = store[ObjectIdentifier(pane)] { return existing }
        guard let view = make?(pane) else { return nil }
        view.translatesAutoresizingMaskIntoConstraints = true
        addSubview(view, positioned: .above, relativeTo: pane)
        store[ObjectIdentifier(pane)] = view
        return view
    }

    private func headerView(for pane: TerminalView) -> NSView? {
        if let header = headers[ObjectIdentifier(pane)] { return header }
        guard let header = makeHeader?(pane) else { return nil }
        header.translatesAutoresizingMaskIntoConstraints = true
        addSubview(header, positioned: .above, relativeTo: pane)
        headers[ObjectIdentifier(pane)] = header
        return header
    }

    /// Mirror Keys' colour: its frames and the header's label.
    package static let mirrorColor = NSColor.systemPurple
    package static var mirrorSwiftUIColor: Color { Color(nsColor: mirrorColor) }

    /// A mirrored pane's frame over its whole rect, header too; none else.
    private func placeMirrorFrame(_ pane: TerminalView, in rect: CGRect) {
        guard pane.isMirrored, !previewing else {
            mirrorFrames[ObjectIdentifier(pane)]?.isHidden = true
            return
        }
        let frame: NSView
        if let existing = mirrorFrames[ObjectIdentifier(pane)] {
            frame = existing
        } else {
            frame = PassThroughView()
            frame.wantsLayer = true
            frame.layer?.borderWidth = 2
            frame.layer?.borderColor = Self.mirrorColor.cgColor
            frame.setAccessibilityElement(true)
            frame.setAccessibilityRole(.group)
            frame.setAccessibilityLabel("Mirroring keys")
            addSubview(frame, positioned: .above, relativeTo: nil)
            mirrorFrames[ObjectIdentifier(pane)] = frame
        }
        frame.isHidden = false
        frame.frame = rect
    }

    /// How many panes show Mirror Keys' frame — for the E2E scenario.
    package var mirrorFramedPanes: Int { mirrorFrames.values.count { !$0.isHidden } }

    // MARK: Headers on hover

    /// `pane`'s header takes no room now: it comes over the terminal.
    private func floats(_ pane: TerminalView) -> Bool {
        Self.headersOnHover && needs[ObjectIdentifier(pane)] != .stays
    }

    /// Clear, never hidden: a hidden one leaves accessibility and stops
    /// saying what it needs.
    private func showHeader(_ header: NSView, of pane: TerminalView) {
        let id = ObjectIdentifier(pane)
        let shown = !floats(pane) || hoveredPane == id || needs[id] == .shows
        // Over the scroll map and the failed command's ring, made after it.
        if shown, floats(pane), header.alphaValue == 0 { addSubview(header, positioned: .above, relativeTo: nil) }
        header.alphaValue = shown ? 1 : 0
    }

    /// Whether `pane`'s header can be seen now.
    package func showsHeader(of pane: TerminalView) -> Bool {
        guard let header = header(of: pane) else { return false }
        return !header.isHidden && header.alphaValue > 0
    }

    package func setNeed(_ need: PaneHeaderNeed, of pane: TerminalView) {
        let id = ObjectIdentifier(pane)
        guard needs[id] ?? .nothing != need else { return }
        needs[id] = need
        if Self.headersOnHover { needsLayout = true }
    }

    package override func updateTrackingAreas() {
        super.updateTrackingAreas()
        guard headerTracking == nil else { return }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self)
        addTrackingArea(area)
        headerTracking = area
    }

    package override func mouseMoved(with event: NSEvent) { pointerMoved(to: convert(event.locationInWindow, from: nil)) }
    package override func mouseEntered(with event: NSEvent) { pointerMoved(to: convert(event.locationInWindow, from: nil)) }
    package override func mouseExited(with event: NSEvent) { pointerMoved(to: nil) }

    /// The pointer is at `point`, or has left.
    package func pointerMoved(to point: CGPoint?) {
        var over: ObjectIdentifier?
        if Self.headersOnHover, let point {
            over = headers.first { !$0.value.isHidden && $0.value.frame.contains(point) }?.key
        }
        guard over != hoveredPane else { return }
        hoveredPane = over
        for pane in tree?.leaves ?? [] {
            if let header = header(of: pane) { showHeader(header, of: pane) }
        }
    }

    /// How many panes are dimmed — for the E2E scenario, which cannot tell
    /// a dim from a header by class alone.
    package var dimmedPanes: Int { dims.values.count { !$0.isHidden } }

    /// A pane's header, if it has been made.
    package func header(of pane: TerminalView) -> NSView? { headers[ObjectIdentifier(pane)] }

    private func dimView(for pane: TerminalView) -> NSView {
        if let dim = dims[ObjectIdentifier(pane)] { return dim }
        let dim = PassThroughView()
        dim.wantsLayer = true
        dim.layer?.backgroundColor = dimColor.cgColor
        addSubview(dim, positioned: .above, relativeTo: nil)
        dims[ObjectIdentifier(pane)] = dim
        return dim
    }

    // MARK: Dragging dividers

    private func grabRect(_ divider: SplitTree<TerminalView>.Divider) -> CGRect {
        divider.axis == .horizontal ? divider.rect.insetBy(dx: -Self.grab, dy: 0) : divider.rect.insetBy(dx: 0, dy: -Self.grab)
    }

    private func divider(at point: NSPoint) -> SplitTree<TerminalView>.Divider? {
        // Innermost last in layout order; prefer it where zones overlap.
        dividers.last { grabRect($0).contains(point) }
    }

    package override func hitTest(_ point: NSPoint) -> NSView? {
        let local = convert(point, from: superview)
        if !isHidden, divider(at: local) != nil { return self }
        let hit = super.hitTest(point)
        // A header nobody sees takes no press from the terminal under it.
        if let hit, let clear = headers.first(where: { $0.value.alphaValue == 0 && hit.isDescendant(of: $0.value) }),
            let pane = tree?.leaves.first(where: { ObjectIdentifier($0) == clear.key })
        {
            return pane.hitTest(local) ?? hit
        }
        return hit
    }

    package override func resetCursorRects() {
        for divider in dividers {
            addCursorRect(grabRect(divider), cursor: divider.axis == .horizontal ? .resizeLeftRight : .resizeUpDown)
        }
    }

    /// Tracks the drag itself, as NSSplitView does: the pointer soon
    /// leaves the grab zone, and the drag must stay with the divider.
    package override func mouseDown(with event: NSEvent) {
        let down = convert(event.locationInWindow, from: nil)
        guard let dragging = divider(at: down), let window else { return }
        // Where on the grab zone it was taken: the divider keeps that
        // distance from the pointer instead of jumping onto it.
        let grabbed = dragging.axis == .horizontal ? down.x - dragging.rect.minX : down.y - dragging.rect.minY
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let point = convert(next.locationInWindow, from: nil)
            let box = dragging.container
            let ratio =
                dragging.axis == .horizontal
                ? (point.x - grabbed - box.minX) / max(box.width - Self.dividerThickness, 1)
                : (point.y - grabbed - box.minY) / max(box.height - Self.dividerThickness, 1)
            onRatioChange?(dragging.path, Double(ratio))
        }
    }
}

/// Draws, never takes a click: the dim over unfocused panes.
private final class PassThroughView: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// What a pane's header has to say while headers show on hover.
package enum PaneHeaderNeed: Int, Comparable, Sendable {
    case nothing
    /// Something passing — what a key just did, a clipboard request: the
    /// header comes over the terminal for as long as it is said, and
    /// nothing in the pane reflows for it.
    case shows
    /// A warning or a chip — production, a lock, a sandbox: the header
    /// stays, in its own room, hiding no line of the terminal.
    case stays

    package static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }
}
