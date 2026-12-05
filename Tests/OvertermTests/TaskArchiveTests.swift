import XCTest

@testable import Overterm
@testable import OvertermCore

/// #61: Archive Task and Restore — refused with the reason where work
/// would be lost, the record kept as archived (never pruned, on the board
/// in its own column), restored at its old place or a free one beside it.
final class TaskArchiveTests: XCTestCase {
    private var scratch: URL!

    override func setUpWithError() throws {
        scratch = FileManager.default.temporaryDirectory.appendingPathComponent("task-archive-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: scratch)
    }

    // MARK: Refusals and words

    func testUncommittedWorkIsRefusedUnlessTicked() {
        let dirty = TaskArchive.Facts(name: "billing", branch: "feat/billing", uncommitted: 3)
        let refusal = TaskArchive.refusal(dirty, commit: false)
        XCTAssertNotNil(refusal)
        XCTAssertTrue(refusal?.contains("3 files not committed") == true, refusal ?? "")
        XCTAssertNil(TaskArchive.refusal(dirty, commit: true))
        XCTAssertEqual(TaskArchive.commitBox(dirty), "Commit its 3 files to feat/billing first")
        XCTAssertTrue(TaskArchive.question(dirty).detail.contains("tick the box"))
    }

    func testCleanNeedsNoBox() {
        let clean = TaskArchive.Facts(name: "billing", branch: "feat/billing", archiveCommand: "make clean")
        XCTAssertNil(TaskArchive.refusal(clean, commit: false))
        XCTAssertNil(TaskArchive.commitBox(clean))
        let question = TaskArchive.question(clean)
        XCTAssertEqual(question.title, "Archive “billing”?")
        XCTAssertTrue(question.detail.contains("feat/billing is kept"))
        XCTAssertTrue(question.detail.contains("“make clean” runs"))
    }

    func testMainAndDetachedAreNeverArchived() {
        XCTAssertNotNil(TaskArchive.refusal(.init(name: "repo", branch: "main", isMain: true), commit: true))
        XCTAssertNotNil(TaskArchive.refusal(.init(name: "x", branch: nil), commit: true))
    }

    func testCommitMessage() {
        let record = TaskRecord(worktree: "/tmp/fake-wt", repo: "/tmp/fake", branch: "feat/x", task: "Add the coupon field\nmore")
        XCTAssertTrue(TaskArchive.commitMessage(record).hasPrefix("Work in progress: Add the coupon field"))
        XCTAssertEqual(TaskArchive.commitMessage(nil), "Work in progress, archived by Overterm")
    }

    // MARK: Restore's place

    func testRestorePathChoice() {
        XCTAssertEqual(TaskArchive.restorePath(original: "/tmp/fake-wt") { _ in false }, "/tmp/fake-wt")
        let taken: Set<String> = ["/tmp/fake-wt", "/tmp/fake-wt-2"]
        XCTAssertEqual(TaskArchive.restorePath(original: "/tmp/fake-wt") { taken.contains($0) }, "/tmp/fake-wt-3")
    }

    // MARK: The record's states

    @MainActor
    func testArchivedRecordsAreKeptAndRestored() throws {
        let file = scratch.appendingPathComponent("tasks.json")
        let records = TaskRecords(file: file)
        let record = TaskRecord(worktree: "/tmp/fake-wt-a", repo: "/tmp/fake", branch: "feat/a", task: "Do a", agent: .claude, session: "abc")
        records.started(record)
        records.started(TaskRecord(worktree: "/tmp/fake-wt-b", repo: "/tmp/fake", branch: "feat/b"))
        records.archive(record, head: "0123abcd", committed: true)
        XCTAssertEqual(records.record(for: "/tmp/fake-wt-a")?.archived?.head, "0123abcd")
        XCTAssertEqual(records.record(for: "/tmp/fake-wt-a")?.archived?.committed, true)

        // Its worktree gone: kept; another's gone: forgotten.
        records.pruneGone(exists: { _ in false })
        XCTAssertEqual(records.records.map(\.worktree), ["/tmp/fake-wt-a"])
        // Read again from the file: still archived, its session kept.
        let read = TaskRecords(file: file).record(for: "/tmp/fake-wt-a")
        XCTAssertTrue(read?.isArchived == true)
        XCTAssertEqual(read?.session, "abc")
        // An archived record isn't a live worktree's.
        XCTAssertNil(records.record(containing: "/tmp/fake-wt-a/src"))

        // Restored somewhere else: live again there, its text and session kept.
        records.restore(read!, at: "/tmp/fake-wt-a-2")
        XCTAssertNil(records.record(for: "/tmp/fake-wt-a"))
        let restored = records.record(for: "/tmp/fake-wt-a-2")
        XCTAssertFalse(restored?.isArchived ?? true)
        XCTAssertEqual(restored?.task, "Do a")
        XCTAssertEqual(restored?.session, "abc")
        XCTAssertEqual(restored?.branch, "feat/a")
    }

    func testAnOlderRecordReadsAsLive() throws {
        let json = #"[{"worktree":"/tmp/fake-wt","repo":"/tmp/fake","branch":"feat/x","created":"2026-11-01T10:00:00Z"}]"#
        let file = scratch.appendingPathComponent("old.json")
        try json.write(to: file, atomically: true, encoding: .utf8)
        XCTAssertEqual(TaskRecordStore.load(file: file).first?.isArchived, false)
    }

    func testTheBoardListsArchivedTasks() {
        var archived = TaskRecord(worktree: "/tmp/fake-wt-a", repo: "/tmp/fake", branch: "feat/a")
        archived.archived = .init(date: Date())
        let live = TaskRecord(worktree: "/tmp/fake-wt-b", repo: "/tmp/fake", branch: "feat/b")
        // A tab whose folder is the old path doesn't count for the archived row.
        let rows = TaskBoard.rows(
            records: [archived, live], worktrees: [.init(path: "/tmp/fake-wt-b", branch: "feat/b")],
            tabs: [.init(id: UUID(), directory: "/tmp/fake-wt-a")])
        XCTAssertEqual(rows.first { $0.worktree == "/tmp/fake-wt-a" }?.column, .archived)
        XCTAssertNil(rows.first { $0.worktree == "/tmp/fake-wt-a" }?.tab)
        XCTAssertEqual(rows.last?.column, .archived, "archived comes last")
        XCTAssertEqual(TaskBoard.Column.archived.title, "Archived")
    }
}
