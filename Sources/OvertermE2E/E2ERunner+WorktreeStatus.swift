#if E2E
import AppKit
import Foundation

/// GIT-N6: Overgit's Worktrees says each worktree's own state — ahead and
/// behind its base, what it hasn't committed, its last commit's age — read
/// only while it shows; and its verbs act in that worktree, not the
/// selected tab's checkout.
extension E2ERunner {
    func worktreeStatusChecks(repo: URL, remotes: [URL]) async {
        let path = scratch.appendingPathComponent("opsrepo-wt-status")
        try? await git(["worktree", "add", "-q", "-b", "feat/wt-status", path.path, "main"], in: repo)
        try? await git(["config", "user.email", "ada@example.com"], in: path)
        try? await git(["config", "user.name", "Ada"], in: path)
        try? "let status = 1\n".write(to: path.appendingPathComponent("status.swift"), atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: path)
        try? await git(["commit", "-q", "-m", "Status"], in: path)
        try? "let status = 2\nlet more = 3\n".write(to: path.appendingPathComponent("status.swift"), atomically: true, encoding: .utf8)
        await app.worktrees.refresh()
        guard let worktree = app.worktrees.worktrees.first(where: { $0.branch == "feat/wt-status" }) else {
            return check("the linked worktree is listed", false, "\(app.worktrees.worktrees.map(\.branch))")
        }

        app.sidebarPanel.panel = .git
        if !app.overgit.isExpanded(.worktrees) { app.overgit.toggle(.worktrees) }
        app.worktrees.readStatuses(force: true)
        check(
            "its state is read: ahead of its base, its edit uncommitted",
            await eventually(10) {
                let status = self.app.worktrees.statuses[worktree.path]
                return status?.ahead != nil && status?.isDirty == true && status?.lastCommit != nil
            }, "\(String(describing: app.worktrees.statuses[worktree.path]))")
        // As many ahead as git counts against the base it named.
        let status = app.worktrees.statuses[worktree.path]
        let counted = Int(((try? await Git.run(["rev-list", "--count", "\(status?.base ?? "main")..HEAD"], in: path)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines))
        check("as many ahead as git counts", counted != nil && status?.ahead == counted, "\(String(describing: status?.ahead)) vs \(String(describing: counted))")
        let summary = status?.summary(now: Date()) ?? ""
        check("the row says it: ↑N, +2 −1, its age", summary.hasPrefix("↑\(counted ?? -1) · +2 −1 · "), summary)
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "drawn under the worktree's name",
                await eventually(5) { Self.accessibilityPress("worktree.state.\(worktree.displayName)", in: sidebar, press: false) })
            Self.accessibilityTree(false)
        }

        // Update from Base asks first; cancelled, nothing merges.
        let before = ((try? await Git.run(["rev-parse", "HEAD"], in: path)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        app.updateWorktreeFromBase(worktree)
        let asked = await eventually(5) { self.app.window?.attachedSheet != nil }
        check("Update from Base asks first, naming the base", asked && sheetTexts().contains { $0.hasPrefix("Merge ") && $0.contains("into feat/wt-status") }, "\(sheetTexts())")
        _ = clickSheetButton("Cancel")
        _ = await eventually(3) { self.app.window?.attachedSheet == nil }
        let after = ((try? await Git.run(["rev-parse", "HEAD"], in: path)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        check("…and cancelled, nothing is merged", before == after)

        // Push publishes that worktree's branch, not the checkout's — to
        // the remote git would push it to (remote.pushDefault is set here).
        app.pushWorktree(worktree)
        var published = false
        for _ in 0..<50 where !published {
            for remote in remotes where !published {
                published = !(((try? await Git.run(["branch", "--list", "feat/wt-status"], in: remote)) ?? "").isEmpty)
            }
            if !published { await pause(0.2) }
        }
        check("Push publishes its branch", published)

        // Review opens its branch against the base.
        app.reviewWorktree(worktree)
        check("Review opens a review of its branch", await eventually(5) { self.app.shownReview != nil })
        if let tab = app.store.selected, app.shownReview != nil { app.closeTabsWithoutAsking([tab]) }
        try? await git(["worktree", "remove", "--force", path.path], in: repo)
        await app.worktrees.refresh()
    }
}
#endif
