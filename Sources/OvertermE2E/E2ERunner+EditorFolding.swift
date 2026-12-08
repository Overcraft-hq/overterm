#if E2E
import AppKit

/// EDIT-N10's second half, code folding: a function folded by the
/// command shows one line less per line it hides, the text and the file
/// stay as they were, and a search's jump, the "⋯", the gutter and an
/// edit inside open it again. Commands are performed, presses handed to
/// the view as events — never a synthetic one.
extension E2ERunner {
    func editorFoldingChecks(_ editor: EditorViewController, repo: URL) async {
        let source = """
            struct Counter {
                var count = 0

                mutating func increment(by step: Int) {
                    let next = count + step
                    if next > 100 {
                        count = 100
                    } else {
                        count = next
                    }
                }

                func describe() -> String {
                    "count: \\(count)"
                }
            }

            """
        let file = repo.appendingPathComponent("Counter.swift")
        try? source.write(to: file, atomically: true, encoding: .utf8)
        let onDisk = try? Data(contentsOf: file)
        app.openInEditor(file)
        guard await eventually(3, { editor.active?.url == file }), let textView = editor.textView, let buffer = editor.active else {
            return check("the Swift file opens in the editor", false)
        }
        editor.focus()
        let text = textView.string as NSString
        let starts = LineIndex.starts(of: text)
        let lines = editor.shownLineCount
        check("nothing is folded at first", buffer.folds.isEmpty && lines == starts.count, "\(lines) of \(starts.count)")

        // The caret on `let next` (line 4, 0-based): the innermost range
        // around it is the function's, lines 3...10.
        textView.setSelectedRange(NSRange(location: starts[4] + 8, length: 0))
        _ = editor.perform("editor.fold")
        check(
            "Fold hides the function's body: seven lines fewer",
            await eventually(3) { editor.shownLineCount == lines - 7 }, "\(editor.shownLineCount) of \(lines)")
        check("the text is unchanged", textView.string == source)
        check("the caret left the fold for its header", textView.selectedRange().location == starts[4] - 1, "\(textView.selectedRange())")
        check(
            "the folded lines take no room: the line after the fold sits under the header",
            abs(textView.lineRect(at: starts[11]).minY - textView.lineRect(at: starts[3]).maxY) < 1,
            "\(textView.lineRect(at: starts[3])) \(textView.lineRect(at: starts[11]))")
        let placeholders = textView.foldPlaceholders()
        check("a ⋯ shows after the header", placeholders.count == 1 && placeholders.first?.closer == "}", "\(placeholders.map(\.closer))")
        editor.saveDocument(nil)
        await pause(0.3)
        check("saved folded, the file on disk is the same bytes", (try? Data(contentsOf: file)) == onDisk)

        // A search's result opens at its line: the fold around it opens.
        app.openInEditor(file, line: 7)
        check(
            "a jump into the fold, as a search result opens, unfolds it",
            await eventually(3) { buffer.folds.isEmpty && editor.shownLineCount == lines }, "\(editor.shownLineCount)")

        // Folded again, then Unfold on the header.
        textView.setSelectedRange(NSRange(location: starts[4] + 8, length: 0))
        _ = editor.perform("editor.fold")
        _ = await eventually(3) { editor.shownLineCount == lines - 7 }
        _ = editor.perform("editor.unfold")
        check("Unfold opens it", await eventually(3) { buffer.folds.isEmpty && editor.shownLineCount == lines }, "\(editor.shownLineCount)")

        // The gutter's chevron at the header folds; the ⋯ pressed opens.
        editor.toggleFold(atLine: 3)
        check("the gutter's toggle folds the range its line heads", await eventually(3) { editor.shownLineCount == lines - 7 })
        if let box = textView.foldPlaceholders().first?.box, let window = textView.window {
            let point = textView.convert(NSPoint(x: box.midX, y: box.midY), to: nil)
            if let press = NSEvent.mouseEvent(
                with: .leftMouseDown, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            {
                textView.mouseDown(with: press)
            }
            check("a press on the ⋯ unfolds", await eventually(3) { buffer.folds.isEmpty && editor.shownLineCount == lines })
        } else {
            check("a ⋯ to press", false)
        }

        // Fold All, then an edit inside a fold opens it.
        _ = editor.perform("editor.foldAll")
        check("Fold All folds the struct", await eventually(3) { editor.shownLineCount < lines - 7 }, "\(editor.shownLineCount)")
        _ = editor.perform("editor.unfoldAll")
        _ = await eventually(3) { buffer.folds.isEmpty }
        textView.setSelectedRange(NSRange(location: starts[13], length: 0))
        _ = editor.perform("editor.fold")
        _ = await eventually(3) { !buffer.folds.isEmpty }
        let hidden = buffer.folds.hidden.first ?? NSRange()
        textView.insertText("x", replacementRange: NSRange(location: hidden.location + 4, length: 0))
        check("an edit inside a fold unfolds it", await eventually(3) { buffer.folds.isEmpty && editor.shownLineCount == lines })
        textView.undoManager?.undo()
        _ = await eventually(3) { textView.string == source }
        editor.saveDocument(nil)
        check("the file is as it was written", await eventually(3) { (try? Data(contentsOf: file)) == onDisk })
    }
}
#endif
