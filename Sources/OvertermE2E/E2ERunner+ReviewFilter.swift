#if E2E
import AppKit

/// GIT-U11: the review's file list filters by path and `is:unviewed`, `/`
/// takes its field, and the line beside the list drags its width.
extension E2ERunner {
    func reviewFileFilterChecks(_ review: ReviewModel) async {
        guard let page = app.reviewView, let window = app.window else { return check("the review page is there", false) }
        func table() -> NSTableView? {
            var found: NSTableView?
            func walk(_ view: NSView) {
                if found != nil { return }
                if let table = view as? NSTableView, table.accessibilityIdentifier() == "review.files" { found = table }
                view.subviews.forEach(walk)
            }
            walk(page)
            return found
        }

        // `/` hands the keyboard to the filter.
        let key = "/"
        if let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil,
            characters: key, charactersIgnoringModifiers: key, isARepeat: false, keyCode: 44)
        {
            page.keyDown(with: event)
        }
        check(
            "/: the filter field takes the keyboard",
            await eventually(3) { !review.wantsFilterFocus && window.firstResponder is NSTextView },
            "\(String(describing: window.firstResponder))")

        let all = review.files.map(\.path)
        review.fileQuery = "APP"
        let named = all.filter { $0.lowercased().contains("app") }
        check("a word keeps the paths holding it, either case", review.shownFiles.map(\.path) == named, "\(review.shownFiles.map(\.path))")
        check(
            "the list draws only those", await eventually(3) { table()?.numberOfRows == review.shownListRows.count },
            "\(table()?.numberOfRows ?? -1) rows, want \(review.shownListRows.count)")
        review.fileQuery = "is:unviewed"
        check(
            "is:unviewed leaves out what was marked viewed",
            review.shownFiles.map(\.path) == all.filter { !review.viewed.contains($0) } && !review.shownFiles.contains { $0.path == "Sources/app.swift" })
        review.fileQuery = "nothing-is-called-this"
        check("nothing matching says so", await eventually(3) { review.shownFiles.isEmpty && table() == nil })
        review.fileQuery = ""
        check("cleared, every file is back", await eventually(3) { table()?.numberOfRows == review.listRows.count })
        app.reviewActions.focusPage()
        check("Esc or Return gives the keyboard back to the page", window.firstResponder === page)

        // The line between the list and the file drags the list's width.
        let before = review.listWidth
        let frame = page.convert(page.bounds, to: nil)
        let start = NSPoint(x: (frame.minX + before + 0.5).rounded(), y: frame.minY + frame.height * 0.4)
        func mouse(_ type: NSEvent.EventType, _ point: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        window.sendEvent(mouse(.leftMouseDown, start))
        for step in 1...4 {
            window.sendEvent(mouse(.leftMouseDragged, NSPoint(x: start.x + CGFloat(step) * 20, y: start.y)))
            await pause(0.02)
        }
        window.sendEvent(mouse(.leftMouseUp, NSPoint(x: start.x + 80, y: start.y)))
        check(
            "the file list widens: its divider drags", await eventually(2) { abs(review.listWidth - (before + 80)) < 4 },
            "\(review.listWidth), want \(before + 80); at \(start): \(String(describing: window.contentView?.superview?.hitTest(start)))")
        check("and is kept for the next review", AppEnvironment.defaults.double(forKey: ReviewModel.listWidthKey) == Double(review.listWidth))
        review.listWidth = ReviewModel.listWidthDefault
    }
}
#endif
