#if E2E
import AppKit

/// Run… on a file (EDIT-N5): in a checkout of its own, the file tree's
/// Run… lists a Makefile target and a snippet with `{{file}}`; choosing
/// one types the filled line into the selected terminal and runs nothing.
/// ⌘K offers it for the editor's file, and a tab at a Terraform ask is
/// never typed into.
extension E2ERunner {
    func runOnFileScenario() async {
        let repo = scratch.appendingPathComponent("run-on-file")
        let file = repo.appendingPathComponent("src/app.txt")
        // Short names, in the checkout: the typed line fits on one row of the screen.
        let made = repo.appendingPathComponent("built.out")
        let catted = repo.appendingPathComponent("cat.out")
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? "hello\n".write(to: file, atomically: true, encoding: .utf8)
        try? "include missing.mk\n.PHONY: build\nbuild: ## Build it\n\techo built > built.out\n%.o: %.c\n\tcc -c $<\n"
            .write(to: repo.appendingPathComponent("Makefile"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        let snippet = Snippet(name: "e2e cat the file", command: "cat {{file}} > cat.out")
        app.snippets.upsert(snippet)
        app.snippets.upsert(Snippet(name: "e2e not about a file", command: "echo {{service}}"))

        let titles = RowMenuEntry.titles(SidebarRowMenus.file(file, isDirectory: false, actions: app.fileTreeActions, opener: app.opener))
        check("a file's row menu has Run…", titles.contains("Run…"), "\(titles)")

        // A tab whose shell is in the checkout: the line goes as it is.
        app.newTab(in: repo, typing: "")
        await settledPrompt()
        guard let tab = app.store.selected else { return check("a terminal tab", false) }
        let real = { (path: String?) in path.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } }
        guard await eventually(10, { real(tab.terminal.workingDirectory) == real(repo.path) }) else {
            return check("a terminal tab in the checkout", false, tab.terminal.workingDirectory ?? "none")
        }
        let pane = tab.terminal

        func open() async -> RunOnFileModel? {
            app.runOnFile(file)
            _ = await eventually(5) { self.app.runOnFileShown != nil && self.window.attachedSheet != nil }
            return app.runOnFileShown
        }

        // The list: the target, the snippet; not the pattern rule, not the other snippet.
        guard let model = await open() else { return check("Run… opens its sheet", false) }
        let listed = model.choices.map(\.title)
        check("Run… lists the Makefile's target", listed.contains("make build"), "\(listed)")
        check("…and the snippet about a file", listed.contains(snippet.name), "\(listed)")
        check("…but no pattern rule, nor a snippet without a file field", !listed.contains { $0.contains("%") } && !listed.contains("e2e not about a file"), "\(listed)")
        check(
            "the snippet's line is shown filled, the path relative to the checkout",
            model.choices.first { $0.title == snippet.name }?.detail == "cat src/app.txt > cat.out",
            model.choices.first { $0.title == snippet.name }?.detail ?? "none")
        check("the sheet names the tab it types into", model.target.contains("“\(tab.title)”"), model.target)

        // Chosen: typed, not run.
        guard let choice = model.choices.first(where: { $0.title == snippet.name }) else { return }
        model.choose(choice)
        check("the sheet goes once a line is chosen", await eventually(3) { self.window.attachedSheet == nil })
        check(
            "the filled line is typed into the terminal",
            await eventually(5) { pane.visibleText?.contains("cat src/app.txt > cat.out") == true },
            String((pane.visibleText ?? "").suffix(300)))
        await pause(1.5)
        check("…and not run: Return is the person's", !FileManager.default.fileExists(atPath: catted.path))
        pane.pressControlC()
        await settledPrompt()

        // A target the same way.
        guard let second = await open(), let build = second.choices.first(where: { $0.title == "make build" }) else {
            return check("Run… again", false)
        }
        second.choose(build)
        check("a target's line is typed", await eventually(5) { pane.visibleText?.contains("make build") == true }, String((pane.visibleText ?? "").suffix(300)))
        await pause(1.5)
        check("…and not run", !FileManager.default.fileExists(atPath: made.path))
        pane.pressControlC()
        await settledPrompt()

        // ⌘K's row for the editor's file.
        app.openInEditor(file)
        _ = await eventually(5) { self.app.editor?.runnableFile?.lastPathComponent == "app.txt" }
        check(
            "⌘K offers Run… on the editor's file", app.runOnFilePaletteItems().first?.title == "Run… on app.txt",
            app.runOnFilePaletteItems().map(\.title).joined(separator: ", "))

        // A tab waiting at Terraform's own question: nothing typed, said.
        pane.insertText(
            "printf 'Do you really want to destroy all resources?\\n  Terraform will destroy all your managed infrastructure.\\n\\n  Enter a value: '; read answer")
        pane.pressReturn()
        let asking = await eventually(5) { self.app.terraformAsking(tab) }
        check("the tab is at a Terraform ask", asking, String((pane.visibleText ?? "").suffix(300)))
        if asking {
            app.runOnFile(file)
            check("Run… there says why nothing is typed", await eventually(3) { self.sheetTexts().contains { $0.contains("Terraform is waiting") } }, "\(sheetTexts())")
            check("…and opens no list", app.runOnFileShown == nil)
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
        }
        pane.pressControlC()
        for item in app.snippets.snippets { app.snippets.delete(item) }
    }
}
#endif
