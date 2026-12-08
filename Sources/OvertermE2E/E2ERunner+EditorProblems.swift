#if E2E
import AppKit

/// EDIT-N9: every open file's problems in one list, and Ask an Agent to Fix
/// These… — through the editor's own commands, never a synthetic key.
extension E2ERunner {
    func editorOpenFilesProblemsChecks(_ editor: EditorViewController, main: URL, repo: URL) async {
        let other = repo.appendingPathComponent("Sources/App/Other.swift")
        try? "let token = 1\nlet unused = 2\n".write(to: other, atomically: true, encoding: .utf8)
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
        let text = editor.textView.string as NSString
        editor.active?.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: text.range(of: "print").location, length: 5), severity: .warning, message: "an e2e warning", source: "e2e"),
            EditorDiagnostic(range: NSRange(location: text.range(of: "two").location, length: 3), severity: .error, message: "an e2e error", source: "e2e"),
        ]
        app.openInEditor(other)
        _ = await eventually(3) { editor.active?.url == other }
        // A server quoting what it complains about: a password in a message.
        editor.active?.serverDiagnostics = [
            EditorDiagnostic(range: NSRange(location: 18, length: 6), severity: .warning, message: "unused: password=hunter2-Quokka", source: "e2e")
        ]
        editor.refreshChrome()

        let row = app.editorPaletteItems().first { $0.command == "editor.problems" }
        check("⌘K has Problems in Open Files", row?.title == "Problems in Open Files", "\(app.editorPaletteItems().map(\.title))")
        check("and Ask an Agent to Fix Problems…", app.editorPaletteItems().contains { $0.command == "editor.fixProblems" })
        app.performEditorCommand("editor.problems")
        let picker = editor.picker
        check("it opens the problems list", picker?.identifier?.rawValue == "problems" && editor.problemsList?.scope == .openFiles)
        check(
            "both files' problems, grouped by file, errors first",
            picker?.itemTitles == ["Sources/App/main.swift", "an e2e error", "an e2e warning", "Sources/App/Other.swift", "unused: password=hunter2-Quokka"],
            "\(picker?.itemTitles ?? [])")
        let footer = editor.problemsList?.footer
        check("and counted", footer?.summary.stringValue == "1 error, 2 warnings in 2 files", footer?.summary.stringValue ?? "no footer")
        check("the switch is on All Open Files", footer?.scope.selectedSegment == 1 && footer?.scope.isEnabled(forSegment: 0) == true)

        // A row opens its file at the line.
        picker?.select(row: 2)
        picker?.chooseSelected()
        check(
            "a row opens its file at the line", editor.picker == nil && editor.active?.url == main && editor.selectedLine == 4,
            "\(editor.active?.name ?? "no file") line \(editor.selectedLine)")
        editor.closeHover()

        // This File from there, by the switch's own action.
        editor.showProblems(.openFiles)
        if let scope = editor.problemsList?.footer?.scope {
            scope.selectedSegment = 0
            _ = scope.target?.perform(scope.action, with: scope)
        }
        check(
            "This File lists the file showing alone", editor.problemsList?.scope == .file && editor.picker?.itemTitles == ["an e2e error", "an e2e warning"],
            "\(editor.picker?.itemTitles ?? [])")

        // Ask an Agent to Fix These…: the brief in the sheet, nothing sent.
        editor.showProblems(.openFiles)
        editor.problemsList?.footer?.ask.performClick(nil)
        _ = await eventually(3) { self.window.attachedSheet != nil && self.app.askAgent.isOpen }
        let brief = app.askAgent.selection
        check("Ask an Agent to Fix These… opens the Ask Agent sheet, the list put away", app.askAgent.isOpen && editor.picker == nil)
        check(
            "the brief lists both files, path:line, message and source",
            brief.contains("Sources/App/main.swift:2:") && brief.contains(": error: an e2e error (e2e)")
                && brief.contains("Sources/App/main.swift:4:") && brief.contains(": warning: an e2e warning (e2e)")
                && brief.contains("Sources/App/Other.swift:2:5: warning: unused:"), brief.debugDescription)
        check("with nothing secret, and no path outside the checkout", !brief.contains("hunter2-Quokka") && !brief.contains(repo.path), brief.debugDescription)
        check("the question is typed, the brief shown", app.askAgent.message == "Fix these problems." && app.askAgent.showsBrief, app.askAgent.message)
        app.askAgent.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(5) { self.window.attachedSheet == nil }

        // The problems gone while the list shows: it is put away.
        editor.showProblems(.openFiles)
        for buffer in editor.buffers { buffer.serverDiagnostics = [] }
        check("the list is put away with the last problem", await eventually(3) { editor.picker == nil })
        if let index = editor.buffers.firstIndex(where: { $0.url == other }) { editor.closeBuffer(at: index) }
        try? FileManager.default.removeItem(at: other)
        app.openInEditor(main)
        _ = await eventually(3) { editor.active?.url == main }
    }
}
#endif
