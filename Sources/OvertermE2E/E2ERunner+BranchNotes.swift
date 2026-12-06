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

        await quickNoteBranchChecks(tab: tab, note: url, worktree: worktree)

        await sessionNoteChecks(tab: tab, worktree: worktree, branch: branch, branchNote: url, repoName: repoName)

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

        await branchTemplateChecks(worktree: worktree, note: url, original: text)
    }

    /// NOTE-G9: `notes.branchTemplate` names a note of the vault the branch
    /// note starts from — its branch and repository filled in; empty, the
    /// note as Overterm writes it. The note written before is put back.
    private func branchTemplateChecks(worktree: Worktree, note: URL, original: String) async {
        let settings = Settings.shared
        let key = "notes.branchTemplate"
        let kept = settings.isSet(key) ? settings.value(key) : nil
        let template = app.notes.vault.root.appendingPathComponent("Templates/E2E Branch.md")
        try? FileManager.default.createDirectory(at: template.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? "# {{branch}} of {{repo}}\n\n## Brief\n".write(to: template, atomically: true, encoding: .utf8)
        defer {
            settings.set(key, kept)
            try? FileManager.default.removeItem(at: template)
            try? original.write(to: note, atomically: true, encoding: .utf8)
        }
        settings.set(key, .string("Templates/E2E Branch"))
        try? FileManager.default.removeItem(at: note)
        let made = await app.branchNote(in: worktree.path)
        let written = made.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? "nothing"
        check(
            "a new branch note starts from the template the setting names",
            written.hasPrefix("# \(worktree.branch ?? "-") of ") && written.contains("## Brief"), written)
        settings.set(key, nil)
        try? FileManager.default.removeItem(at: note)
        let plain = await app.branchNote(in: worktree.path).flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? "nothing"
        check("with none, the note is Overterm's own", plain.hasPrefix("---\nrepo: ") && plain.contains("tags: [branch]"), plain)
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

    /// NOTE-N3: Save Session to Note — the task, the branch's commits and
    /// changed files, linked from the branch's note.
    func sessionNoteChecks(tab: Tab, worktree: Worktree, branch: String, branchNote: URL, repoName: String) async {
        let key = TaskRecord.key(worktree.path)
        let kept = TaskRecords.shared.record(for: key)
        TaskRecords.shared.started(TaskRecord(worktree: key, repo: key, branch: branch, task: "Say each worktree's state"))
        defer {
            if let kept { TaskRecords.shared.started(kept) } else { TaskRecords.shared.forget(key) }
        }
        check("the tab's menu offers it only for an agent's tab", app.saveSessionMenuItem(for: tab) == nil)
        let sessions = app.notes.vault.root.appendingPathComponent("Sessions/\(repoName)")
        defer { try? FileManager.default.removeItem(at: sessions) }
        let before = (try? String(contentsOf: branchNote, encoding: .utf8)) ?? ""
        guard let url = await app.saveSessionNote(tab) else { return check("Save Session to Note writes a note", false) }
        defer { try? String(before).write(to: branchNote, atomically: true, encoding: .utf8) }
        let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        check("it is written under Sessions/<repo>", url.path.contains("/Sessions/\(repoName)/"), url.path)
        check("with the task", text.contains("> Say each worktree's state"), text)
        check("the branch's commit", text.contains(" Status\n"), text)
        check("and its changed file", text.contains("- `status.swift` +"), text)
        check("linked to the branch's note", text.contains("[[Branches/\(repoName)/"), text)
        let target = SessionNote.linkTarget(url.path.replacingOccurrences(of: app.notes.vault.root.path + "/", with: ""))
        // The branch's note is open in the editor: the line goes into its buffer, an edit like any.
        if let (editor, buffer) = app.openNoteBuffers(branchNote).first {
            let edited = buffer.storage.string
            check(
                "the open branch note gets the link in its buffer, the rest kept",
                edited.hasPrefix(before.trimmingCharacters(in: .newlines)) && edited.contains("## Sessions\n\n- [[\(target)|"), edited)
            check("and its file is left alone", (try? String(contentsOf: branchNote, encoding: .utf8)) == before)
            if let index = editor.buffers.firstIndex(where: { $0 === buffer }) { editor.removeBuffer(at: index) }
        } else {
            check("the branch note is open from Open Branch Note", false)
        }
        // Closed: written into the file.
        guard let second = await app.saveSessionNote(tab) else { return check("saved again", false) }
        check("saved again: a note of its own, never written over", second != url, second.path)
        let note = (try? String(contentsOf: branchNote, encoding: .utf8)) ?? ""
        let secondTarget = SessionNote.linkTarget(second.path.replacingOccurrences(of: app.notes.vault.root.path + "/", with: ""))
        check(
            "a closed branch note gets the link in its file, the rest kept",
            note.hasPrefix(before.trimmingCharacters(in: .newlines)) && note.contains("## Sessions\n\n- [[\(secondTarget)|"), note)
    }
}
#endif
