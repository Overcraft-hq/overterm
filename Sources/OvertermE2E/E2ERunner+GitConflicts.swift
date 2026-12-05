#if E2E
import AppKit

/// Overgit's Conflicts group (GIT-U5): a merge stopped on three conflicts —
/// two both changed, one deleted here — counted "N of M resolved", each
/// opened at its first conflict, one taken from theirs, one resolved in
/// the editor's conflict bar (GIT-N5) and marked resolved there, the deleted one kept deleted; the agent's brief; then
/// Continue, and the group gone.
extension E2ERunner {
    package func gitConflictsScenario() async {
        let repo = scratch.appendingPathComponent("conflicts")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for (key, value) in [("user.email", "ada@example.com"), ("user.name", "Ada")] { try? await git(["config", key, value], in: repo) }
        func write(_ name: String, _ text: String) { try? text.write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        func read(_ name: String) -> String? { try? String(contentsOf: repo.appendingPathComponent(name), encoding: .utf8) }
        func commit(_ message: String) async {
            try? await git(["add", "-A"], in: repo)
            try? await git(["commit", "-q", "-m", message], in: repo)
        }
        write("app.swift", "let a = 1\nlet b = 1\n")
        write("cart.swift", "let total = 0\n")
        write("old.swift", "let old = 1\n")
        await commit("Start")
        try? await git(["checkout", "-q", "-b", "feature/cart"], in: repo)
        write("app.swift", "let a = 1\nlet b = 2\n")
        write("cart.swift", "let total = 2\n")
        write("old.swift", "let old = 2\n")
        await commit("Theirs")
        try? await git(["checkout", "-q", "main"], in: repo)
        write("app.swift", "let a = 1\nlet b = 3\n")
        write("cart.swift", "let total = 3\n")
        try? await git(["rm", "-q", "old.swift"], in: repo)
        await commit("Ours")

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }
        app.showOvergit(nil)
        let diff = app.diff
        check("nothing in conflict at first", diff.conflicts == nil)

        let merged = await app.overgit(.merge("feature/cart"))
        if let window = app.window, let sheet = window.attachedSheet { window.endSheet(sheet) }
        check("the merge stops on its conflicts", !merged && app.overgit.inProgress == .merge)
        let listed = await eventually(10) { diff.conflicts?.unresolved.count == 3 }
        check(
            "Changes counts them: 0 of 3 resolved", listed && diff.conflicts?.counter == "0 of 3 resolved" && diff.conflicts?.operation == .merge,
            diff.conflicts?.counter ?? "none")
        let app = diff.conflicts?.unresolved.first { $0.path == "app.swift" }
        let old = diff.conflicts?.unresolved.first { $0.path == "old.swift" }
        check(
            "each says what the sides did, and how many conflicts",
            app.map { diff.conflicts?.detail(of: $0) } == "both changed · 1 conflict" && old.map { diff.conflicts?.detail(of: $0) } == "deleted here",
            "\(diff.conflicts.map { c in c.unresolved.map { c.detail(of: $0) } } ?? [])")
        check("a conflicted file is under Conflicts alone, not Staged too", diff.files.filter { $0.kind == .conflicted }.count == 3)

        // A click opens it at its first conflict.
        var opened: (String, Int?)?
        self.app.conflictOpenRecorder = { opened = ($0, $1) }
        if let app { self.app.openConflict(app) }
        check("app.swift opens at line 2, its first marker", opened?.0 == "app.swift" && opened?.1 == 2, "\(String(describing: opened))")
        self.app.conflictOpenRecorder = nil

        // Ask the agent: the brief names every file, and leaves Continue to the person.
        var brief: String?
        self.app.reviewNotesRecorder = { text, _ in brief = text }
        self.app.askToResolveConflicts()
        self.app.reviewNotesRecorder = nil
        check(
            "Ask to Resolve's brief names the files and the merge",
            brief?.contains("- cart.swift (both changed · 1 conflict)") == true && brief?.contains("- old.swift (deleted here)") == true
                && brief?.contains("git merge --continue") == true, brief ?? "nil")

        // Theirs taken for one.
        if let cart = diff.conflicts?.unresolved.first(where: { $0.path == "cart.swift" }) { await diff.take(.theirs, of: cart) }
        check("Take Theirs: their version, resolved", await eventually(10) { diff.conflicts?.counter == "1 of 3 resolved" }, diff.conflicts?.counter ?? "none")
        check("the file is theirs", read("cart.swift") == "let total = 2\n", read("cart.swift") ?? "nil")

        // One resolved in the editor (GIT-N5): the bar over its markers,
        // Accept Both one undoable edit, then Mark Resolved — saved and staged.
        if let editor = self.app.editor {
            let url = repo.appendingPathComponent("app.swift")
            self.app.openInEditor(url, line: diff.firstConflictLine(of: "app.swift"))
            let shown = await eventually(10) { editor.active?.url?.lastPathComponent == "app.swift" && editor.conflictHunks.count == 1 }
            check("the editor reads the file's one conflict", shown, "\(editor.conflictHunks.count)")
            check(
                "the bar says which and offers Accept Ours / Theirs / Both",
                !editor.conflictBar.isHidden && editor.conflictBar.message == "Conflict 1 of 1 · ours HEAD, theirs feature/cart"
                    && Self.accessibilityElementTexts(editor.conflictBar).contains("Accept Both"),
                "\(editor.conflictBar.message) \(Self.accessibilityElementTexts(editor.conflictBar))")
            check("Mark Resolved waits while markers are left", !editor.conflictBar.canMarkResolved)
            check("each side's lines shaded", editor.textView.conflictShades.contains { $0.part == .ours } && editor.textView.conflictShades.contains { $0.part == .theirs })
            // Three panes: ours, the result, theirs side by side.
            editor.perform("editor.conflictPanes")
            check("Three Panes lays ours and theirs beside the result", editor.showsConflictPanes && editor.conflictBar.message.hasPrefix("Conflict 1 of 1"))
            let laid = await eventually(5) { editor.oursPane.frame.width > 50 && editor.theirsPane.frame.width > 50 }
            check(
                "each side a third of the editor", laid && abs(editor.oursPane.frame.width - editor.theirsPane.frame.width) < 2,
                "\(editor.oursPane.frame) \(editor.theirsPane.frame)")
            check(
                "ours is the file with our side taken, its conflict shaded",
                editor.oursPane.textView.string == "let a = 1\nlet b = 3\n" && editor.oursPane.heading == "Ours · HEAD"
                    && editor.oursPane.shadedRanges == [NSRange(location: 10, length: 10)],
                "\(editor.oursPane.textView.string.debugDescription) \(editor.oursPane.heading) \(editor.oursPane.shadedRanges)")
            check(
                "theirs likewise", editor.theirsPane.textView.string == "let a = 1\nlet b = 2\n" && editor.theirsPane.heading == "Theirs · feature/cart",
                "\(editor.theirsPane.textView.string.debugDescription) \(editor.theirsPane.heading)")
            check("the result keeps its markers between them", editor.textView.string.contains("<<<<<<<") && editor.oursPane.canAccept)
            editor.theirsPane.onAccept?()
            check("Accept on theirs takes it in the result", editor.textView.string == "let a = 1\nlet b = 2\n", editor.textView.string)
            check("no conflict left: the file alone again", !editor.showsConflictPanes)
            try? await Task.sleep(nanoseconds: 100_000_000)
            editor.undo()
            check("⌘Z brings the conflict back", editor.conflictHunks.count == 1 || ConflictHunks.parse(editor.textView.string as NSString).count == 1)
            editor.updateConflicts()
            try? await Task.sleep(nanoseconds: 100_000_000)
            editor.acceptConflict(.both)
            check("Accept Both keeps ours, then theirs", editor.textView.string == "let a = 1\nlet b = 3\nlet b = 2\n", editor.textView.string)
            editor.undo()
            check("⌘Z brings the conflict back", ConflictHunks.parse(editor.textView.string as NSString).count == 1, editor.textView.string)
            editor.redo()
            editor.updateConflicts()
            check("no markers left: Mark Resolved offered", editor.conflictHunks.isEmpty && editor.conflictBar.canMarkResolved)
            editor.markConflictResolved()
            check("Mark Resolved saves the file", read("app.swift") == "let a = 1\nlet b = 3\nlet b = 2\n", read("app.swift") ?? "nil")
            check("and stages it", await eventually(10) { diff.conflicts?.counter == "2 of 3 resolved" }, diff.conflicts?.counter ?? "none")
            check("the bar goes once git has it", await eventually(5) { editor.conflictBar.isHidden })
        } else {
            check("the window has an editor", false)
        }
        check("the resolved are listed as resolved", diff.conflicts?.resolved == ["app.swift", "cart.swift"], "\(diff.conflicts?.resolved ?? [])")

        // The one deleted here stays deleted: ours has no version.
        if let old = diff.conflicts?.unresolved.first(where: { $0.path == "old.swift" }) { await diff.take(.ours, of: old) }
        check("Keep main's Deletion removes it", await eventually(10) { diff.conflicts?.counter == "3 of 3 resolved" }, diff.conflicts?.counter ?? "none")
        check("and the file is gone", read("old.swift") == nil)

        await eventually(5) { self.app.overgit.running == nil }
        let continued = await self.app.overgit(.continueOperation)
        check("Continue commits the merge", continued && self.app.overgit.inProgress == nil)
        check("and the group is gone", await eventually(10) { diff.conflicts == nil })
        let parents = ((try? await Git.run(["rev-list", "--parents", "-n", "1", "HEAD"], in: repo)) ?? "").split(separator: " ").count
        check("HEAD is the merge commit", parents == 3, "\(parents)")
    }
}
#endif
