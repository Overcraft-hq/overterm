import AppKit
import Combine
import Foundation

/// ERA-N1: the task records kept up to date from what the window already
/// reads — the census's agents (`notePaneAgents`), the worktree list's pull
/// requests and worktrees — and a task opened again from its record.
extension TerminalWindowController {
    /// The worktree list's pull requests into the records of this
    /// repository, and a worktree gone taking its record with it. The
    /// emitted values are used: `@Published` emits before it changes.
    func installTaskRecords() {
        worktrees.$pullRequests
            .sink { [weak self] byBranch in
                guard let self, let main = self.worktrees.main else { return }
                TaskRecords.shared.notePullRequests(byBranch.mapValues(Self.taskPullRequest), repo: TaskRecord.key(main.path))
            }
            .store(in: &cancellables)
        worktrees.$worktrees
            .dropFirst()
            .sink { _ in TaskRecords.shared.pruneGone() }
            .store(in: &cancellables)
    }

    nonisolated static func taskPullRequest(_ pr: PullRequestSummary) -> TaskRecord.PullRequestRef {
        let state: TaskRecord.PullRequestRef.State =
            switch pr.state {
            case .open: .open
            case .draft: .draft
            case .merged: .merged
            case .closed: .closed
            }
        return TaskRecord.PullRequestRef(number: pr.number, state: state)
    }

    /// A tab's agent and conversation into the record of the worktree it
    /// works in, if New Task made one: its focused pane's agent first.
    package func noteTaskAgent(_ tab: Tab) {
        guard let directory = tab.agentDirectory ?? tab.workingDirectory else { return }
        for pane in Self.focusedFirst(tab) {
            guard let resume = tab.resume(of: pane) else { continue }
            TaskRecords.shared.noteAgent(resume.agent, session: resume.session, in: directory)
            return
        }
    }

    /// The board's rows (ERA-N1): every record, and this repository's
    /// linked worktrees New Task didn't make, against the tabs open now.
    package func taskBoardRows() -> [TaskBoard.Row] {
        let linked = worktrees.worktrees.filter { !$0.isMain && !$0.isPrunable && !$0.isBare }.map { worktree in
            TaskBoard.WorktreeFacts(
                path: TaskRecord.key(worktree.path), branch: worktree.branch,
                pullRequest: worktree.branch.flatMap { worktrees.pullRequests[$0] }.map(Self.taskPullRequest))
        }
        return TaskBoard.rows(records: TaskRecords.shared.records, worktrees: linked, tabs: taskTabFacts())
    }

    /// Each tab's task, by the record of the worktree it works in: what
    /// its overview card says it was opened for.
    package func taskTexts() -> [Tab.ID: String] {
        var texts: [Tab.ID: String] = [:]
        for tab in store.tabs {
            guard let directory = tab.agentDirectory ?? tab.workingDirectory, let record = TaskRecords.shared.record(containing: directory),
                !record.task.isEmpty
            else { continue }
            texts[tab.id] = record.task
        }
        return texts
    }

    /// A board row chosen: its tab, else the task opened again — its
    /// record's agent with its own conversation —, else a shell in the
    /// worktree.
    /// `start: false` opens it without typing its agent's command (the scenarios).
    package func chooseTaskRow(_ row: TaskBoard.Row, start: Bool = true) {
        if let tab = row.tab { return chooseOverviewCard(tab) }
        if let record = row.record, record.isArchived { return restoreTask(record, start: start) }
        hideAgentOverview()
        if let record = row.record { return reopenTask(record, start: start) }
        newTab(in: URL(fileURLWithPath: row.worktree))
    }

    /// A task whose tab was closed, opened again in its worktree, named
    /// after its branch: its agent picks its own conversation back up
    /// (`claude --resume <id>`), any other its last one in the folder.
    /// `start: false` opens the tab without typing (the scenarios).
    package func reopenTask(_ record: TaskRecord, start: Bool = true) {
        if record.isArchived { return restoreTask(record, start: start) }
        guard FileManager.default.fileExists(atPath: record.worktree) else {
            TaskRecords.shared.forget(record.worktree)
            return tell("The task’s worktree is gone", "\(record.worktree) no longer exists, so “\(record.title)” was taken off the list.")
        }
        let command = record.agent.flatMap { record.reopenCommand(Settings.shared.launch(for: $0)) }
        newTab(in: URL(fileURLWithPath: record.worktree), agent: record.agent, startAgent: start, command: command)
        store.selected?.customTitle = record.branch
        if record.startedByAgent != nil { store.selected?.terminals.forEach { $0.startedByAgent = true } }
        taskReopenRecorder?(command)
    }

    /// A row's record forgotten: off the board, nothing on disk touched.
    package func forgetTask(_ row: TaskBoard.Row) {
        TaskRecords.shared.forget(row.worktree)
        overview.board = taskBoardRows()
    }
}
