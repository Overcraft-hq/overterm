import XCTest

@testable import Overterm

/// ERA-N1 (Overcraft-hq/issue-tracker#71, #68): a task as a record of its
/// own, one a worktree, kept in Overterm's folder; the board's columns.
@MainActor
final class TaskRecordTests: XCTestCase {
    private var root: URL!
    private var file: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("task-records-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        file = root.appendingPathComponent("support/tasks.json")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func record(_ name: String, task: String = "", agent: Agent? = .claude, created: Date = Date()) -> TaskRecord {
        TaskRecord(worktree: "/r/proj-wt-\(name)", repo: "/r/proj", branch: "feat/\(name)", base: "main", task: task, agent: agent, created: created)
    }

    func testRecordsAreKeptInTheirFileAndReadBack() throws {
        let records = TaskRecords(file: file)
        records.started(record("a", task: "Sepete kupon ekle\nayrıntı"))
        let again = TaskRecords(file: file)
        XCTAssertEqual(again.records.map(\.branch), ["feat/a"])
        XCTAssertEqual(again.records.first?.title, "Sepete kupon ekle")
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
    }

    func testANewTaskInTheSameWorktreeReplacesTheOld() {
        let records = TaskRecords(file: file)
        records.started(record("a", task: "first"))
        records.started(record("a", task: "second"))
        XCTAssertEqual(records.records.map(\.task), ["second"])
    }

    func testTheAgentsConversationIsNotedFromAnyFolderInsideTheWorktree() {
        let records = TaskRecords(file: file)
        records.started(record("a"))
        records.noteAgent(.claude, session: "s-1", in: "/r/proj-wt-a/Sources")
        XCTAssertEqual(records.record(for: "/r/proj-wt-a")?.session, "s-1")
        // A read that came back empty keeps what was known.
        records.noteAgent(.claude, session: nil, in: "/r/proj-wt-a")
        XCTAssertEqual(records.record(for: "/r/proj-wt-a")?.session, "s-1")
        // Another agent started there replaces it, with its own.
        records.noteAgent(.codex, session: nil, in: "/r/proj-wt-a")
        XCTAssertEqual(records.record(for: "/r/proj-wt-a")?.agent, .codex)
        XCTAssertNil(records.record(for: "/r/proj-wt-a")?.session)
        // A folder no task's: nothing.
        records.noteAgent(.claude, session: "x", in: "/r/proj")
        XCTAssertEqual(records.records.count, 1)
    }

    func testTheLongestWorktreeHoldsAFolder() {
        let paths = ["/r/proj", "/r/proj/.worktrees/a", "/r/proj-wt-b"]
        XCTAssertEqual(TaskRecord.worktree(containing: "/r/proj/.worktrees/a/src", among: paths), "/r/proj/.worktrees/a")
        XCTAssertEqual(TaskRecord.worktree(containing: "/r/proj/src", among: paths), "/r/proj")
        XCTAssertNil(TaskRecord.worktree(containing: "/r/proj-wt-bb", among: paths))
    }

    func testPullRequestsAreNotedOnlyForTheirRepository() {
        let records = TaskRecords(file: file)
        records.started(record("a"))
        var other = record("b")
        other.repo = "/r/other"
        other.branch = "feat/a"
        records.started(other)
        records.notePullRequests(["feat/a": .init(number: 12, state: .open)], repo: "/r/proj")
        XCTAssertEqual(records.record(for: "/r/proj-wt-a")?.pullRequest, .init(number: 12, state: .open))
        XCTAssertNil(records.record(for: "/r/proj-wt-b")?.pullRequest)
    }

    func testAWorktreeGoneTakesItsRecord() {
        let records = TaskRecords(file: file)
        records.started(record("a"))
        records.started(record("b"))
        records.pruneGone { $0.hasSuffix("-a") }
        XCTAssertEqual(records.records.map(\.branch), ["feat/a"])
        records.forget("/r/proj-wt-a")
        XCTAssertTrue(records.records.isEmpty)
    }

    func testReopeningResumesClaudesOwnConversationElseTheLastOne() {
        var claude = record("a")
        claude.session = "abc-123"
        let launch = Settings.shared.launch(for: .claude)
        XCTAssertTrue(claude.reopenCommand(launch)?.contains("abc-123") == true, claude.reopenCommand(launch) ?? "nil")
        claude.session = nil
        XCTAssertTrue(claude.reopenCommand(launch)?.contains("--continue") == true)
        XCTAssertEqual(record("c", agent: .codex).reopenCommand(Settings.shared.launch(for: .codex))?.contains("resume --last"), true)
        XCTAssertNil(record("s", agent: nil).reopenCommand(launch))
    }

    func testAnOlderOrHandEditedFileStillReads() throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try #"[{"worktree": "/r/x", "branch": "b", "agent": "someday-agent"}]"#.write(to: file, atomically: true, encoding: .utf8)
        let read = TaskRecordStore.load(file: file)
        XCTAssertEqual(read.first?.worktree, "/r/x")
        XCTAssertNil(read.first?.agent)
        XCTAssertEqual(read.first?.title, "b")
    }

    func testTheBoardsColumns() {
        let tab = UUID()
        func facts(_ mark: TabActivity.Mark = .none, working: Bool = false) -> TaskBoard.TabFacts {
            TaskBoard.TabFacts(id: tab, directory: "/x", mark: mark, working: working)
        }
        XCTAssertEqual(TaskBoard.column(tab: facts(.waiting), pullRequest: .init(number: 1, state: .merged)), .needsYou)
        XCTAssertEqual(TaskBoard.column(tab: facts(.failed), pullRequest: nil), .needsYou)
        XCTAssertEqual(TaskBoard.column(tab: facts(working: true), pullRequest: nil), .working)
        XCTAssertEqual(TaskBoard.column(tab: facts(), pullRequest: .init(number: 1, state: .draft)), .review)
        XCTAssertEqual(TaskBoard.column(tab: nil, pullRequest: .init(number: 1, state: .merged)), .done)
        XCTAssertEqual(TaskBoard.column(tab: facts(.done), pullRequest: nil), .open)
        XCTAssertEqual(TaskBoard.column(tab: nil, pullRequest: nil), .noTab)
    }

    func testTheBoardHasARowAWorktree() {
        let old = record("a", task: "Old task", created: Date(timeIntervalSince1970: 1))
        let new = record("b", task: "New task", created: Date(timeIntervalSince1970: 2))
        let waiting = UUID()
        let rows = TaskBoard.rows(
            records: [old, new],
            worktrees: [
                .init(path: "/r/proj-wt-a", branch: "feat/a", pullRequest: .init(number: 7, state: .open)),
                .init(path: "/r/proj-wt-hand", branch: "by-hand"),
            ],
            tabs: [
                .init(id: UUID(), directory: "/r/proj-wt-b"),
                .init(id: waiting, directory: "/r/proj-wt-b/src", mark: .waiting),
                .init(id: UUID(), directory: "/r/proj"),
            ])
        XCTAssertEqual(rows.map(\.branch), ["feat/b", "feat/a", "by-hand"])
        XCTAssertEqual(rows.map(\.column), [.needsYou, .review, .noTab])
        XCTAssertEqual(rows[0].tab, waiting, "the most urgent of its tabs")
        XCTAssertEqual(rows[0].tabs, 2)
        XCTAssertEqual(rows[1].pullRequest?.number, 7, "the list's pull request, read now")
        XCTAssertEqual(rows[1].title, "Old task")
        XCTAssertNil(rows[2].record)
    }
}
