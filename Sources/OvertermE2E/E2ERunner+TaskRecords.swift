#if E2E
import AppKit
import Foundation

/// ERA-N1: New Task's record outlives its tab — the overview's card says
/// the task, a closed tab's task stays listed and on the board, and opens
/// again with its agent's own conversation; a worktree gone takes it.
extension E2ERunner {
    func taskRecordChecks(repo: URL) async {
        // SwiftUI's elements, as VoiceOver reads them.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        let text = "Ödeme sayfasına kupon alanı ekle"
        do {
            try await app.createTask(repo: repo, branch: "feat/recorded", base: "main", agent: nil, task: text)
        } catch {
            return check("New Task for the record", false, error.localizedDescription)
        }
        let path = TaskRecord.key(scratch.appendingPathComponent("proj-wt-feat-recorded"))
        let record = TaskRecords.shared.record(for: path)
        check(
            "New Task keeps a record: its text, branch and worktree",
            record?.task == text && record?.branch == "feat/recorded" && record?.base == "main", "\(String(describing: record))")
        let file = (try? String(contentsOf: AppEnvironment.taskRecordsFile, encoding: .utf8)) ?? ""
        check("in Overterm's own folder", file.contains("feat/recorded"))
        let status = (try? await Git.run(["status", "--porcelain"], in: repo)) ?? "unread"
        check("never in the repository", !status.contains("tasks.json"), status)
        guard let tab = app.store.selected else { return check("the task's tab", false) }
        _ = await eventually(10) { tab.workingDirectory == path }

        // The census's agent and conversation, noted into it.
        tab.paneResumes[ObjectIdentifier(tab.terminal)] = AgentResume(agent: .claude, session: "00000000-0000-4000-8000-00000000e2a1")
        app.noteTaskAgent(tab)
        check(
            "the agent's conversation is noted in the record",
            TaskRecords.shared.record(for: path)?.session == "00000000-0000-4000-8000-00000000e2a1")

        // The overview's card says the task; the board has its row, open.
        app.showAgentOverview(nil)
        await app.refreshAgentOverview()
        check("its card says the task", app.overview.cards.first { $0.id == tab.id }?.task == text)
        let row = app.overview.board.first { $0.worktree == path }
        check("the board has a row for it, open", row?.column == .open && row?.tab == tab.id, "\(String(describing: row))")
        app.overviewKey(.toggleMode)
        check("t shows the board", app.overview.mode == .tasks)
        if let view = app.overviewView {
            let tile = { Self.accessibilityActions("overview.task.\(path)", in: view)?.text ?? "not drawn" }
            let drawn = await eventually(3) { tile().contains(text) && tile().contains("Open") }
            check("the board draws the task in its column", drawn, tile())
        }
        app.overviewKey(.toggleMode)
        app.hideAgentOverview()

        // Its tab closed, the task stays, without a tab.
        app.closeTabsWithoutAsking([tab])
        app.showAgentOverview(nil)
        await app.refreshAgentOverview()
        let closed = app.overview.board.first { $0.worktree == path }
        check("a closed tab's task stays on the board, without a tab", closed?.column == .noTab && closed?.tab == nil, "\(String(describing: closed))")
        check("and under the cards", app.overview.tasksWithoutTab.contains { $0.worktree == path })
        if let view = app.overviewView {
            let heading = { Self.accessibilityElement("overview.closedTasks", in: view)?.text ?? "not drawn" }
            let said = await eventually(3) { heading().contains("without a tab") }
            check("the overview says so under the cards", said, heading())
        }

        // Opened again: a tab in its worktree, its agent back in its own conversation.
        var typed: String??
        app.taskReopenRecorder = { typed = $0 }
        // Recorded, never typed: no real agent starts from a scenario.
        if let closed { app.chooseTaskRow(closed, start: false) }
        app.taskReopenRecorder = nil
        check("Open Again closes the overview", app.overviewView?.isHidden == true)
        let reopened = app.store.selected
        check(
            "a tab in its worktree, named after its branch, its agent Claude",
            reopened?.title == "feat/recorded" && reopened?.agent == .claude && reopened?.workingDirectory == path,
            "\(reopened?.title ?? "nil") \(String(describing: reopened?.agent))")
        let command = (typed ?? nil) ?? ""
        check("Claude picks its own conversation back up", command.contains("--resume 00000000-0000-4000-8000-00000000e2a1"), command)
        if let reopened { app.closeTabsWithoutAsking([reopened]) }

        // A worktree removed takes its record with it.
        try? await git(["worktree", "remove", "--force", path], in: repo)
        await app.worktrees.refresh()
        check("a worktree gone takes its record", await eventually(5) { TaskRecords.shared.record(for: path) == nil })
    }
}
#endif
