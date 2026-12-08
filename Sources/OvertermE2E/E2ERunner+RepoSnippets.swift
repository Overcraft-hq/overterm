#if E2E
import AppKit

/// A repository's own snippets (EDIT-N6): in a checkout holding
/// `.overterm/snippets.json`, the Snippets panel lists them above your own,
/// labelled; ⌘K's row runs one; Run… lists the one about a file; Save to
/// and Move to This Repository… are asked, and write the file with the
/// rest of it kept; a broken file is said with its line; a tab in no
/// checkout has none.
extension E2ERunner {
    func repoSnippetsChecks() async {
        let repo = scratch.appendingPathComponent("repo-snippets")
        let folder = repo.appendingPathComponent(".overterm")
        let file = folder.appendingPathComponent("snippets.json")
        let ran = out("repo-ran")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? "hello\n".write(to: repo.appendingPathComponent("notes.txt"), atomically: true, encoding: .utf8)
        let original = """
            {
              "snippets": [
                { "name": "e2e repo run", "command": "echo repo-ran > \(ran.path)", "description": "Writes a file", "group": "E2E" },
                { "name": "e2e repo cat", "command": "cat {{file}}" }
              ]
            }

            """
        try? original.write(to: file, atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)

        let real = { (url: URL?) in url.map { $0.resolvingSymlinksInPath().standardizedFileURL.path } }
        app.newTab(in: repo, typing: "")
        await settledPrompt()
        check(
            "a tab in the checkout follows its snippets file",
            await eventually(10) { real(self.app.repoSnippets.root) == real(repo) }, app.repoSnippets.root?.path ?? "none")
        app.showSidebarPanel(.snippets)
        app.sidebarPanel.snippetsSection = .snippets
        let names = { self.app.repoSnippets.snippets.map(\.name) }
        check(
            "the Snippets panel lists the repository's, in the file's order",
            await eventually(5) { names() == ["e2e repo run", "e2e repo cat"] }, "\(names())")
        check("labelled with the repository", app.repoSnippets.label == "repo-snippets", app.repoSnippets.label ?? "none")
        check(
            "the keyboard walks the repository's first", app.keySnippetList.prefix(2).map(\.name) == ["e2e repo cat", "e2e repo run"],
            "\(app.keySnippetList.map(\.name))")
        if let root = window.contentView {
            Self.accessibilityTree(true)
            check(
                "the panel has the repository's section", await eventually(3) { Self.accessibilityPress("snippets.repo", in: root, press: false) })
            Self.accessibilityTree(false)
        }

        // ⌘K: the row, labelled, runs it.
        app.showPalette(nil)
        app.palette.query = "e2e repo run"
        let row = app.palette.results.first { $0.id.hasPrefix("rs.") && $0.title == "e2e repo run" }
        check("⌘K lists the repository's snippet", row != nil, "\(app.palette.results.map(\.id))")
        check("labelled with the repository", row?.subtitle?.hasPrefix("repo-snippets · ") == true, row?.subtitle ?? "none")
        app.hidePalette()
        await settledPrompt()
        row?.perform(true, [:])
        check(
            "and Return runs it", await eventually(5) { (try? String(contentsOf: ran, encoding: .utf8)) == "repo-ran\n" })

        // Run… on a file: the repository's snippet about a file is one of its choices.
        app.runOnFile(repo.appendingPathComponent("notes.txt"))
        _ = await eventually(15) { self.app.runOnFileShown != nil && self.window.attachedSheet != nil }
        let choice = app.runOnFileShown?.choices.first { $0.title == "e2e repo cat" }
        check("Run… lists the repository's snippet about a file", choice?.detail == "cat notes.txt", "\(app.runOnFileShown?.choices.map(\.title) ?? [])")
        check("under the repository's name", choice?.group == "repo-snippets's Snippets", choice?.group ?? "none")
        app.runOnFileShown?.cancel()
        guard await eventually(5, { self.window.attachedSheet == nil }) else { return check("the Run… sheet goes", false) }

        // Save to This Repository…: asked, naming the file; No writes nothing.
        let mine = Snippet(name: "e2e mine", command: "echo mine")
        app.snippets.upsert(mine)
        let titles = RowMenuEntry.titles(app.snippetMenu(mine))
        check("your snippet's menu offers the repository", titles.contains("Save to This Repository…") && titles.contains("Move to This Repository…"), "\(titles)")
        let refused = Task { await self.app.saveSnippetToRepository(mine, move: false) }
        check("Save to This Repository… asks first", await eventually(5) { self.window.attachedSheet != nil })
        check("naming the file", sheetTexts().contains { $0.contains(".overterm/snippets.json") }, "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        check("Cancel writes nothing", await refused.value == false && (try? String(contentsOf: file, encoding: .utf8)) == original)
        let saved = Task { await self.app.saveSnippetToRepository(mine, move: false) }
        _ = await eventually(5) { self.window.attachedSheet != nil }
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        let written = await saved.value
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        let kept = String(original[..<original.range(of: "\n  ]\n}\n")!.lowerBound])
        check("Save writes it into the file", written && text.contains("\"name\": \"e2e mine\""), text)
        check("the rest of the file kept as it was", text.hasPrefix(kept) && text.hasSuffix("\n  ]\n}\n"), text)
        check("your own snippet stays", app.snippets.snippets.contains { $0.id == mine.id })
        check("the panel follows the file", await eventually(5) { names().last == "e2e mine" }, "\(names())")

        // Move to This Repository…: written, then out of your own.
        let moving = Snippet(name: "e2e moved", command: "echo moved")
        app.snippets.upsert(moving)
        let moved = Task { await self.app.saveSnippetToRepository(moving, move: true) }
        _ = await eventually(5) { self.window.attachedSheet != nil }
        check("Move asks too", sheetTexts().contains { $0.contains("leaves your own snippets") }, "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "Move writes it and takes it out of yours",
            await moved.value && !app.snippets.snippets.contains { $0.id == moving.id }
                && ((try? String(contentsOf: file, encoding: .utf8)) ?? "").contains("e2e moved"))
        check(
            "nothing else written in the checkout",
            (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) == ["snippets.json"])

        // Broken: said with its line, your own still listed.
        try? "{\n  \"snippets\": [\n    oops\n  ]\n}\n".write(to: file, atomically: true, encoding: .utf8)
        check(
            "a broken file is said, with its line",
            await eventually(5) {
                if case .broken(let problem) = self.app.repoSnippets.state { return problem.line == 3 }
                return false
            }, "\(app.repoSnippets.state)")
        check("and your own are still listed", app.snippets.snippets.contains { $0.id == mine.id })
        let refusedBroken = Task { await self.app.saveSnippetToRepository(mine, move: false) }
        check("a broken file is never written over", await refusedBroken.value == false)
        _ = await eventually(5) { self.window.attachedSheet != nil }
        check("…and says why, without asking", sheetTexts().contains { $0.contains("doesn't read as JSON") }, "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        check("the broken file is as it was", (try? String(contentsOf: file, encoding: .utf8)) == "{\n  \"snippets\": [\n    oops\n  ]\n}\n")

        // A tab in no checkout: only your own.
        let plain = scratch.appendingPathComponent("repo-snippets-none")
        try? FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        app.newTab(in: plain, typing: "")
        await settledPrompt()
        check("a tab in no checkout has no repository snippets", await eventually(10) { self.app.repoSnippets.root == nil })
        app.showPalette(nil)
        app.palette.query = "e2e"
        check("…nor ⌘K rows", !app.palette.results.contains { $0.id.hasPrefix("rs.") }, "\(app.palette.results.map(\.id))")
        app.hidePalette()
        for snippet in app.snippets.snippets { app.snippets.delete(snippet) }
    }
}
#endif
