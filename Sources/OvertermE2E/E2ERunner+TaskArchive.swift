#if E2E
import AppKit
import Foundation

/// #61: Archive Task asks first and refuses what isn't committed unless
/// the box is ticked; archived, the worktree is gone, the branch kept with
/// the work committed to it, the record on the board as archived; Restore
/// makes the worktree again — at a free place when its old one is taken —
/// and opens its tab, its agent's conversation resumed.
extension E2ERunner {
    func taskArchiveChecks(repo: URL) async {
        let text = "Arşivlenecek görev"
        do {
            try await app.createTask(repo: repo, branch: "feat/archived", base: "main", agent: nil, task: text)
        } catch {
            return check("New Task to archive", false, error.localizedDescription)
        }
        let url = scratch.appendingPathComponent("proj-wt-feat-archived")
        let path = TaskRecord.key(url)
        let session = "00000000-0000-4000-8000-00000000a7c1"
        if var record = TaskRecords.shared.record(for: path) {
            record.agent = .claude
            record.session = session
            TaskRecords.shared.started(record)
        }
        try? "work\n".write(to: url.appendingPathComponent("wip.txt"), atomically: true, encoding: .utf8)
        await app.worktrees.refresh()
        guard let worktree = app.worktrees.worktrees.first(where: { $0.path.standardizedFileURL == url.standardizedFileURL }) else {
            return check("the task's worktree is listed", false)
        }
        guard let tab = app.store.selected else { return check("the task's tab", false) }
        check("the tab menu offers Archive Task…", app.archiveTaskMenuItem(for: tab)?.title == TerminalWindowController.archiveTaskTitle)

        // Asked first, as closing is: the box to commit what isn't committed.
        app.archiveTask(worktree)
        let asked = await eventually(5) { self.sheetTexts().contains { $0.hasPrefix("Archive “") } }
        check("Archive Task asks first", asked, "\(sheetTexts())")
        let box = Self.find(NSButton.self, in: window.attachedSheet?.contentView) { $0.accessibilityIdentifier() == "archiveTask.commit" }
        check("…with a box to commit its uncommitted file, unticked", box?.state == .off && box?.title.contains("1 file") == true, box?.title ?? "none")
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        check("Cancel leaves the worktree", FileManager.default.fileExists(atPath: path))

        // Not ticked: refused, with the reason; nothing removed.
        let refused = await app.performArchiveTask(worktree, commit: false, goOn: true)
        let reason = sheetTexts().joined(separator: " ")
        check("uncommitted work is refused unless ticked, said why", !refused && reason.contains("not committed"), reason)
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        check(
            "…leaving the worktree and its record as they were",
            FileManager.default.fileExists(atPath: path) && TaskRecords.shared.record(for: path)?.isArchived == false)

        // Ticked: committed to the branch, the worktree removed, the record archived.
        let archived = await app.performArchiveTask(worktree, commit: true, goOn: true)
        check("ticked, it is archived", archived, sheetTexts().joined(separator: " "))
        check("its worktree is removed", !FileManager.default.fileExists(atPath: path))
        check("its tabs are closed", !app.store.tabs.contains { $0.workingDirectory == path })
        let branch = (try? await Git.run(["rev-parse", "--verify", "--quiet", "refs/heads/feat/archived"], in: repo)) ?? nil
        check("its branch is kept", branch?.isEmpty == false)
        let files = (try? await Git.run(["show", "--name-only", "--format=%s", "feat/archived"], in: repo)) ?? ""
        check("its uncommitted file is committed to the branch", files.contains("wip.txt") && files.contains("Work in progress: \(text)"), files)
        let stashes = (try? await Git.run(["stash", "list"], in: repo)) ?? "unread"
        check("never stashed", stashes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, stashes)
        await app.worktrees.refresh()
        let record = TaskRecords.shared.record(for: path)
        check(
            "its record is kept as archived, with its task and conversation",
            record?.isArchived == true && record?.task == text && record?.session == session && record?.archived?.committed == true,
            "\(String(describing: record))")
        app.showAgentOverview(nil)
        await app.refreshAgentOverview()
        let row = app.overview.board.first { $0.worktree == path }
        check("the board lists it as archived", row?.column == .archived && row?.tab == nil, "\(String(describing: row))")
        check("…not as a task without a tab", !app.overview.tasksWithoutTab.contains { $0.worktree == path })
        app.hideAgentOverview()

        // Restore, its old place taken: a free one beside it, its agent resumed.
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        var typed: String??
        app.taskReopenRecorder = { typed = $0 }
        if let record {
            do {
                try await app.restoreTaskSteps(record, resume: true, start: false)
            } catch {
                check("Restore", false, error.localizedDescription)
            }
        }
        app.taskReopenRecorder = nil
        let moved = TaskRecord.key(scratch.appendingPathComponent("proj-wt-feat-archived-2"))
        check(
            "Restore makes the worktree again from its branch, beside a taken place",
            FileManager.default.fileExists(atPath: moved + "/wip.txt"))
        let current = (try? await Git.run(["branch", "--show-current"], in: URL(fileURLWithPath: moved))) ?? ""
        check("…on its branch", current.trimmingCharacters(in: .whitespacesAndNewlines) == "feat/archived", current)
        let restored = TaskRecords.shared.record(for: moved)
        check(
            "its record is live again there, its task kept",
            restored?.isArchived == false && restored?.task == text && TaskRecords.shared.record(for: path) == nil)
        let reopened = app.store.selected
        check(
            "its tab opens there, named after its branch",
            reopened?.workingDirectory == moved && reopened?.title == "feat/archived", reopened?.workingDirectory ?? "none")
        let command = (typed ?? nil) ?? ""
        check("its agent picks its own conversation back up", command.contains("--resume \(session)"), command)

        // Left as found.
        if let reopened { app.closeTabsWithoutAsking([reopened]) }
        try? await git(["worktree", "remove", "--force", moved], in: repo)
        try? FileManager.default.removeItem(at: url)
        await app.worktrees.refresh()
    }
}
#endif
