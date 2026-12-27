import AppKit
import GhosttyKit

/// Copy mode as a pane shows it (`CopyModeSession`): laid over the terminal
/// — its cursor, its selection, where the needle is, and a line that says
/// the pane is in the mode and what its keys are. The terminal under it
/// goes on; it keeps the keyboard, and hands every key here.
package final class CopyModeView: NSView {
    private unowned let pane: TerminalView
    package private(set) var session: CopyModeSession!
    /// The row last put at the top, and when: what Ghostty says of the
    /// scrollbar is a frame behind it.
    private var commanded: (row: Int, at: Double)?
    private var settling = false

    init(over pane: TerminalView) {
        self.pane = pane
        super.init(frame: pane.bounds)
        autoresizingMask = [.width, .height]
        clipsToBounds = true
        session = CopyModeSession(screen: self, cursor: pane.scrollbar.offset + pane.rowCount >= pane.scrollbar.total ? pane.cursorCell : nil)
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    package override var isFlipped: Bool { true }
    package override var mouseDownCanMoveWindow: Bool { false }

    // MARK: Keys

    /// Commands bound to Ghostty's own selection and scrolling, which would
    /// act under the mode: Copy is the mode's, the others are refused —
    /// Select All copies too.
    static let answeredCommands: Set<String> = [
        "edit.copy", "edit.selectAll", "terminal.promptPrevious", "terminal.promptNext", "terminal.scrollTop", "terminal.scrollBottom",
    ]

    /// A key pressed in the pane. None goes further.
    func key(_ event: NSEvent) {
        if session.typing != nil { return typing(event) }
        guard let key = CopyModeKey(event) else { return refuse(nil) }
        press(key)
    }

    /// A key with ⌘ or ⌃, before the menus: true when it is the mode's.
    func equivalent(_ event: NSEvent) -> Bool {
        let held = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        guard held.contains(.command) || held.contains(.control), held.isDisjoint(with: [.option]) else { return false }
        if held.contains(.command), !held.isDisjoint(with: [.control, .shift]) { return false }
        guard let key = CopyModeKey(event) else { return false }
        if session.typing != nil {
            // ⌘C and ⌘F have no say in the needle; ⌃C ends it.
            if key == .leave { session.cancelTyping() }
            changed()
            return true
        }
        press(key)
        return true
    }

    package func press(_ key: CopyModeKey) {
        if session.typing != nil { session.cancelTyping() }
        let row = session.cursor.row
        // A walk over many screens isn't drawn as it goes.
        let far = [.next, .previous, .g, .bottom, .copy, .swapEnds].contains(key)
        finish(quietly(far) { session.press(key) }, from: row)
    }

    private func typing(_ event: NSEvent) {
        let row = session.cursor.row
        guard let typed = pane.typedForCopyMode(event) else { return changed() }
        switch event.keyCode {
        case 36, 76: finish(quietly(true) { session.searchTyped() }, from: row)
        case 53:
            session.cancelTyping()
            changed()
        case 51:
            session.deleteTyped()
            changed()
        default:
            self.typed(typed)
        }
    }

    /// Text typed outside a key too: the emoji picker, dictation.
    func typed(_ text: String) {
        guard session.typing != nil else { return refuse(nil) }
        // A function key's own characters are no text.
        session.type(text.filter { $0.unicodeScalars.allSatisfy { !(0xF700...0xF8FF).contains($0.value) && $0.value >= 0x20 && $0.value != 0x7F } })
        changed()
    }

    private func finish(_ outcome: CopyModeSession.Outcome, from row: Int) {
        switch outcome {
        case .stayed: break
        case .refused: NSSound.beep()
        case .copied(let text):
            if let pasteboard = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) {
                // As Ghostty's own copy: kept out of clipboard histories where the pane's copies are secret.
                let host = window?.windowController as? TerminalWindowHost
                PasteboardMarks.write(text, secret: host?.copiesAreSensitive(from: pane) ?? false, to: pasteboard)
            }
            return pane.leaveCopyMode()
        case .left: return pane.leaveCopyMode()
        }
        changed()
        if session.cursor.row != row { speakLine() }
    }

    private func quietly<T>(_ quiet: Bool, _ work: () -> T) -> T {
        guard quiet, let surface = pane.surface, !pane.isHidden else { return work() }
        ghostty_surface_set_occlusion(surface, false)
        defer { ghostty_surface_set_occlusion(surface, true) }
        return work()
    }

    /// Something the mode doesn't do, said on its line.
    func refuse(_ why: String?) {
        NSSound.beep()
        refusal = why
        needsDisplay = true
    }
    private var refusal: String?

    /// The line stood on, for VoiceOver — scrubbed as the pane's text is.
    private func speakLine() {
        guard NSWorkspace.shared.isVoiceOverEnabled, let line = session.cursorLine, let text = TerminalView.accessibilityText(pane, line) else { return }
        announce(text)
    }

    func announce(_ text: String) {
        NSAccessibility.post(
            element: window ?? self, notification: .announcementRequested,
            userInfo: [.announcement: text, .priority: NSAccessibilityPriorityLevel.high.rawValue])
    }

    private func changed() {
        refusal = nil
        needsDisplay = true
        if session.hasSelection { NSAccessibility.post(element: pane, notification: .selectedTextChanged) }
    }

    /// What is selected, and where it begins in the pane.
    var selection: (text: String, origin: CGPoint)? {
        guard session.hasSelection else { return nil }
        let text = session.selectedText()
        guard !text.isEmpty else { return nil }
        let row = session.rowsInView.first { session.selected(in: $0) != nil }
        guard let row, let columns = session.selected(in: row) else { return (text, .zero) }
        return (text, cells(columns, on: row).origin)
    }

    // MARK: Under it

    /// Ghostty said the pane scrolled: the output came, or the last screen settled.
    func paneScrolled() {
        guard !settling else { return }
        settling = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.settling = false
            guard self.pane.copyMode === self else { return }
            self.session.settle()
            self.needsDisplay = true
        }
    }

    package override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        if session != nil { paneScrolled() }
    }

    // MARK: The mouse

    private func cell(at event: NSEvent) -> (row: Int, column: Int) {
        let point = convert(event.locationInWindow, from: nil)
        let origin = gridOrigin
        let cell = pane.cellSize
        guard cell.width > 0, cell.height > 0 else { return (0, 0) }
        return (Int(((point.y - origin.y) / cell.height).rounded(.down)), Int(((point.x - origin.x) / cell.width).rounded(.down)))
    }

    package override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(pane)
        let at = cell(at: event)
        session.point(row: at.row, column: at.column, dragging: event.modifierFlags.contains(.shift))
        changed()
    }
    package override func mouseDragged(with event: NSEvent) {
        let at = cell(at: event)
        session.point(row: at.row, column: at.column, dragging: true)
        changed()
    }
    package override func mouseUp(with event: NSEvent) {}
    package override func rightMouseDown(with event: NSEvent) {
        if let menu = TerminalView.contextMenu(pane) { NSMenu.popUpContextMenu(menu, with: event, for: pane) }
    }
    package override func otherMouseDown(with event: NSEvent) {}
    package override func otherMouseUp(with event: NSEvent) {}

    private var wheel: CGFloat = 0
    package override func scrollWheel(with event: NSEvent) {
        wheel += event.hasPreciseScrollingDeltas ? event.scrollingDeltaY / max(pane.cellSize.height, 1) : event.scrollingDeltaY
        let lines = Int(wheel)
        guard lines != 0 else { return }
        wheel -= CGFloat(lines)
        session.wheel(by: -lines)
        changed()
    }

    // MARK: Drawing

    /// Where the grid's first cell is.
    private var gridOrigin: CGPoint { pane.gridOrigin }

    private func cells(_ columns: Range<Int>, on row: Int) -> NSRect {
        let cell = pane.cellSize
        let origin = gridOrigin
        return NSRect(
            x: origin.x + CGFloat(columns.lowerBound) * cell.width, y: origin.y + CGFloat(row - session.viewTop) * cell.height,
            width: CGFloat(columns.count) * cell.width, height: cell.height)
    }

    /// Where the cursor is drawn: the scenario's.
    package var cursorFrame: NSRect { cells(session.cursorColumns, on: session.cursor.row) }

    package override func draw(_ dirtyRect: NSRect) {
        let text = GhosttyRuntime.shared.foregroundColor
        for row in session.rowsInView {
            NSColor.systemYellow.withAlphaComponent(0.32).setFill()
            for match in session.matches(in: row) { cells(match, on: row).fill(using: .sourceOver) }
            if let selected = session.selected(in: row) {
                NSColor.systemBlue.withAlphaComponent(0.38).setFill()
                cells(selected, on: row).fill(using: .sourceOver)
            }
        }
        if session.rowsInView.contains(session.cursor.row) {
            text.withAlphaComponent(0.28).setFill()
            cursorFrame.fill(using: .sourceOver)
            text.setStroke()
            let outline = NSBezierPath(rect: cursorFrame.insetBy(dx: 0.5, dy: 0.5))
            outline.lineWidth = 1
            outline.stroke()
        }
        drawLine()
    }

    /// What the line says, longest first: the first that fits is drawn.
    package var lines: [String] {
        if let typing = session.typing {
            let needle = "\(typing.forward ? "/" : "?")\(typing.needle)\(pane.composing)▏"
            return ["\(needle)   ↩ search · esc cancel", needle]
        }
        let title = "Copy Mode"
        if let said = refusal ?? session.said { return ["\(title) · \(said)", said, title] }
        if session.hasSelection {
            let rows = session.selectedRowCount
            let count = rows == 1 ? "1 line" : "\(rows) lines"
            return ["\(title) · \(count) · y copy · o other end · esc leave", "\(title) · y copy · esc leave", title]
        }
        return ["\(title) · v select · V lines · / search · esc leave", "\(title) · v select · esc leave", title]
    }

    private func drawLine() {
        let font = NSFont.systemFont(ofSize: 11, weight: .medium)
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: GhosttyRuntime.shared.backgroundColor]
        let room = bounds.width - 32
        let choices = lines
        guard let words = choices.first(where: { ($0 as NSString).size(withAttributes: attributes).width <= room }) ?? choices.last else { return }
        let size = (words as NSString).size(withAttributes: attributes)
        let width = min(ceil(size.width), max(room, 0)) + 16
        var pill = NSRect(x: bounds.maxX - width - 8, y: 8, width: width, height: ceil(size.height) + 8)
        // Out of the cursor's way.
        if pill.insetBy(dx: -8, dy: -8).intersects(cursorFrame) { pill.origin.y = bounds.maxY - pill.height - 8 }
        GhosttyRuntime.shared.foregroundColor.setFill()
        NSBezierPath(roundedRect: pill, xRadius: 6, yRadius: 6).fill()
        let style = NSMutableParagraphStyle()
        // A long needle shows its end, where it is typed.
        style.lineBreakMode = session.typing != nil ? .byTruncatingHead : .byTruncatingTail
        (words as NSString).draw(
            with: pill.insetBy(dx: 8, dy: 4), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
            attributes: attributes.merging([.paragraphStyle: style]) { $1 })
    }
}

extension CopyModeKey {
    init?(_ event: NSEvent) {
        let held = event.modifierFlags
        // ⌥ makes other characters on most layouts, and some keys need it.
        self.init(
            keyCode: event.keyCode, characters: event.characters ?? "", ignoringModifiers: event.charactersIgnoringModifiers ?? "",
            control: held.contains(.control), command: held.contains(.command))
    }
}

// MARK: - The pane as copy mode reads it

extension CopyModeView: CopyModeScreen {
    package var copyGrid: (columns: Int, rows: Int) { pane.gridSize }

    package var copyScrollbar: (total: Int, offset: Int) {
        let bar = pane.scrollbar
        // Said before the last scroll was, or too soon after to be about it.
        if let commanded, bar.at < commanded.at + 0.04 {
            return (bar.total, min(commanded.row, max(bar.total - pane.gridSize.rows, 0)))
        }
        return (bar.total, bar.offset)
    }

    package func copyRows() -> [CopyRow] { pane.gridRows() }

    package func copyScroll(toRow row: Int) {
        commanded = (row, ProcessInfo.processInfo.systemUptime)
        pane.perform(binding: "scroll_to_row:\(max(row, 0))")
    }

    package func copyContains(_ needle: String, matchingCase: Bool) -> Bool {
        pane.scrollbackText?.range(of: needle, options: matchingCase ? [] : .caseInsensitive) != nil
    }
}

extension TerminalView {
    /// Copy mode on; false where there is nothing to be over.
    @discardableResult
    package func enterCopyMode() -> Bool {
        guard copyMode == nil, !isSuspended, surface != nil, gridSize.rows > 1, gridSize.columns > 1 else { return copyMode != nil }
        if hasMarkedText() { unmarkText() }
        let view = CopyModeView(over: self)
        addSubview(view)
        copyMode = view
        onCopyMode?()
        view.announce("Copy mode")
        return true
    }

    /// Back to the shell, the view where it was.
    package func leaveCopyMode() {
        guard let view = copyMode else { return }
        if hasMarkedText() { unmarkText() }
        view.session.restore()
        view.announce("Copy mode off")
        copyMode = nil
        view.removeFromSuperview()
        onCopyMode?()
    }

    package var gridSize: (columns: Int, rows: Int) {
        guard let surface else { return (0, 0) }
        let size = ghostty_surface_size(surface)
        return (Int(size.columns), Int(size.rows))
    }

    /// The program's cursor, by its cell on the last screen.
    var cursorCell: (row: Int, column: Int)? {
        guard let point = imePoint, cellSize.width > 0, cellSize.height > 0 else { return nil }
        let origin = gridOrigin
        return (
            max(Int(((point.y - origin.y) / cellSize.height).rounded()) - 1, 0),
            max(Int(((point.x - origin.x) / cellSize.width).rounded(.down)), 0)
        )
    }

    /// Where the input method's window goes: the middle of the cursor's
    /// cell across, its foot down.
    private var imePoint: CGPoint? {
        guard let surface else { return nil }
        var x = 0.0, y = 0.0, width = 0.0, height = 0.0
        ghostty_surface_ime_point(surface, &x, &y, &width, &height)
        return CGPoint(x: x, y: y)
    }

    /// Where the grid's first cell is: the padding, which libghostty has no
    /// word for. Across, it says where a text read begins; down, it is what
    /// is left of the cursor's foot over whole cells.
    var gridOrigin: CGPoint {
        let cell = cellSize
        guard cell.width > 0, cell.height > 0, let point = imePoint else { return .zero }
        let grid = gridSize
        func padding(_ remainder: CGFloat, _ cell: CGFloat, _ left: CGFloat) -> CGFloat {
            // The one of remainder, remainder + a cell… nearest the middle of what is left over.
            let whole = ((left / 2 - remainder) / cell).rounded()
            return remainder + max(whole, 0) * cell
        }
        let x = (point.x - cell.width / 2).truncatingRemainder(dividingBy: cell.width)
        let y = point.y.truncatingRemainder(dividingBy: cell.height)
        return CGPoint(
            x: padding(x, cell.width, bounds.width - CGFloat(grid.columns) * cell.width),
            y: padding(y, cell.height, bounds.height - CGFloat(grid.rows) * cell.height))
    }

    /// The rows on screen, and which of them wrap into the next: read whole
    /// — where a wrapped line comes as one — and, when there are such lines,
    /// a row at a time to see where they were cut.
    func gridRows() -> [CopyRow] {
        let grid = gridSize
        guard grid.rows > 0, grid.columns > 0 else { return [] }
        var lines = (gridText(rows: 0...grid.rows - 1, columns: grid.columns) ?? "").components(separatedBy: "\n")
        if lines.count >= grid.rows { return lines.prefix(grid.rows).map { CopyRow($0) } }
        let rows = (0..<grid.rows).map { gridText(rows: $0...$0, columns: grid.columns) ?? "" }
        lines.reverse()
        var line = lines.popLast() ?? ""
        return rows.map { row in
            let trimmed = row.hasSuffix("\n") ? String(row.dropLast()) : row
            guard line.hasPrefix(trimmed), line.count > trimmed.count, !trimmed.isEmpty else {
                line = lines.popLast() ?? ""
                return CopyRow(trimmed)
            }
            line.removeFirst(trimmed.count)
            return CopyRow(trimmed, wraps: true)
        }
    }

    private func gridText(rows: ClosedRange<Int>, columns: Int) -> String? {
        guard let surface else { return nil }
        let selection = ghostty_selection_s(
            top_left: ghostty_point_s(tag: GHOSTTY_POINT_VIEWPORT, coord: GHOSTTY_POINT_COORD_EXACT, x: 0, y: UInt32(rows.lowerBound)),
            bottom_right: ghostty_point_s(
                tag: GHOSTTY_POINT_VIEWPORT, coord: GHOSTTY_POINT_COORD_EXACT, x: UInt32(columns - 1), y: UInt32(rows.upperBound)),
            rectangle: false)
        var text = ghostty_text_s()
        guard ghostty_surface_read_text(surface, selection, &text) else { return nil }
        defer { ghostty_surface_free_text(surface, &text) }
        guard let bytes = text.text else { return "" }
        return String(decoding: UnsafeRawBufferPointer(start: bytes, count: Int(text.text_len)), as: UTF8.self)
    }
}
