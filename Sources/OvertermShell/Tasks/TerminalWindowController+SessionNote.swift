import AppKit
import Foundation

/// NOTE-N3: an agent session's result saved as a note — the task, the
/// branch, its commits and changed files against its base, and what the
/// session cost — from the tab's menu, its Agents card and ⌘K. Gathered
/// here from what Overterm already holds (the task's record, the worktree
/// list's base and pull request) and reads on its own (git, the agent's
/// own log, as Tab Info does), written as a new note through `NoteFiles`
/// and linked from the branch's note. Nothing is sent anywhere.
extension TerminalWindowController {
    /// The tab menu's Save Session to Note: an agent's tab only — one it
    /// was opened for, or one the census saw an agent in.
    package func saveSessionMenuItem(for tab: Tab) -> NSMenuItem? {
        guard Settings.shared.notesEnabled, tab.agent != nil || tab.terminals.contains(where: { tab.resume(of: $0) != nil }) else { return nil }
        return ClosureMenuItem(SessionNote.commandTitle) { [weak self] in self?.saveSessionToNote(tab) }
    }

    /// Save Session to Note: written, then opened in the editor.
    package func saveSessionToNote(_ tab: Tab) {
        Task { [weak self] in
            guard let self, let url = await self.saveSessionNote(tab) else { return }
            self.hideAgentOverview()
            self.openNote(url)
        }
    }

    /// The note written for `tab`'s session, and its line in the branch's
    /// note; nil (and a beep, or the reason said) when there is nothing to
    /// write it about.
    package func saveSessionNote(_ tab: Tab, now: Date = Date()) async -> URL? {
        guard Settings.shared.notesEnabled else {
            NSSound.beep()
            return nil
        }
        guard let directory = tab.agentDirectory ?? tab.workingDirectory ?? tab.terminal.workingDirectory else {
            NSSound.beep()
            return nil
        }
        guard var facts = await sessionNoteFacts(tab, directory: directory, now: now) else {
            tell("No branch to save the session for", "\((directory as NSString).abbreviatingWithTildeInPath) isn’t on a branch of a git repository.")
            return nil
        }
        facts.cost = await sessionCost(tab, directory: directory, agent: facts.agent, session: facts.session)
        let root = notes.vault.root
        let path = SessionNote.path(repo: facts.repo, branch: facts.branch, date: now) { candidate in
            let url = root.appendingPathComponent(candidate)
            return FileManager.default.fileExists(atPath: url.path) || NoteFiles.isEvicted(url)
        }
        let url = root.appendingPathComponent(path)
        do {
            try NoteFiles.write(SessionNote.text(facts), to: url)
        } catch {
            reportNotesError(error)
            return nil
        }
        await linkSessionNote(path: path, facts: facts)
        notes.reload()
        return url
    }

    /// The branch, repository, base, commits and changed files from git;
    /// the task, agent and conversation from the task's record and the tab.
    package func sessionNoteFacts(_ tab: Tab, directory: String, now: Date) async -> SessionNote.Facts? {
        let folder = URL(fileURLWithPath: directory)
        func git(_ arguments: [String]) async -> String? {
            (try? await Git.run(arguments, in: folder))?.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard let branch = await git(["rev-parse", "--abbrev-ref", "HEAD"]), !branch.isEmpty, branch != "HEAD",
            let top = await git(["rev-parse", "--show-toplevel"])
        else { return nil }
        let checkout = URL(fileURLWithPath: top)
        let common = await git(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        let repo =
            BranchNotes.shared.repo(of: checkout)
            ?? common.map { URL(fileURLWithPath: $0).deletingLastPathComponent().lastPathComponent } ?? checkout.lastPathComponent
        let record = TaskRecords.shared.record(containing: directory)
        let worktree = worktrees.worktrees.first { $0.path.standardizedFileURL.path == checkout.standardizedFileURL.path }
        // The base the worktree list counted against, else the one New Task
        // made it from, else the usual names.
        var candidates = [worktree.flatMap { worktrees.statuses[$0.path]?.base }, record?.base].compactMap { $0 }.filter { !$0.isEmpty }
        candidates += ["origin/main", "main", "origin/master", "master"]
        var base: String?
        var mergeBase: String?
        for candidate in candidates where candidate != branch {
            if let found = await git(["merge-base", "HEAD", candidate]), !found.isEmpty {
                base = candidate
                mergeBase = found
                break
            }
        }
        let against = mergeBase ?? "HEAD"
        let log = mergeBase == nil ? "" : (await git(["log", "--no-color", "--format=%h%x09%s", "-n", "\(SessionNote.commitLimit + 1)", "\(against)..HEAD"]) ?? "")
        let numstat = (try? await Git.run(["diff", "--no-color", "--numstat", "-z", against], in: checkout)) ?? ""
        let untracked = (try? await Git.run(["ls-files", "--others", "--exclude-standard", "-z"], in: checkout, outputLimit: 256 * 1024)) ?? ""

        var agent: Agent?
        var session: String?
        for pane in Self.focusedFirst(tab) {
            guard let resume = tab.resume(of: pane) else { continue }
            agent = resume.agent
            session = resume.session
            break
        }
        if agent == nil { agent = tab.agent ?? record?.agent }
        if session == nil, agent == record?.agent { session = record?.session }
        let pullRequest = record?.pullRequest ?? worktrees.pullRequests[branch].map(Self.taskPullRequest)
        return SessionNote.Facts(
            repo: repo, branch: branch, checkout: top, task: record?.task ?? "", agent: agent, session: session, base: base,
            commits: SessionNote.commits(log: log), files: SessionNote.files(numstatZ: numstat, untrackedZ: untracked), pullRequest: pullRequest, saved: now)
    }

    /// What the session cost, from the agent's own log as Tab Info reads
    /// it: Claude Code's transcript, Codex's rollout. Off the main thread.
    package func sessionCost(_ tab: Tab, directory: String, agent: Agent?, session: String?) async -> SessionNote.Cost? {
        await sessionCost(directory: directory, agent: agent, session: session)
    }

    /// A worktree's agent's cost, tab or none (ERA-N9's siblings).
    package func sessionCost(directory: String, agent: Agent?, session: String?) async -> SessionNote.Cost? {
        guard let agent else { return nil }
        switch agent {
        case .claude:
            let usage = await withCheckedContinuation { continuation in
                DispatchQueue.global(qos: .utility).async {
                    let reader = ClaudeUsageReader()
                    let file = session.flatMap { ClaudeUsageReader.transcript(session: $0, in: directory) }
                    continuation.resume(returning: file.map { reader.usage(of: $0) } ?? reader.usage(for: directory))
                }
            }
            guard let usage else { return .notFound(agent) }
            return .read(
                dollars: TabInfoView.claudeDollars(usage), tokens: usage.total, model: usage.model, started: usage.started, last: usage.lastActivity)
        case .codex:
            let root = TabInfoModel.codexSessionsDirectory
            let usage = await withCheckedContinuation { continuation in
                DispatchQueue.global(qos: .utility).async {
                    let file = TabInfoModel.codexRollout(session: session, directory: directory, root: root)
                    continuation.resume(returning: file.flatMap(CodexSessionUsage.read))
                }
            }
            guard let usage else { return .notFound(agent) }
            return .read(dollars: usage.dollars, tokens: usage.tokens.total, model: usage.model, started: usage.started, last: usage.lastActivity)
        case .opencode, .pi, .gemini:
            return .notRead(agent)
        }
    }

    /// The session's line in the branch's note, under its `## Sessions`:
    /// in its buffer when it is open (an edit like any), else in the file —
    /// made as Note for This Branch makes it when there is none.
    private func linkSessionNote(path: String, facts: SessionNote.Facts) async {
        let line = SessionNote.linkLine(path: path, facts: facts)
        let url = notes.vault.root.appendingPathComponent(BranchNotes.path(repo: facts.repo, branch: facts.branch))
        if let (editor, buffer) = openNoteBuffers(url).first {
            editor.replaceText(of: buffer, with: SessionNote.linking(line, into: buffer.storage.string))
            return
        }
        let fresh = await branchNoteText(repo: facts.repo, branch: facts.branch, checkout: facts.checkout, date: facts.saved)
        let error: Error? = await Task.detached(priority: .userInitiated) {
            do {
                let exists = FileManager.default.fileExists(atPath: url.path) || NoteFiles.isEvicted(url)
                let text = exists ? try NoteFiles.read(url) : fresh
                try NoteFiles.write(SessionNote.linking(line, into: text), to: url)
                return nil
            } catch {
                return error
            }
        }.value
        if let error { reportNotesError(error) }
    }
}
