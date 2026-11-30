import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-N6: each worktree's own state — git's answers read, the row's line,
/// the order what needs you comes in, and a real worktree read.
final class WorktreeStatusTests: XCTestCase {
    func testGitsAnswersAreRead() {
        XCTAssertEqual(WorktreeStatus.parseLeftRight("5\t3\n").map { [$0.behind, $0.ahead] }, [5, 3], "the base's side first")
        XCTAssertNil(WorktreeStatus.parseLeftRight("fatal: bad revision\n"))
        let stat = WorktreeStatus.parseShortstat(" 3 files changed, 10 insertions(+), 2 deletions(-)\n")
        XCTAssertEqual([stat.files, stat.insertions, stat.deletions], [3, 10, 2])
        let onlyDeleted = WorktreeStatus.parseShortstat(" 1 file changed, 4 deletions(-)")
        XCTAssertEqual([onlyDeleted.files, onlyDeleted.insertions, onlyDeleted.deletions], [1, 0, 4], "a part left out is zero")
        XCTAssertEqual(WorktreeStatus.parseShortstat("").files, 0)
        XCTAssertEqual(WorktreeStatus.parseCommitTime("1700000000\n"), Date(timeIntervalSince1970: 1_700_000_000))
    }

    func testTheRowSaysWhatIsKnownAndNothingElse() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        let status = WorktreeStatus(ahead: 3, behind: 5, files: 2, insertions: 12, deletions: 4, lastCommit: now.addingTimeInterval(-7200), base: "origin/main")
        XCTAssertEqual(status.summary(now: now), "↑3 ↓5 · +12 −4 · 2h")
        XCTAssertEqual(WorktreeStatus(ahead: 0, behind: 0, base: "origin/main").summary(now: now), "level with main")
        XCTAssertEqual(WorktreeStatus(ahead: 2, behind: 0, base: "main").summary(now: now), "↑2")
        XCTAssertEqual(WorktreeStatus(lastCommit: now).summary(now: now), "now", "no base: no counts, never zeros")
        XCTAssertTrue(status.help(now: now).contains("3 commits ahead of origin/main, 5 behind"))
        XCTAssertEqual(WorktreeStatus.age(of: now.addingTimeInterval(-90), now: now), "1m")
        XCTAssertEqual(WorktreeStatus.age(of: now.addingTimeInterval(-3 * 86_400), now: now), "3d")
        XCTAssertEqual(WorktreeStatus.age(of: now.addingTimeInterval(-30 * 86_400), now: now), "4w")
    }

    func testWhatNeedsYouComesFirstWorstFirst() {
        let items = ["main", "quiet", "failing", "waiting", "changes"]
        let attention: [String: WorktreeAttention] = ["failing": .checksFailed, "waiting": .agentWaiting, "changes": .changesRequested]
        XCTAssertEqual(WorktreeAttention.ordered(items) { attention[$0] ?? .none }, ["waiting", "failing", "changes", "main", "quiet"])
        XCTAssertEqual(WorktreeAttention.ordered(["a", "b"]) { _ in .none }, ["a", "b"], "nothing needs you: git's order")
    }

    // MARK: Against real git

    private func git(_ args: [String], in dir: URL) async throws {
        _ = try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t"] + args, in: dir)
    }

    func testAWorktreeIsReadAgainstItsBase() async throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-wtstatus-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? FileManager.default.removeItem(at: base) }
        let repo = base.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await git(["init", "-q", "-b", "main"], in: repo)
        try "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try await git(["add", "a.txt"], in: repo)
        try await git(["commit", "-q", "-m", "init"], in: repo)
        let path = base.appendingPathComponent("wt-feature")
        try await git(["worktree", "add", "-q", "-b", "feature", path.path], in: repo)
        try await git(["commit", "-q", "--allow-empty", "-m", "f1"], in: path)
        try await git(["commit", "-q", "--allow-empty", "-m", "f2"], in: path)
        try await git(["commit", "-q", "--allow-empty", "-m", "on main"], in: repo)
        try "one\ntwo\nthree\n".write(to: path.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)

        let worktree = Worktree(path: path, head: nil, branch: "feature", isBare: false, isDetached: false, isLocked: false, isMain: false)
        let status = await WorktreeModel.status(of: worktree, base: "main")
        XCTAssertEqual(status.ahead, 2)
        XCTAssertEqual(status.behind, 1)
        XCTAssertEqual([status.files, status.insertions, status.deletions], [1, 2, 0], "the uncommitted edit, against HEAD")
        XCTAssertNotNil(status.lastCommit)
        let detached = Worktree(path: path, head: nil, branch: nil, isBare: false, isDetached: true, isLocked: false, isMain: false)
        let detachedStatus = await WorktreeModel.status(of: detached, base: "main")
        XCTAssertNil(detachedStatus.ahead, "detached: no counts")
    }
}
