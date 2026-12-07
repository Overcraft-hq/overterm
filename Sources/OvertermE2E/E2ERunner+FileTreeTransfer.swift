#if E2E
import AppKit

/// EDIT-G7's first slice: a Files row dropped on a folder's moves there (⌥
/// copies), Duplicate, and a name already there asked about — through the
/// handler the row's drop calls (`FileTreeActions.transfer`) and the menu's
/// own entry, never a system drag.
extension E2ERunner {
    func fileTreeTransferChecks() async {
        _ = await eventually(2) { self.window.attachedSheet == nil }
        let repo = scratch.appendingPathComponent("tree-transfer")
        try? FileManager.default.removeItem(at: repo)
        let src = repo.appendingPathComponent("src")
        let docs = repo.appendingPathComponent("docs")
        try? FileManager.default.createDirectory(at: src, withIntermediateDirectories: true)
        try? FileManager.default.createDirectory(at: docs, withIntermediateDirectories: true)
        let file = src.appendingPathComponent("a.txt")
        try? "a\n".write(to: file, atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        app.newTab(in: repo)
        guard let tab = app.store.selected else { return check("a tab in the checkout", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        check(
            "the tree is the checkout's",
            await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }, app.tree.root?.path ?? "nil")
        let actions = app.fileTreeActions

        // A move: the open tab follows, as after Rename.
        app.openInEditor(file)
        _ = await eventually(3) { self.app.editor?.active?.url == file }
        actions.transfer(file, docs, false)
        let moved = docs.appendingPathComponent("a.txt")
        check(
            "a row dropped on a folder moves there, and its editor tab follows",
            await eventually(3) {
                FileManager.default.fileExists(atPath: moved.path) && !FileManager.default.fileExists(atPath: file.path)
                    && self.app.editor?.active?.url?.standardizedFileURL.path == moved.standardizedFileURL.path
            }, app.editor?.active?.url?.path ?? "nothing open")

        // ⌥: a copy, the original left.
        actions.transfer(moved, src, true)
        check(
            "with ⌥ it is copied, the original left",
            await eventually(3) { FileManager.default.fileExists(atPath: file.path) && FileManager.default.fileExists(atPath: moved.path) })

        // A name already there: asked, Keep Both, nothing replaced.
        try? "mine\n".write(to: file, atomically: true, encoding: .utf8)
        actions.transfer(moved, src, false)
        check("a name already there is asked about first", await eventually(2) { self.window.attachedSheet != nil })
        check("…saying nothing is replaced", sheetTexts().contains { $0.contains("Nothing is replaced") }, "\(sheetTexts())")
        check("…Keep Both moves it beside", clickSheetButton("Keep Both"))
        let kept = src.appendingPathComponent("a copy.txt")
        check(
            "…as “a copy.txt”, the one there untouched",
            await eventually(3) {
                FileManager.default.fileExists(atPath: kept.path) && !FileManager.default.fileExists(atPath: moved.path)
                    && (try? String(contentsOf: file, encoding: .utf8)) == "mine\n"
            })

        // Refused: a folder into itself, said; nothing moves.
        actions.transfer(src, docs, false)
        _ = await eventually(3) { FileManager.default.fileExists(atPath: docs.appendingPathComponent("src").path) }
        let inner = docs.appendingPathComponent("src")
        actions.transfer(docs, inner, false)
        check("a folder into one under it is refused, said", await eventually(2) { self.window.attachedSheet != nil })
        check("…in words", sheetTexts().contains { $0.contains("can't go into itself") }, "\(sheetTexts())")
        check("…put away with OK", clickSheetButton("OK"))
        _ = await eventually(2) { self.window.attachedSheet == nil }
        check("…and nothing moved", FileManager.default.fileExists(atPath: docs.path) && FileManager.default.fileExists(atPath: inner.path))

        // Duplicate, from the row's menu.
        let innerFile = inner.appendingPathComponent("a.txt")
        let entries = SidebarRowMenus.file(innerFile, isDirectory: false, actions: actions, opener: app.opener)
        let duplicate = RowMenuEntry.actions(entries).first { $0.title == "Duplicate" }
        check("a row's menu has Duplicate", duplicate != nil, "\(RowMenuEntry.titles(entries))")
        duplicate?.action()
        check(
            "Duplicate copies it beside, named as Finder names one",
            await eventually(3) { FileManager.default.fileExists(atPath: inner.appendingPathComponent("a copy.txt").path) })
    }
}
#endif
