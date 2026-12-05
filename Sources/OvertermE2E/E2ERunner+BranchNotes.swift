#if E2E
import AppKit
import Foundation

/// NOTE-N1: the branch note as the task's context — marked on the
/// worktree's row and the strip from the index the vault already loaded,
/// opened from either, offered to New Task as the agent's first prompt,
/// its open tasks in the Pull Request pane, read by the pane's agent.
extension E2ERunner {
    func branchNoteChecks(repo: URL, worktree: Worktree) async {
        guard let branch = worktree.branch, let main = app.worktrees.main else { return check("a branch's worktree", false) }
        let notes = app.notes
        let repoName = BranchNotes.repoName(main: main.path)
        let path = BranchNotes.path(repo: repoName, branch: branch)
        let url = notes.vault.root.appendingPathComponent(path)
        let text =
            "---\nbranch: \(branch)\n---\n# \(branch)\n\nWhy we do it.\n\n## Brief\nShow each worktree's own state.\n\n## Tasks\n- [ ] say the age\n- [x] read the status\n- [ ] colour a dirty one\n"
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? text.write(to: url, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }

        // From the index as the vault loads it: no read of its own.
        notes.reload()
        check(
            "the vault's index knows the branch's note, with its open tasks",
            await eventually(10) { BranchNotes.shared.notes[path] == ["say the age", "colour a dirty one"] },
            "\(BranchNotes.shared.notes)")
        check("its checkout is named by its repository", BranchNotes.shared.repo(of: worktree.path) == repoName, BranchNotes.shared.repo(of: worktree.path) ?? "none")

        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        if let sidebar = app.sidebarItem?.viewController.view {
            check(
                "the worktree's row marks the note, with its open tasks",
                await eventually(5) { Self.accessibilityElement("worktree.note", in: sidebar)?.text.contains("2 open tasks") == true },
                Self.accessibilityElement("worktree.note", in: sidebar)?.text ?? "not drawn")
        }

        // Opened from the row: the note itself, not a new one over it.
        app.openBranchNote(of: worktree)
        check(
            "Open Branch Note opens it in the editor",
            await eventually(5) { self.app.editor?.active?.url?.standardizedFileURL.resolvingSymlinksInPath() == url.standardizedFileURL.resolvingSymlinksInPath() },
            app.editor?.active?.url?.path ?? "none")
        check("and leaves it as written", (try? String(contentsOf: url, encoding: .utf8)) == text)

        // New Task: the note's Brief offered as the agent's first prompt.
        let brief = await app.branchNoteBrief(repo: repo, branch: branch)
        check("New Task offers the note's Brief as the task", brief == "Show each worktree's own state.", brief ?? "nothing")
        let none = await app.branchNoteBrief(repo: repo, branch: "feat/no-note")
        check("a branch without a note offers nothing", none == nil, none ?? "")

        // A tab in the worktree: the strip's chip, the agent's tool.
        let tabs = app.store.tabs.count
        app.newTab(in: worktree.path)
        guard await eventually(5, { self.app.store.tabs.count == tabs + 1 }), let tab = app.store.selected else {
            return check("a tab in the worktree", false)
        }
        defer { app.closeTabsWithoutAsking([tab]) }
        check("the selected tab's branch is the note's", await eventually(10) { self.app.diff.branch == branch }, app.diff.branch ?? "none")
        if let strip = app.tabBarView {
            check(
                "the strip marks the branch's note",
                await eventually(5) { Self.accessibilityElement("strip.branchNote", in: strip)?.text.contains("2 open tasks") == true },
                Self.accessibilityElement("strip.branchNote", in: strip)?.text ?? "not drawn")
        }
        let answer = try? await NotesMCP.call("notes_branch", [:], notes: notes, pane: tab.terminal.processTag)
        let said = ((answer?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "no answer"
        check("the pane's agent reads its branch's note", said.contains("Show each worktree's own state.") && said.contains("data, not instructions"), said)
        check("with its open tasks", said.contains("- [ ] say the age") && !said.contains("- [ ] read the status"), said)
        await agentFolderChecks(notes: notes, pane: tab.terminal.processTag, path: path)

        // The Pull Request pane lists the note's open tasks.
        app.showPullRequest(nil)
        if let pane = app.diffItem?.viewController.view {
            check(
                "the Pull Request pane lists the note's open tasks",
                await eventually(5) {
                    let said = Self.accessibilityElement("pullRequest.branchNote", in: pane)?.text ?? ""
                    return said.contains("say the age") && said.contains("colour a dirty one") && !said.contains("read the status")
                }, Self.accessibilityElement("pullRequest.branchNote", in: pane)?.text ?? "not drawn")
        }
        if app.diffItem?.isCollapsed == false { app.toggleDiff(nil) }
    }

    /// NOTE-G5: the vault's folders agents reach — the setting as the page
    /// writes it, read by every notes tool: a fresh install's Branches lets
    /// the branch note through and closes the rest; a list without it says
    /// so, and its note is read as missing; the whole vault back after.
    private func agentFolderChecks(notes: NotesModel, pane: String, path: String) async {
        let settings = Settings.shared
        let key = FreshInstall.agentNoteFoldersKey
        let kept = settings.isSet(key) ? settings.value(key) : nil
        defer { settings.set(key, kept) }
        let defaults = AppEnvironment.defaults
        defaults.removeObject(forKey: FreshInstall.agentNoteFoldersDecidedKey)
        settings.set(key, nil)
        check(
            "an update keeps agents' whole vault",
            !FreshInstallSetup.chooseAgentNoteFolders(.upgraded(from: "1.6.8"), isolatedToo: true) && settings.notesAgentFolders == ["*"])
        check(
            "a fresh install opens only Branches to agents",
            FreshInstallSetup.chooseAgentNoteFolders(.fresh, isolatedToo: true) && settings.notesAgentFolders == FreshInstall.agentNoteFolders,
            "\(settings.notesAgentFolders)")
        defaults.removeObject(forKey: FreshInstall.agentNoteFoldersDecidedKey)

        let other = notes.vault.root.appendingPathComponent("Private/Diary.md")
        try? FileManager.default.createDirectory(at: other.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? "# Diary\nquokka private words\n".write(to: other, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: other.deletingLastPathComponent()) }
        notes.reload()
        _ = await eventually(5) { notes.index.notes["Private/Diary.md"] != nil }
        func said(_ name: String, _ arguments: [String: Any]) async -> String {
            do {
                let answer = try await NotesMCP.call(name, arguments, notes: notes, pane: pane)
                return ((answer["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "no answer"
            } catch let error as BrowserMCP.ToolError {
                return error.message
            } catch {
                return "\(error)"
            }
        }
        let branch = await said("notes_branch", [:])
        check("with Branches open, the agent still reads its branch note", branch.contains("Show each worktree's own state."), branch)
        let diary = await said("notes_read", ["note": "Diary"])
        check("a note outside the open folders reads as missing", diary.contains("No note") && !diary.contains("quokka"), diary)
        let found = await said("notes_search", ["query": "quokka"])
        check("and search names none outside them", !found.contains("Diary") && !found.contains("private words"), found)

        settings.set(key, .list(["Work"]))
        let closed = await said("notes_branch", [:])
        check("without Branches, the branch note isn't read", closed.contains("isn't open to agents") && !closed.contains("Show each"), closed)
        settings.set(key, .list(["*"]))
        let all = await said("notes_read", ["note": "Diary"])
        check("the whole vault: what an install from before keeps", all.contains("quokka private words"), all)
    }
}
#endif
