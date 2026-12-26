import AppKit
import Overterm

/// Archive Task and Restore (#61): a task's worktree removed with its git
/// state kept — the branch never deleted, what wasn't committed committed
/// to it only when the person ticks that, never stashed — and its record
/// kept as archived on the board; Restore makes the worktree again from
/// the branch, runs the repository's setup as New Task does, and opens the
/// task's tab, its agent's conversation resumed when the person says so.
extension TerminalWindowController {
    package static let archiveTaskTitle = "Archive Task…"

    /// The tab menu's item, for a tab in a linked worktree.
    package func archiveTaskMenuItem(for tab: Tab) -> NSMenuItem? {
        guard let worktree = finishableWorktree(of: tab) else { return nil }
        return ClosureMenuItem(Self.archiveTaskTitle) { [weak self] in self?.archiveTask(worktree) }
    }

    /// The board's Archive Task…, for a row whose worktree this window lists.
    package func archiveTaskRow(_ row: TaskBoard.Row) {
        guard let worktree = worktrees.worktrees.first(where: { TaskRecord.key($0.path) == row.worktree }) else { return NSSound.beep() }
        hideAgentOverview()
        archiveTask(worktree)
    }

    /// What Archive Task reads of `worktree` before it asks.
    package func archiveFacts(_ worktree: Worktree) async -> TaskArchive.Facts {
        let status = (try? await Git.run(["status", "--porcelain"], in: worktree.path)) ?? nil
        // Unreadable counts as changed: never remove what wasn't checked.
        let lines = status.map { $0.split(whereSeparator: \.isNewline).count } ?? 1
        return TaskArchive.Facts(
            name: worktree.displayName, branch: worktree.branch, isMain: worktree.isMain, uncommitted: lines, archiveCommand: taskArchiveCommand())
    }

    /// Archive Task…: asked first, as closing is — with a box to commit
    /// what isn't committed to the branch, and the archive command run
    /// before anything goes.
    package func archiveTask(_ worktree: Worktree) {
        guard let window else { return }
        Task { @MainActor [weak self] in
            guard let self else { return }
            var facts = await self.archiveFacts(worktree)
            if !facts.isMain {
                // What it gives back, from the census: at most two seconds' wait.
                facts.frees = await withCheckedContinuation { continuation in
                    self.diskFreesLine([worktree.path]) { continuation.resume(returning: $0) }
                }
            }
            if facts.isMain || facts.branch == nil, let refusal = TaskArchive.refusal(facts, commit: true) {
                return self.tell("Can’t archive “\(facts.name)”", refusal)
            }
            let question = TaskArchive.question(facts)
            let alert = NSAlert()
            alert.messageText = question.title
            alert.informativeText = question.detail
            alert.addButton(withTitle: "Archive")
            alert.addButton(withTitle: "Cancel")
            alert.alertStyle = .warning
            var box: NSButton?
            if let words = TaskArchive.commitBox(facts) {
                let check = NSButton(checkboxWithTitle: words, target: nil, action: nil)
                check.state = .off
                check.setAccessibilityIdentifier("archiveTask.commit")
                alert.accessoryView = check
                box = check
            }
            alert.beginSheetModal(for: window) { [weak self] response in
                guard response == .alertFirstButtonReturn else { return }
                let commit = box?.state == .on
                MainActor.assumeIsolated {
                    guard let self else { return }
                    if let refusal = TaskArchive.refusal(facts, commit: commit) { return self.tell("“\(facts.name)” wasn’t archived", refusal) }
                    Task { @MainActor [weak self] in await self?.performArchiveTask(worktree, commit: commit) }
                }
            }
        }
    }

    /// Why an archive stopped, said to the person.
    package struct ArchiveStopped: LocalizedError {
        package var message: String
        package var errorDescription: String? { message }
    }

    /// The archive itself, once asked: the archive command, the commit if
    /// ticked, the tabs closed, the worktree removed, the record kept as
    /// archived. `goOn`: whether to go on after the archive command
    /// failed (asked when nil). Returns whether it was archived.
    @discardableResult
    package func performArchiveTask(_ worktree: Worktree, commit: Bool, goOn: Bool? = nil) async -> Bool {
        do {
            try await archiveTaskSteps(worktree, commit: commit, goOn: goOn)
            return true
        } catch {
            tell("“\(worktree.displayName)” wasn’t archived", error.localizedDescription)
            return false
        }
    }

    private func archiveTaskSteps(_ worktree: Worktree, commit: Bool, goOn: Bool?) async throws {
        guard let repo = worktrees.main?.path else { throw ArchiveStopped(message: "It isn’t in this window’s repository.") }
        var facts = await archiveFacts(worktree)
        if let refusal = TaskArchive.refusal(facts, commit: commit) { throw ArchiveStopped(message: refusal) }
        // The repository's archive command first, in a tab the person sees.
        if let command = facts.archiveCommand {
            let state = await runTaskArchive(command, in: worktree.path, name: worktree.displayName)
            if state.failed {
                let wentOn: Bool
                if let goOn { wentOn = goOn } else { wentOn = await askGoOnAfterArchiveFailure(worktree, state) }
                guard wentOn else { throw ArchiveStopped(message: "Its archive command failed; the worktree was left as it is.") }
            }
        }
        // Ticked: what isn't committed, committed to its branch — never stashed.
        facts = await archiveFacts(worktree)
        if facts.uncommitted > 0 {
            guard commit else { throw ArchiveStopped(message: TaskArchive.refusal(facts, commit: false) ?? "It has changes not committed.") }
            let record = TaskRecords.shared.record(for: TaskRecord.key(worktree.path))
            _ = try await Git.run(["add", "-A"], in: worktree.path)
            _ = try await Git.run(["commit", "-q", "-m", TaskArchive.commitMessage(record)], in: worktree.path)
            if (await archiveFacts(worktree)).uncommitted > 0 {
                throw ArchiveStopped(message: "Its changes couldn’t all be committed; the worktree was left as it is.")
            }
        }
        let head = ((try? await Git.run(["rev-parse", "HEAD"], in: worktree.path)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        // Its record kept as archived before the worktree goes: the list's
        // prune keeps an archived record.
        let key = TaskRecord.key(worktree.path)
        let before = TaskRecords.shared.record(for: key)
        TaskRecords.shared.archive(
            before
                ?? TaskRecord(worktree: key, repo: TaskRecord.key(repo), branch: worktree.branch ?? ""),
            head: head.isEmpty ? nil : head, committed: commit && facts.uncommitted > 0)
        endClosing(in: worktree)
        closeTabsWithoutAsking(tabs(in: worktree))
        do {
            _ = try await Git.run(["worktree", "remove", worktree.path.path], in: repo)
        } catch {
            // Not removed: the record as it was.
            if let before { TaskRecords.shared.started(before) } else { TaskRecords.shared.forget(key) }
            throw ArchiveStopped(message: "git couldn’t remove the worktree: \(error.localizedDescription)")
        }
        TaskPortReservations.shared.release(worktree: worktree.path)
        Checkpoints.shared.pruneGone()
        await pruneAgentContainers()
        await worktrees.refresh()
        finishTaskModel.refresh()
        overview.board = taskBoardRows()
    }

    /// Asked after the archive command failed: go on, or leave it.
    private func askGoOnAfterArchiveFailure(_ worktree: Worktree, _ state: FinishTask.ArchiveState) async -> Bool {
        guard let window else { return false }
        let alert = NSAlert()
        alert.messageText = "Its archive command failed"
        alert.informativeText =
            (state == .stopped ? "Its tab closed before it ended." : "Its output is in its tab.")
            + " Archive “\(worktree.displayName)” anyway?"
        alert.addButton(withTitle: "Archive Anyway")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        return await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { response in continuation.resume(returning: response == .alertFirstButtonReturn) }
        }
    }

    /// Restore: the worktree made again on its kept branch — at its old
    /// place, or a free one beside it —, the repository's setup run as New
    /// Task runs it, the task's tab opened; its agent's conversation
    /// resumed when `resume` says so (asked when nil). `start: false`
    /// types nothing (the scenarios).
    package func restoreTask(_ record: TaskRecord, resume: Bool? = nil, start: Bool = true) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                try await self.restoreTaskSteps(record, resume: resume, start: start)
            } catch {
                self.tell("“\(record.title)” wasn’t restored", error.localizedDescription)
            }
        }
    }

    package func restoreTaskSteps(_ record: TaskRecord, resume: Bool?, start: Bool = true) async throws {
        let repo = URL(fileURLWithPath: record.repo)
        guard !record.branch.isEmpty,
            (try? await Git.run(["rev-parse", "--verify", "--quiet", "refs/heads/\(record.branch)"], in: repo)) != nil
        else { throw ArchiveStopped(message: "Its branch \(record.branch) isn’t in \(repo.lastPathComponent) any more.") }
        let path = URL(fileURLWithPath: TaskArchive.restorePath(original: record.worktree) { FileManager.default.fileExists(atPath: $0) })
        _ = try await Git.run(["worktree", "add", "-q", path.path, record.branch], in: repo)
        let setup = TaskSetupStore.setup(for: repo)
        let copied: TaskSetupCopy.Report? =
            setup.copy.isEmpty
            ? nil
            : await withCheckedContinuation { continuation in
                let paths = setup.copy
                DispatchQueue.global(qos: .utility).async { continuation.resume(returning: TaskSetupCopy.copy(paths, from: repo, into: path)) }
            }
        reserveTaskPorts(for: path, repo: repo, name: record.branch, ports: setup.ports)
        TaskRecords.shared.restore(record, at: TaskRecord.key(path))
        await worktrees.refresh()
        let agentResumed: Bool
        if record.agent == nil {
            agentResumed = false
        } else if let resume {
            agentResumed = resume
        } else {
            agentResumed = await askResume(record)
        }
        let agent = agentResumed ? record.agent : nil
        let command = agent.flatMap { _ in record.agent.flatMap { record.reopenCommand(Settings.shared.launch(for: $0)) } }
        hideAgentOverview()
        newTab(in: path, agent: agent, startAgent: start, command: command, setup: start ? setup.command : "")
        store.selected?.customTitle = record.branch
        if record.startedByAgent != nil { store.selected?.terminals.forEach { $0.startedByAgent = true } }
        taskReopenRecorder?(command)
        if let copied, !copied.skipped.isEmpty { tellTaskSetupSkipped(copied, branch: record.branch) }
        overview.board = taskBoardRows()
    }

    /// Whether to start its agent back in its conversation.
    private func askResume(_ record: TaskRecord) async -> Bool {
        guard let window, let agent = record.agent else { return false }
        let alert = NSAlert()
        alert.messageText = "Resume \(agent.name)?"
        alert.informativeText =
            record.session != nil
            ? "\(agent.name) picks its own conversation back up in the restored worktree." : "\(agent.name) picks up its last conversation in the folder."
        alert.addButton(withTitle: "Resume \(agent.name)")
        alert.addButton(withTitle: "Shell Only")
        return await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { response in continuation.resume(returning: response == .alertFirstButtonReturn) }
        }
    }
}
