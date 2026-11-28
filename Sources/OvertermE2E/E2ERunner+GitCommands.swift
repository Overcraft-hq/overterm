#if E2E
import AppKit

/// View ▸ Git (GIT-U2): Fetch, Pull, Push and Commit… from the menu — and
/// so ⌘K and their keys — in the tab's checkout, with Overgit not open;
/// the checkout's branches as ⌘K's Check Out rows.
extension E2ERunner {
    package func gitCommandsScenario() async {
        let remote = scratch.appendingPathComponent("commands-remote.git")
        let repo = scratch.appendingPathComponent("commands")
        let other = scratch.appendingPathComponent("commands-other")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "--bare", remote.path], in: scratch)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for (key, value) in [("user.email", "ada@example.com"), ("user.name", "Ada")] { try? await git(["config", key, value], in: repo) }
        func write(_ folder: URL, _ name: String, _ text: String) { try? text.write(to: folder.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        write(repo, "app.swift", "let a = 1\n")
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "Start"], in: repo)
        try? await git(["remote", "add", "origin", remote.path], in: repo)
        try? await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try? await git(["branch", "feature/cart"], in: repo)
        // Someone else's commit on main.
        try? await git(["clone", "-q", "-b", "main", remote.path, other.path], in: scratch)
        for (key, value) in [("user.email", "grace@example.com"), ("user.name", "Grace")] { try? await git(["config", key, value], in: other) }
        write(other, "theirs.txt", "theirs\n")
        try? await git(["add", "-A"], in: other)
        try? await git(["commit", "-q", "-m", "Theirs"], in: other)
        try? await git(["push", "-q", "origin", "main"], in: other)
        // …and a branch of theirs this checkout has never had.
        try? await git(["push", "-q", "origin", "main:refs/heads/feature/theirs"], in: other)

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }
        check("Overgit isn't on screen", app.overgit.visible == false)

        let titles = ["Fetch", "Pull", "Pull with Rebase", "Push", "Commit…", "Stash Changes…", "New Branch…", "Check Out Branch…"]
        let items = titles.map { menuItem("View", $0) }
        check("View ▸ Git has every command", items.allSatisfy { $0 != nil }, "\(zip(titles, items).filter { $0.1 == nil }.map(\.0))")
        let keys = items.compactMap { $0 }.map { PaletteCommands.key(of: $0) ?? "-" }
        check("each with its key, Check Out none", keys == ["⌃⌥⌘F", "⌃⌥⌘P", "⌃⌥⇧⌘P", "⌃⌥⌘U", "⌃⌥⌘C", "⌃⌥⌘S", "⌃⌥⌘B", "-"], "\(keys)")
        check("they are enabled in a checkout", items.compactMap { $0 }.allSatisfy { app.validateMenuItem($0) })

        func sha(_ ref: String, in folder: URL) async -> String {
            ((try? await Git.run(["rev-parse", ref], in: folder)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let theirs = await sha("main", in: other)
        if let fetch = items[0] { perform(fetch) }
        let fetched = await eventuallyAsync(10) { await sha("origin/main", in: repo) == theirs }
        check("Fetch brings the remote's commit", fetched)
        await eventually(5) { self.app.overgit.running == nil }
        if let pull = items[1] { perform(pull) }
        check("Pull lands it", await eventually(10) { FileManager.default.fileExists(atPath: repo.appendingPathComponent("theirs.txt").path) })

        // Commit…: the changes pane, on the uncommitted changes, its composer open.
        await eventually(5) { self.app.overgit.running == nil }
        write(repo, "app.swift", "let a = 2\n")
        let diff = app.diff
        check("the change is listed", await eventually(10) { diff.files.map(\.path) == ["app.swift"] }, "\(diff.files.map(\.path))")
        if let commit = items[4] { perform(commit) }
        check("Commit… opens the changes pane's composer", diff.composing && app.rightPane.mode == .changes && app.diffItem?.isCollapsed == false)
        diff.commitDraft = "Change a"
        let committed = await diff.commitDraftNow()
        check("its Commit commits", committed, diff.actionError ?? "")
        await eventually(5) { self.app.overgit.running == nil }
        if let push = items[3] { perform(push) }
        let pushed = await eventuallyAsync(10) { ((try? await Git.run(["log", "-1", "--format=%s", "main"], in: remote)) ?? "").contains("Change a") }
        check("Push sends it", pushed)

        await eventually(5) { self.app.overgit.running == nil && diff.files.isEmpty }
        diff.composing = false

        // ⌘K's Check Out rows, Overgit never shown: ⌘K reads the branches
        // as it opens — the other local one, then the remote one not here.
        check("Overgit has read no branches", app.overgit.visible == false && app.overgit.branches.isEmpty)
        app.showPalette(nil)
        let rows = await eventually(10) { self.app.branchPaletteItems().count == 2 }
        check(
            "⌘K offers the other branch and the remote one", rows && app.branchPaletteItems().map(\.title) == ["Check Out feature/cart", "Check Out origin/feature/theirs"],
            "\(app.branchPaletteItems().map(\.title))")
        app.palette.query = "check out origin"
        let listed = await eventually(5) { self.app.palette.results.contains { $0.title == "Check Out origin/feature/theirs" } }
        check("as rows of the open palette", listed, "\(app.palette.results.prefix(5).map(\.title))")
        app.hidePalette()
        app.branchPaletteItems().last?.perform(true, [:])
        check("a remote one is checked out as a branch tracking it", await eventually(10) { diff.branch == "feature/theirs" }, diff.branch ?? "nil")
        let tracked = await TerminalWindowController.upstream(in: repo)
        check("and tracks it — Push asks git, not the panel", tracked == "origin/feature/theirs", tracked ?? "nil")

        if let checkOut = items[7] { perform(checkOut) }
        check("Check Out Branch… opens Overgit on its branches", app.overgit.visible && app.overgit.isExpanded(.branches))
        let local = await eventually(10) { self.app.branchPaletteItems().contains { $0.title == "Check Out feature/cart" } }
        check("its rows are ⌘K's too", local, "\(app.branchPaletteItems().map(\.title))")
        app.branchPaletteItems().first { $0.title == "Check Out feature/cart" }?.perform(true, [:])
        check("and checks it out", await eventually(10) { diff.branch == "feature/cart" }, diff.branch ?? "nil")
    }
}
#endif
