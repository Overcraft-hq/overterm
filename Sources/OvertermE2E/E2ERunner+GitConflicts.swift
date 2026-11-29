#if E2E
import AppKit

/// Overgit's Conflicts group (GIT-U5): a merge stopped on three conflicts —
/// two both changed, one deleted here — counted "N of M resolved", each
/// opened at its first conflict, one taken from theirs, one edited and
/// marked resolved, the deleted one kept deleted; the agent's brief; then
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

        // One edited by hand: its markers gone, marked resolved.
        write("app.swift", "let a = 1\nlet b = 23\n")
        await diff.refresh()
        check("no markers left, it says so", diff.conflicts?.markers["app.swift"]?.conflicts == 0, "\(String(describing: diff.conflicts?.markers))")
        if let app = diff.conflicts?.unresolved.first(where: { $0.path == "app.swift" }) { await diff.markResolved(app) }
        check("Mark Resolved stages it", await eventually(10) { diff.conflicts?.counter == "2 of 3 resolved" }, diff.conflicts?.counter ?? "none")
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
