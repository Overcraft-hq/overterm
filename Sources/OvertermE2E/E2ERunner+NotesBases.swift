#if E2E
import AppKit

/// Notes: an Obsidian base opened read only — its views as tabs over the
/// vault's notes, a row opening its note — and a base embedded in a note's
/// reading view, its file never written.
extension E2ERunner {
    func notesBasesChecks(notes: NotesModel, root: URL) async {
        guard let editor = app.editor else { return check("editor exists", false) }
        let made = ["Bases/Books.base", "Books/Dune.md", "Books/Emma.md", "Shelf.md"].map { root.appendingPathComponent($0) }
        defer {
            for url in made { try? FileManager.default.removeItem(at: url) }
            try? FileManager.default.removeItem(at: root.appendingPathComponent("Bases"))
            try? FileManager.default.removeItem(at: root.appendingPathComponent("Books"))
            notes.reload()
        }
        for url in made { try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true) }
        let baseText = """
            filters:
              and:
                - file.inFolder("Books")
                - 'file.ext == "md"'
            formulas:
              left: "pages - read"
            properties:
              author:
                displayName: Author
            views:
              - type: table
                name: Books
                order: [file.name, author, formula.left]
                sort:
                  - property: file.name
                    direction: ASC
              - type: cards
                name: Shelf
                order: [file.name, author]

            """
        try? baseText.write(to: made[0], atomically: true, encoding: .utf8)
        try? "---\nauthor: Herbert\npages: 600\nread: 200\n---\n# Dune\n".write(to: made[1], atomically: true, encoding: .utf8)
        try? "---\nauthor: Austen\npages: 400\nread: 400\n---\n# Emma\n".write(to: made[2], atomically: true, encoding: .utf8)
        try? "# Shelf\n\n![[Books.base#Shelf]]\n\n```base\nfilters: 'author == \"Austen\"'\n```\n".write(to: made[3], atomically: true, encoding: .utf8)
        notes.reload()
        _ = await eventually(5) { notes.index.resolver.files.contains("Bases/Books.base") && notes.index.notes["Books/Emma.md"] != nil }

        // The base opens drawn: its first view's table of the right rows.
        app.openNote(made[0])
        check("a base opens in the editor", await eventually(3) { editor.active?.url?.lastPathComponent == "Books.base" })
        let buffer = editor.active
        check("drawn over its YAML", await eventually(3) { editor.shownBase != nil && editor.shownBase?.window != nil && editor.scrollView.isHidden })
        guard let page = editor.shownBase else { return }
        check("its rows are drawn", await eventually(8) { page.baseRowsDrawn == 2 }, "\(page.baseRowsDrawn)")
        check("the eye says it is a base", editor.header.previewKind == .base, "\(editor.header.previewKind)")
        var info: [String: Any] = [:]
        func readInfo(_ view: NoteReaderView) async {
            info = ((try? await view.webView.evaluateJavaScript("OT.baseInfo()")) as? [[String: Any]])?.first ?? [:]
        }
        await readInfo(page)
        check("its views are tabs", (info["views"] as? [String]) == ["Books", "Shelf"], "\(info)")
        let text = info["text"] as? String ?? ""
        check("a table with the base's columns", text.contains("Author") && text.contains("left"), text)
        let dune = text.range(of: "Dune.md")?.lowerBound
        let emma = text.range(of: "Emma.md")?.lowerBound
        check(
            "the right rows, in order, their formula run",
            dune != nil && emma != nil && dune! < emma! && text.contains("Herbert") && text.contains("400"), text)

        // Another view: its tab pressed.
        _ = try? await page.webView.evaluateJavaScript("document.querySelector('.base-tab[data-view-index=\"1\"]').click()")
        _ = await eventuallyAsync(3) {
            await readInfo(page)
            return info["selected"] as? String == "Shelf"
        }
        check("switching views shows the other", info["selected"] as? String == "Shelf" && info["drawnAs"] as? String == "cards", "\(info)")
        check("as cards", (info["rows"] as? Int) == 2, "\(info)")
        check("the base file is never written", (try? String(contentsOf: made[0], encoding: .utf8)) == baseText)

        // A row pressed: its note opens.
        _ = try? await page.webView.evaluateJavaScript("document.querySelector('.base-row').click()")
        check("pressing a row opens its note", await eventually(3) { editor.active?.url?.lastPathComponent == "Dune.md" })
        if let buffer { editor.closeBuffers([buffer], showing: editor.active) }
        editor.closeBuffers(editor.buffers.filter { $0.url?.lastPathComponent == "Dune.md" }, showing: editor.active)

        // Embedded in a note: the reading view runs it, read only.
        app.openNote(made[3])
        _ = await eventually(3) { editor.active?.url?.lastPathComponent == "Shelf.md" }
        if editor.active?.showsPreview != true { editor.toggleMarkdownPreview() }
        guard let reader = editor.noteReader else { return check("the reading view is made", false) }
        check("an embedded base and a base block are drawn", await eventually(8) { reader.basesDrawn == 2 }, "\(reader.basesDrawn)")
        var embeds: [[String: Any]] = []
        _ = await eventuallyAsync(3) {
            embeds = ((try? await reader.webView.evaluateJavaScript("OT.baseInfo()")) as? [[String: Any]]) ?? []
            return embeds.count == 2
        }
        let shelf = embeds.first { $0["path"] as? String == "Bases/Books.base" }
        check("![[x.base#View]] shows that view", shelf?["selected"] as? String == "Shelf" && (shelf?["rows"] as? Int) == 2, "\(embeds)")
        let block = embeds.first { $0["path"] is NSNull }
        check("a ```base block runs its own filter", (block?["rows"] as? Int) == 1 && (block?["text"] as? String)?.contains("Emma") == true, "\(embeds)")
        check("the embedded base file is never written", (try? String(contentsOf: made[0], encoding: .utf8)) == baseText)
        editor.closeBuffers(editor.buffers.filter { $0.url?.lastPathComponent == "Shelf.md" }, showing: editor.active)
    }
}
#endif
