#if E2E
import AppKit

/// The Snippets panel and its file (EDIT-U12): ⌘K's Open Snippets File in
/// Overterm's own editor, an edit to the file followed, and a save from the
/// panel that keeps an edit it hadn't read yet.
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

        if let index = app.editor?.buffers.firstIndex(where: { $0.url?.standardizedFileURL.path == path }) {
            app.editor?.closeBuffer(at: index)
        }
        app.setEditorZoomed(false)
        for snippet in store.snippets { store.delete(snippet) }
    }
}
#endif
