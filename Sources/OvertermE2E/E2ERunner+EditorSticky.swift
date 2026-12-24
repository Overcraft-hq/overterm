#if E2E
import AppKit

/// EDIT-N10's first half, sticky headers: while a long file scrolls, the
/// header lines of the blocks the top of the editor is inside stay pinned
/// over the text — scrolled by the scroll view's own methods, pressed
/// with an event handed to the view, never a synthetic one.
extension E2ERunner {
    func editorStickyChecks(_ editor: EditorViewController, repo: URL) async {
        // 0 `first:`, 1 `  spec:`, 2 `    containers:`, then 100 items of
        // three lines; `second:` after them, the same again.
        func block(_ name: String) -> [String] {
            var lines = ["\(name):", "  spec:", "    containers:"]
            for index in 0..<100 {
                lines += ["    - name: \(name)-container-number-\(index)", "      image: registry.example.com/\(name)/image-\(index):1.0.\(index)", "      imagePullPolicy: IfNotPresent"]
            }
            return lines
        }
        let first = block("first")
        let lines = first + block("second") + ["last: true"]
        let secondStart = first.count
        let yaml = repo.appendingPathComponent("deploy.yaml")
        try? (lines.joined(separator: "\n") + "\n").write(to: yaml, atomically: true, encoding: .utf8)
        app.openInEditor(yaml)
        guard await eventually(3, { editor.active?.url == yaml }), let header = editor.stickyHeader, let textView = editor.textView,
            let scrollView = editor.scrollView
        else { return check("the YAML file opens in the editor", false) }
        editor.focus()
        let clip = scrollView.contentView
        let starts = LineIndex.starts(of: textView.string as NSString)
        let rowHeight = editor.lineHeight.height
        /// Line `line`'s top at the viewport's top, `rows` rows further down.
        /// Far text is laid out only once it shows: asked again until it stays.
        func scroll(toLine line: Int, plus rows: CGFloat = 0) {
            for _ in 0..<4 {
                let inset = clip.contentInsets.top
                let y = textView.lineRect(at: starts[line]).minY + rows * rowHeight - inset
                if abs(clip.bounds.minY - y) < 0.5 { break }
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
                scrollView.reflectScrolledClipView(clip)
            }
        }
        func text(ofLine line: Int) -> String { lines[line] }

        check("at the top of the file nothing is pinned", header.isHidden && header.lines.isEmpty, "\(header.lines)")
        let limit = StickyScroll.limit(rows: Int(clip.bounds.height / rowHeight))
        check("the pane is tall enough for the checks", limit >= 4, "limit \(limit), \(clip.bounds.height) pt")

        // Inside the 11th item: the three keys around it and the item's own first line.
        let item = 3 + 10 * 3
        scroll(toLine: item + 1, plus: -3.5)
        let pinned = Array([0, 1, 2, item].prefix(limit))
        check(
            "scrolled into a list item, the keys around it and the item's first line are pinned",
            await eventually(3) { !header.isHidden && header.lines == pinned }, "\(header.lines) hidden \(header.isHidden), want \(pinned)")
        check(
            "each with the line's own text", header.rows.map(\.text.string) == pinned.map(text(ofLine:)),
            "\(header.rows.map(\.text.string))")
        let clipTop = editor.view.convert(NSPoint(x: 0, y: editor.stickyVisibleTop), from: textView).y
        check(
            "over the top of the text, as wide as the editor, a row each",
            abs(header.frame.maxY - clipTop) < 0.5 && abs(header.frame.width - scrollView.frame.width) < 0.5
                && abs(header.frame.height - CGFloat(pinned.count) * rowHeight) < 0.5,
            "\(header.frame) clip top \(clipTop) row \(rowHeight)")
        check("the pinned lines clip what they draw", header.clipsToBounds)
        let inRoot = NSPoint(x: header.frame.midX, y: header.frame.midY)
        // `hitTest` takes a point in the superview's coordinates.
        let hit = editor.view.hitTest(editor.view.superview.map { editor.view.convert(inRoot, to: $0) } ?? inRoot)
        check("a press there reaches the pinned lines, not the text under them", hit === header, String(describing: hit).prefix(80).description)
        check(
            "the gutter's numbers line up: the text starts where the editor's does",
            abs(header.gutterWidth - editor.gutter.frame.maxX) < 0.5 && header.textX > header.gutterWidth,
            "gutter \(header.gutterWidth) text \(header.textX)")
        // The key's colour, not the plain text's: the editor's own syntax colours.
        check(
            "in the editor's syntax colours",
            await eventually(3) {
                guard let row = header.rows.first, row.text.length > 0 else { return false }
                return (row.text.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor) != editor.theme.text
            })

        // The item's last line under the fourth row: that row is pushed up by the next item.
        if limit >= 4 {
            scroll(toLine: item + 2, plus: -2.5)
            check(
                "the next block pushes the last pinned line up",
                await eventually(3) { header.lines == pinned && header.lastOffset < -1 && header.frame.height < CGFloat(pinned.count) * rowHeight - 1 },
                "\(header.lines) offset \(header.lastOffset) height \(header.frame.height)")
        }

        // Far down the second block, never scrolled through: its header was never on screen.
        let deep = secondStart + 3 + 60 * 3
        scroll(toLine: deep + 1, plus: -3.5)
        let deepPinned = Array([secondStart, secondStart + 1, secondStart + 2, deep].prefix(limit))
        check(
            "after a jump, the block's own headers are pinned", await eventually(3) { header.lines == deepPinned },
            "\(header.lines), want \(deepPinned)")
        check(
            "a header never on screen is coloured too",
            await eventually(3) {
                guard let row = header.rows.first, row.text.length > 0 else { return false }
                return (row.text.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor) != editor.theme.text
            })

        // A press on a pinned line goes to it; the caret and the keyboard stay.
        textView.setSelectedRange(NSRange(location: starts[deep + 1], length: 0))
        await pause(0.2)
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }
        let caret = textView.selectedRange()
        let responder = window.firstResponder
        if let row = header.lines.firstIndex(of: deep), let window = header.window {
            let point = header.convert(NSPoint(x: header.bounds.midX, y: header.rect(ofRow: row).midY), to: nil)
            if let press = NSEvent.mouseEvent(
                with: .leftMouseDown, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            {
                header.mouseDown(with: press)
            }
            let target = textView.lineRect(at: starts[deep])
            check(
                "a press on a pinned line scrolls to it, under the headers still pinned",
                await eventually(3) {
                    let covered = header.isHidden ? 0 : header.frame.height
                    return abs(textView.lineRect(at: starts[deep]).minY - (editor.stickyVisibleTop + covered)) < 1.5
                        && header.lines == Array([secondStart, secondStart + 1, secondStart + 2].prefix(limit))
                }, "line at \(target.minY), top \(clip.bounds.minY), pinned \(header.lines)")
            check(
                "without taking the keyboard or moving the caret",
                window.firstResponder === responder && responder === textView && textView.selectedRange() == caret,
                "\(String(describing: window.firstResponder)) \(textView.selectedRange())")
        } else {
            check("a pinned line to press", false, "\(header.lines)")
        }

        // The caret moved up to the row the pinned lines cover: the text makes room.
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }
        let below = deep + 2
        textView.setSelectedRange(NSRange(location: starts[below], length: 0))
        await pause(0.2)
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }
        textView.moveUp(nil)
        textView.moveUp(nil)
        check(
            "a caret moved under the pinned lines is scrolled clear of them",
            await eventually(3) {
                let rect = textView.lineRect(at: textView.selectedRange().location)
                let covered = header.isHidden ? 0 : header.frame.height
                return rect.minY >= editor.stickyVisibleTop + covered - 0.5 && rect.maxY <= clip.bounds.maxY
            }, "caret line at \(textView.lineRect(at: textView.selectedRange().location).minY), top \(clip.bounds.minY), covered \(header.frame.height)")

        // The find bar takes the top of the scroll view: the pinned lines stay on the text.
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }
        let show = NSMenuItem()
        show.tag = NSTextFinder.Action.showFindInterface.rawValue
        textView.performTextFinderAction(show)
        if await eventually(3, { scrollView.isFindBarVisible && scrollView.findBarView != nil }), let bar = scrollView.findBarView {
            check(
                "under the find bar, not over it",
                await eventually(3) {
                    let barFrame = editor.view.convert(bar.bounds, from: bar)
                    return !header.isHidden && !header.frame.intersects(barFrame.insetBy(dx: 0, dy: 0.5)) && abs(header.frame.maxY - barFrame.minY) < 1.5
                }, "header \(header.frame) bar \(editor.view.convert(bar.bounds, from: bar)) insets \(clip.contentInsets) visible \(scrollView.documentVisibleRect) bounds \(clip.bounds)")
        } else {
            check("the find bar shows", false)
        }
        let hide = NSMenuItem()
        hide.tag = NSTextFinder.Action.hideFindInterface.rawValue
        textView.performTextFinderAction(hide)
        _ = await eventually(3) { !scrollView.isFindBarVisible }
        editor.focus()

        // The theme changing live: the pinned lines are drawn from the new colours.
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }
        func past() -> CGFloat { editor.stickyVisibleTop - textView.lineRect(at: starts[deep + 1]).minY }
        let place = past()
        editor.applyTerminalColors()
        check("a theme change leaves the text where it was", abs(past() - place) < 1, "\(past()) from the line, \(place) before")
        check(
            "a theme change reaches the pinned lines where they stand",
            header.theme.background == editor.theme.background && header.lines == deepPinned && !header.isHidden, "\(header.lines)")

        // The colours painted since, and the text around laid out: still there.
        await pause(1)
        check("and it is still there a second later", abs(past() - place) < 1, "\(past()) from the line, \(place) before")

        // Settings ▸ Editor: off, and on again.
        Settings.shared.set("editor.stickyScroll", .bool(false))
        check("with the setting off nothing is pinned", await eventually(3) { header.isHidden })
        Settings.shared.set("editor.stickyScroll", .bool(true))
        check("on again, the lines are back", await eventually(3) { !header.isHidden && header.lines == deepPinned }, "\(header.lines)")

        // An edit above: the lines pinned are the text's as it is now.
        let caretBefore = textView.selectedRange()
        textView.insertText("zero: 0\n", replacementRange: NSRange(location: 0, length: 0))
        check(
            "after an edit, the pinned lines are the text's now",
            await eventually(3) { header.lines.first == secondStart + 1 && header.rows.first?.text.string == "second:" },
            "\(header.lines) \(header.rows.first?.text.string ?? "")")
        textView.undoManager?.undo()
        _ = caretBefore
        _ = await eventually(3) { textView.string.hasPrefix("first:") }
        editor.saveDocument(nil)
        // (Undo showed the place it changed, the top.)
        scroll(toLine: deep + 1, plus: -3.5)
        _ = await eventually(3) { header.lines == deepPinned }

        // Prose has none: a Markdown file's nested lists pin nothing.
        let notes = repo.appendingPathComponent("LONG.md")
        var prose = ["# Long"]
        for index in 0..<200 { prose += ["- item \(index)", "  - nested \(index)", "    - deeper \(index)"] }
        try? (prose.joined(separator: "\n") + "\n").write(to: notes, atomically: true, encoding: .utf8)
        app.openInEditor(notes)
        _ = await eventually(3) { editor.active?.url == notes }
        let proseStarts = LineIndex.starts(of: textView.string as NSString)
        if proseStarts.count > 300 {
            clip.scroll(to: NSPoint(x: clip.bounds.minX, y: textView.lineRect(at: proseStarts[300]).minY + rowHeight / 2))
            scrollView.reflectScrolledClipView(clip)
        }
        await pause(0.3)
        check("a Markdown file pins nothing", header.isHidden && header.lines.isEmpty && clip.bounds.minY > rowHeight * 10, "\(header.lines) at \(clip.bounds.minY)")
        // Back to the YAML file: its place and its pinned lines come back with it.
        app.openInEditor(yaml)
        check(
            "back in the YAML file, its pinned lines are back with its place",
            await eventually(3) { editor.active?.url == yaml && !header.isHidden && header.lines.first == secondStart },
            "\(header.lines)")
    }
}
#endif
