#if E2E
import AppKit

/// The Snippets panel and its file (EDIT-U12): ⌘K's Open Snippets File in
/// Overterm's own editor, an edit to the file followed, and a save from the
/// panel that keeps an edit it hadn't read yet; Delete… asked (EDIT-U10).
extension E2ERunner {
    package func snippetsPanelChecks() async {
        let store = app.snippets
        for snippet in store.snippets { store.delete(snippet) }
        let first = Snippet(name: "e2e file one", command: "echo one")
        store.upsert(first)

        // ⌘K's row opens the file in the editor, never another app.
        app.showPalette(nil)
        app.palette.query = "Open Snippets File"
        let row = app.palette.results.first { $0.id == "a.snippetsFile" }
        check("⌘K lists Open Snippets File", row != nil, "\(app.palette.results.map(\.id))")
        app.hidePalette()
        row?.perform(false, [:])
        let path = store.url.standardizedFileURL.path
        check(
            "and it opens the file in Overterm's editor",
            await eventually(5) { self.app.editor?.active?.url?.standardizedFileURL.path == path },
            app.editor?.active?.url?.path ?? "none")

        // Edited outside the panel: the list follows.
        let byHand = Snippet(name: "e2e by hand", command: "echo by-hand")
        func write(_ snippets: [Snippet]) {
            try? JSONEncoder().encode(snippets).write(to: store.url, options: .atomic)
        }
        write([first, byHand])
        check(
            "an edit to the file shows in the panel", await eventually(5) { store.snippets.map(\.name) == [first.name, byHand.name] },
            "\(store.snippets.map(\.name))")

        // An edit the watcher hasn't reported yet, then a save from the panel at once: both kept.
        let unseen = Snippet(name: "e2e unseen", command: "echo unseen")
        write([first, byHand, unseen])
        let added = Snippet(name: "e2e from the panel", command: "echo panel")
        store.upsert(added)
        let saved = (try? Data(contentsOf: store.url)).flatMap { try? JSONDecoder().decode([Snippet].self, from: $0) }?.map(\.name) ?? []
        check(
            "a save from the panel keeps the edit it hadn't read",
            saved == [first.name, byHand.name, unseen.name, added.name], "\(saved)")

        // Delete… (EDIT-U10): asked, naming it; nothing goes until the button.
        let doomed = added
        func sheetTexts() -> [String] {
            guard let root = window.attachedSheet?.contentView else { return [] }
            var texts: [String] = []
            func walk(_ view: NSView) {
                if let field = view as? NSTextField { texts.append(field.stringValue) }
                view.subviews.forEach(walk)
            }
            walk(root)
            return texts
        }
        let refused = Task { await self.app.deleteSnippet(doomed) }
        check("Delete… asks first", await eventually(5) { self.window.attachedSheet != nil })
        check("naming the snippet", sheetTexts().contains { $0.contains("“\(doomed.name)”") }, "\(sheetTexts())")
        check("and nothing is deleted while it asks", store.snippets.contains { $0.id == doomed.id })
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        check("Cancel deletes nothing", await refused.value == false && store.snippets.contains { $0.id == doomed.id })
        let confirmed = Task { await self.app.deleteSnippet(doomed) }
        _ = await eventually(5) { self.window.attachedSheet != nil }
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("Delete deletes it", await confirmed.value && !store.snippets.contains { $0.id == doomed.id }, "\(store.snippets.map(\.name))")

        // The filter and the order (EDIT-U11): by name and command, and a
        // row dropped on another saved where it went.
        if app.sidebarItem?.isCollapsed == true { app.toggleFileTree(nil) }
        app.sidebarPanel.panel = .snippets
        store.filter = "by-hand"
        check("the filter finds a snippet by its command", store.shown.map(\.name) == [byHand.name], "\(store.shown.map(\.name))")
        store.filter = "UNSEEN"
        check("and by its name, case ignored", store.shown.map(\.name) == [unseen.name], "\(store.shown.map(\.name))")
        app.sidebarPanel.snippetKey = byHand.id
        check("the keyboard stands only on what is shown", app.keySnippet == nil, "\(String(describing: app.keySnippet?.name))")
        app.sidebarPanel.snippetKey = unseen.id
        check("…and on a shown one", app.keySnippet?.id == unseen.id)
        app.sidebarPanel.snippetKey = nil
        if let root = window.contentView {
            Self.accessibilityTree(true)
            check(
                "the panel has its filter field", await eventually(3) { Self.accessibilityPress("snippets.filter", in: root, press: false) })
            store.filter = "zzz-nothing"
            check(
                "a filter matching none says so", await eventually(3) { Self.accessibilityPress("snippets.noMatch", in: root, press: false) })
            Self.accessibilityTree(false)
        }
        store.filter = ""
        store.move(unseen.id, onto: first.id)
        let order = (try? Data(contentsOf: store.url)).flatMap { try? JSONDecoder().decode([Snippet].self, from: $0) }?.map(\.name) ?? []
        check(
            "a row moved onto the first is first, in the list and the file",
            store.snippets.first?.id == unseen.id && order.first == unseen.name, "\(store.snippets.map(\.name)) \(order)")

        if let index = app.editor?.buffers.firstIndex(where: { $0.url?.standardizedFileURL.path == path }) {
            app.editor?.closeBuffer(at: index)
        }
        app.setEditorZoomed(false)
        for snippet in store.snippets { store.delete(snippet) }
    }
}
#endif
