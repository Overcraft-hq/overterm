#if E2E
import AppKit

/// EDIT-G2, in the `session` scenario: the editor's open files saved with
/// the session — paths, the one showing, caret — and brought back as the
/// next launch would (`restoreEditor`): the file showing read, the others
/// named until shown, a file gone said over the editor, never an error.
extension E2ERunner {
    func editorSessionChecks() async {
        guard let editor = app.editor, let item = app.editorItem else { return check("an editor", false) }
        let folder = scratch.appendingPathComponent("editor-session", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let a = folder.appendingPathComponent("a.swift")
        let b = folder.appendingPathComponent("b.swift")
        let c = folder.appendingPathComponent("c.swift")
        try? "let a = 1\nlet aa = 2\n".write(to: a, atomically: true, encoding: .utf8)
        try? "let b = 1\n".write(to: b, atomically: true, encoding: .utf8)
        try? "let c = 1\n".write(to: c, atomically: true, encoding: .utf8)
        for file in [a, b, c] { app.openInEditor(file) }
        await eventually(3) { editor.buffers.count == 3 && editor.active?.name == "c.swift" }
        editor.activate(1)
        editor.textView.setSelectedRange(NSRange(location: 6, length: 0))
        editor.textView.insertText("// not saved ", replacementRange: NSRange(location: 0, length: 0))

        let saved = await eventually(4) { SessionState.load()?.editor?.files.count == 3 }
        check("the editor's open files are saved with the session", saved, "\(String(describing: SessionState.load()?.editor))")
        let state = SessionState.load()?.editor
        check("with the one showing", state?.selected == 1, "\(String(describing: state?.selected))")
        check("and the editor open", state?.shown == true)
        check(
            "paths only — an unsaved edit is written nowhere",
            (try? String(contentsOf: SessionState.defaultURL, encoding: .utf8))?.contains("not saved") == false)

        // The next launch, as far as the editor goes: nothing open, then the session.
        guard var restored = app.sessionState.editor else { return check("the editor's part of the session", false) }
        while !editor.buffers.isEmpty { editor.removeBuffer(at: editor.buffers.count - 1) }
        await eventually(2) { item.isCollapsed }
        try? FileManager.default.removeItem(at: c)
        restored.files[1].caret = 4
        app.restoreEditor(restored)
        check("the files come back, a gone one left out", editor.buffers.map(\.name) == ["a.swift", "b.swift"], "\(editor.buffers.map(\.name))")
        check("the one that showed shows", editor.active?.name == "b.swift" && editor.textView.string == "let b = 1\n", editor.textView.string)
        check("its caret where it was", editor.textView.selectedRange().location == 4, "\(editor.textView.selectedRange())")
        check("the others are named, not read", editor.buffers.first?.document.isPending == true)
        check("the editor's column opens again", !item.isCollapsed)
        check(
            "a file gone from disk is said, not an error",
            !editor.diskBar.isHidden && editor.diskBar.message == EditorSession.goneSentence(["c.swift"]), editor.diskBar.message)
        let drawn = Self.accessibilityElementTexts(editor.diskBar)
        check("the bar says it on screen", drawn.contains { $0.contains("c.swift") }, "\(drawn)")
        editor.activate(0)
        check("an unread file is read when shown", editor.buffers[0].document.isPending == false && editor.textView.string.hasPrefix("let a = 1"))
        editor.dismissRestoredNote()
        check("its OK puts the bar away", editor.diskBar.isHidden)
        while !editor.buffers.isEmpty { editor.removeBuffer(at: editor.buffers.count - 1) }
    }
}
#endif
