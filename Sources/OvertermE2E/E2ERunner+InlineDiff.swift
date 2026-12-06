#if E2E
import AppKit

/// The editor's inline diff (EDIT-N2), in `editorZed`'s repository: the
/// header's ± shows a committed file against HEAD — the removed line in a
/// gap above the line after it, the new ones shaded, the bar counting —,
/// ‹ › step, Revert Hunk asks and is one undoable edit, Branch Base reads
/// the merge base, Done turns it off; a clean file rewritten on disk offers it.
extension E2ERunner {
    func inlineDiffChecks(repo: URL, editor: EditorViewController) async {
        let file = repo.appendingPathComponent("notes.txt")
        try? "one\ntwo\nthree\nfour\n".write(to: file, atomically: true, encoding: .utf8)
        _ = try? await Git.run(["add", "notes.txt"], in: repo)
        _ = try? await Git.run(["-c", "user.email=e2e@x", "-c", "user.name=e2e", "commit", "-qm", "notes"], in: repo)
        try? "one\nTWO\nthree\nfive\nsix\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file)
        guard await eventually(5, { editor.active?.url?.lastPathComponent == "notes.txt" }), let buffer = editor.active, let textView = editor.textView
        else { return check("the inline diff's file opens", false) }
        check("the header offers the ± for a file", editor.header.inlineDiffToggle == (true, false))

        editor.perform("editor.inlineDiff")
        let counted = await eventually(10) { buffer.inlineDiff?.hunks.count == 2 && editor.inlineDiffBar.message.contains("against HEAD") }
        check("± shows it against HEAD: two changes counted", counted, "\(editor.inlineDiffBar.message) \(buffer.inlineDiff?.hunks ?? [])")
        check("the header's ± is on, the bar shown", editor.header.inlineDiffToggle == (true, true) && !editor.inlineDiffBar.isHidden)
        let blocks = textView.inlineDiff
        check(
            "the base's lines are laid out above the lines that replaced them, the buffer untouched",
            blocks.map(\.removed) == [["two"], ["four"]] && textView.string == "one\nTWO\nthree\nfive\nsix\n",
            "\(blocks) \(textView.string)")
        let gapped = textView.lineRect(at: 4)
        let fragment = textView.layoutManager.map { $0.lineFragmentRect(forGlyphAt: $0.glyphIndexForCharacter(at: 4), effectiveRange: nil) } ?? .zero
        check(
            "the line under a removed one keeps its height, a gap above it", fragment.height > gapped.height + 5 && gapped.height > 5,
            "\(fragment) \(gapped)")
        check("the bar names the change and offers Revert Hunk", editor.inlineDiffBar.canRevert && Self.accessibilityElementTexts(editor.inlineDiffBar).contains("Revert Hunk"))

        // ‹ › step round the file.
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        editor.perform("editor.nextChange")
        check("Next Change goes to the first", editor.currentInlineHunk == 0 && editor.inlineDiffBar.message.hasPrefix("Change 1 of 2"), editor.inlineDiffBar.message)
        editor.perform("editor.nextChange")
        check("…then the second", editor.currentInlineHunk == 1, editor.inlineDiffBar.message)
        editor.perform("editor.previousChange")
        check("Previous Change back", editor.currentInlineHunk == 0)

        // Revert Hunk asks; a no changes nothing, a yes is one edit ⌘Z takes back.
        var asked: String?
        editor.askInlineRevert = { _, detail, answer in
            asked = detail
            answer(false)
        }
        editor.perform("editor.revertHunk")
        check("Revert Hunk asks first, naming the lines", asked == "Line 2 goes back to HEAD's text. The file is not saved; Undo brings it back.", asked ?? "nil")
        check("…and a Cancel changes nothing", textView.string == "one\nTWO\nthree\nfive\nsix\n")
        editor.askInlineRevert = { _, _, answer in answer(true) }
        editor.perform("editor.revertHunk")
        check("Revert puts the line back", textView.string == "one\ntwo\nthree\nfive\nsix\n", textView.string.debugDescription)
        check("one change left", await eventually(5) { buffer.inlineDiff?.hunks.count == 1 && textView.inlineDiff.count == 1 })
        // ⌘Z comes in an event of its own: the revert's undo group is closed by then.
        try? await Task.sleep(nanoseconds: 100_000_000)
        editor.undo()
        check("⌘Z brings the change back", textView.string == "one\nTWO\nthree\nfive\nsix\n", textView.string.debugDescription)
        check("…and the diff follows", await eventually(5) { buffer.inlineDiff?.hunks.count == 2 })
        editor.askInlineRevert = nil

        // Branch Base: a repository with only main has none — said, not guessed.
        editor.setInlineDiffBase(.mergeBase)
        check(
            "Branch Base without a base branch says so", await eventually(10) { buffer.inlineDiff?.failure?.contains("No base branch") == true },
            editor.inlineDiffBar.message)
        editor.setInlineDiffBase(.head)
        _ = await eventually(10) { buffer.inlineDiff?.hunks.count == 2 }

        // Done: off, the gaps gone.
        editor.closeInlineDiffBar()
        check(
            "Done turns it off",
            buffer.inlineDiff == nil && textView.inlineDiff.isEmpty && editor.inlineDiffBar.isHidden
                && editor.header.inlineDiffToggle == (true, false))

        // A clean file rewritten by someone else: offered.
        editor.active?.undo.removeAllActions()
        editor.saveDocument(nil)
        try? await Task.sleep(nanoseconds: 1_100_000_000)
        try? "one\ntwo\nthree\nfour\nseven\n".write(to: file, atomically: true, encoding: .utf8)
        editor.reloadIfChangedOnDisk()
        check(
            "a clean file rewritten on disk offers the inline diff", await eventually(5) { editor.inlineDiffBar.isOffer && !editor.inlineDiffBar.isHidden },
            editor.inlineDiffBar.message)
        editor.toggleInlineDiff()
        check("…which shows it", await eventually(10) { buffer.inlineDiff?.hunks.count == 1 && !editor.inlineDiffBar.isOffer })
        editor.toggleInlineDiff()
        check("and off again", editor.inlineDiffBar.isHidden)
        await gutterChangeChecks(repo: repo, editor: editor, file: file)
    }

    /// EDIT-G10: with the inline diff off, Next Change follows the gutter's
    /// marks; a press on a mark shows the change with Revert… and Show in
    /// Changes; a press where there is none selects the line as before.
    private func gutterChangeChecks(repo: URL, editor: EditorViewController, file: URL) async {
        guard let buffer = editor.active, let textView = editor.textView else { return check("the gutter's file is open", false) }
        // Committed: one\ntwo\nthree\nfour\n — the text now adds "seven".
        check("the gutter marks the added line", await eventually(5) { buffer.gitBase != nil && !editor.gutter.gitMarks.isEmpty })
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        editor.perform("editor.nextChange")
        let added = ("one\ntwo\nthree\nfour\n" as NSString).length
        check(
            "Next Change goes to the gutter's change with the inline diff off", buffer.inlineDiff == nil && textView.selectedRange().location == added,
            "\(textView.selectedRange())")
        check("a press where nothing changed shows nothing", !editor.showChange(atLine: 0, from: .zero) && editor.changePopover == nil)
        check("a press on the mark shows its change", editor.showChange(atLine: 4, from: .zero) && editor.changePopover?.isShown == true)
        let content = editor.changePopover?.contentViewController as? EditorChangePopoverController
        if app.diff.root?.standardizedFileURL.path == repo.standardizedFileURL.path {
            content?.onShowInChanges?()
            check(
                "Show in Changes opens the changes pane on the file",
                await eventually(3) { self.app.diff.revealed?.path == "notes.txt" && self.app.diffItem?.isCollapsed == false },
                "\(app.diff.revealed?.path ?? "none")")
            app.toggleDiff(nil)
        }
        _ = editor.showChange(atLine: 4, from: .zero)
        editor.askInlineRevert = { _, _, answer in answer(true) }
        (editor.changePopover?.contentViewController as? EditorChangePopoverController)?.onRevert?()
        editor.askInlineRevert = nil
        check("its Revert… puts HEAD's text back, asked", textView.string == "one\ntwo\nthree\nfour\n", textView.string.debugDescription)
        editor.changePopover?.close()
        editor.saveDocument(nil)
    }
}
#endif
