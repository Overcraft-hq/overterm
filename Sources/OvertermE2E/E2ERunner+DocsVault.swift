#if E2E
import AppKit

/// A checkout's `docs/` as a second vault (NOTE-N10), in the `notes`
/// scenario: the panel on it, labelled so, its links and backlinks and the
/// reading view as a vault's, the app's vault unchanged, nothing written
/// into the checkout, agents' notes tools not reaching it, and back.
extension E2ERunner {
    func docsVaultChecks() async {
        let notes = app.notes
        let appRoot = notes.vault.root
        let checkout = scratch.appendingPathComponent("shop-api", isDirectory: true)
        let docs = checkout.appendingPathComponent("docs", isDirectory: true)
        try? FileManager.default.createDirectory(at: docs.appendingPathComponent("guides"), withIntermediateDirectories: true)
        try? "# Docs\n\nStart with [[Setup]].\n".write(to: docs.appendingPathComponent("Index.md"), atomically: true, encoding: .utf8)
        try? "# Setup\n\nRun quokka-setup.\n".write(to: docs.appendingPathComponent("guides/Setup.md"), atomically: true, encoding: .utf8)
        let before = (try? FileManager.default.subpathsOfDirectory(atPath: checkout.path).sorted()) ?? []

        app.notesVaults.checkout = checkout
        check("the header offers the checkout's docs", app.notesVaults.docsOffer?.lastPathComponent == "docs")
        check("Open Docs as a vault", app.showDocsVault(of: checkout))
        guard let model = NotesModel.owning(docs.appendingPathComponent("Index.md")), model.isDocs else {
            return check("the docs are a vault of their own", false)
        }
        check("the panel shows the docs vault", app.panelNotes === model)
        check("which reads them", await eventually(5) { model.visible && model.tree?.allNotes.count == 2 })
        check("while the app's vault stops reading for this window", !notes.visible)
        check("its links mean what Obsidian's say", model.index.backlinks(of: "guides/Setup.md").map(\.source) == ["Index.md"])
        check("the app's vault is unchanged", notes.vault.root == appRoot && !notes.isDocs)
        if let sidebar = app.sidebarItem?.viewController.view {
            check(
                "the header names the checkout's docs, with a book",
                await eventually(3) {
                    let said = Self.accessibilityElementTexts(sidebar)
                    // Its name as drawn (uppercased), with the book before it.
                    return said.contains { $0.caseInsensitiveCompare("shop-api docs") == .orderedSame } && said.contains("Closed book")
                }, "\(Self.accessibilityElementTexts(sidebar))")
        }

        // A note of it in the editor is a note, read in its vault.
        let index = docs.appendingPathComponent("Index.md")
        app.openNote(index)
        guard let editor = app.editor else { return check("editor exists", false) }
        check("a docs note opens as a note", await eventually(3) { editor.active?.url?.lastPathComponent == "Index.md" && editor.active?.isNote == true })
        check("the editor reads it in the docs vault", editor.notes === model)

        // Agents' notes tools reach the app's vault only.
        let found = try? await NotesMCP.call("notes_search", ["query": "quokka-setup"], notes: notes)
        let said = ((found?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        check("agents' notes tools don't reach a checkout's docs", !said.contains("Setup.md"), said)

        check(
            "nothing of Overterm's is written into the checkout",
            ((try? FileManager.default.subpathsOfDirectory(atPath: checkout.path).sorted()) ?? []) == before)

        editor.filesRemoved(at: index)
        app.showAppVault()
        check("back on the app's vault", await eventually(3) { self.app.panelNotes === notes && notes.visible && !model.visible })
        app.notesVaults.checkout = nil
    }
}
#endif
