import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-N7: would two worktrees' branches conflict — git's answer read,
/// the row's words, the pairs bounded, and real repositories asked.
final class WorktreeConflictsTests: XCTestCase {
    func testGitsVersionDecides() {
        XCTAssertEqual(WorktreeConflicts.supported("git version 2.39.3 (Apple Git-146)\n"), true)
        XCTAssertEqual(WorktreeConflicts.supported("git version 2.38.0"), true)
        XCTAssertEqual(WorktreeConflicts.supported("git version 2.37.1"), false)
        XCTAssertEqual(WorktreeConflicts.supported("git version 3.0.0"), true)
        XCTAssertNil(WorktreeConflicts.supported(""), "unread: not said too old")
        XCTAssertEqual(WorktreeConflicts.unsupported(version: "git version 2.37.1"), "Conflict check needs git 2.38 or later (this is 2.37)")
    }

    func testItsAnswerIsRead() {
        let tree = String(repeating: "a", count: 40)
        XCTAssertEqual(WorktreeConflicts.parse("\(tree)\0"), [], "a tree and nothing else: clean")
        XCTAssertEqual(WorktreeConflicts.parse("\(tree)\0sp ace.txt\0x.txt\0x.txt\0"), ["sp ace.txt", "x.txt"])
        XCTAssertNil(WorktreeConflicts.parse(""), "exit 1 with nothing on stdout is an error, never clean")
        XCTAssertNil(WorktreeConflicts.parse("merge-tree: nope - not something we can merge\n"))
    }

    func testPairsAreBounded() {
        XCTAssertEqual(WorktreeConflicts.pairs(["a", "b", "c"], limit: 10).map { "\($0.0)-\($0.1)" }, ["a-b", "a-c", "b-c"])
        XCTAssertEqual(WorktreeConflicts.pairs(Array("abcdefghijkl").map(String.init), limit: 15).count, 15, "66 pairs, 15 asked")
        XCTAssertEqual(WorktreeConflicts.key("b", "a"), WorktreeConflicts.key("a", "b"), "either order, one answer")
    }

    func testTheRowSaysWithWhomAndWhere() {
        let base = WorktreeConflict(other: "origin/main", files: ["Sources/Auth/auth.swift"], isBase: true)
        XCTAssertEqual(WorktreeConflict.summary([base]), "conflicts with main in auth.swift")
        let more = WorktreeConflict(other: "main", files: ["a/auth.swift", "b.swift", "c.swift"], isBase: true)
        XCTAssertEqual(WorktreeConflict.summary([more]), "conflicts with main in auth.swift +2")
        let other = WorktreeConflict(other: "feat/login", files: ["x.swift"], isBase: false)
        XCTAssertEqual(WorktreeConflict.summary([other, base]), "conflicts with main, feat/login", "the base first")
        XCTAssertNil(WorktreeConflict.summary([]))
        XCTAssertTrue(WorktreeConflict.help([base]).contains("uncommitted changes aren't compared"), "what it can't see is said")
    }

    // MARK: Against real git

    private static func git(_ args: [String], in dir: URL) async throws {
        _ = try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t"] + args, in: dir)
    }

    private static func commit(_ text: String, to file: String, in dir: URL, message: String) async throws {
        try text.write(to: dir.appendingPathComponent(file), atomically: true, encoding: .utf8)
        try await Self.git(["add", file], in: dir)
        try await Self.git(["commit", "-q", "-m", message], in: dir)
    }

    @MainActor func testTrialMergesAgainstTheBaseAndEachOther() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-wtconflict-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? FileManager.default.removeItem(at: root) }
        let repo = root.appendingPathComponent("repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try await Self.git(["init", "-q", "-b", "main"], in: repo)
        try await Self.commit("one\n", to: "auth.swift", in: repo, message: "init")
        try await Self.commit("x\n", to: "shared.swift", in: repo, message: "shared")

        let a = root.appendingPathComponent("wt-a")
        let b = root.appendingPathComponent("wt-b")
        let c = root.appendingPathComponent("wt-c")
        try await Self.git(["worktree", "add", "-q", "-b", "feat/a", a.path], in: repo)
        try await Self.git(["worktree", "add", "-q", "-b", "feat/b", b.path], in: repo)
        try await Self.git(["worktree", "add", "-q", "-b", "feat/c", c.path], in: repo)
        // a and main both change auth.swift; b and c both change shared.swift.
        try await Self.commit("one from a\n", to: "auth.swift", in: a, message: "a")
        try await Self.commit("one from main\n", to: "auth.swift", in: repo, message: "main")
        try await Self.commit("x from b\n", to: "shared.swift", in: b, message: "b")
        try await Self.commit("x from c\n", to: "shared.swift", in: c, message: "c")
        // c's uncommitted edit to auth.swift isn't seen.
        try "dirty\n".write(to: c.appendingPathComponent("auth.swift"), atomically: true, encoding: .utf8)
        let headOfMain = try await Git.run(["rev-parse", "HEAD"], in: repo)

        let model = WorktreeModel()
        model.setAnchor(repo)
        try await waitFor { model.worktrees.count == 4 }
        model.readStatuses(force: true)
        try await waitFor { model.conflicts["feat/a"] != nil && model.conflicts["feat/b"] != nil && model.conflicts["feat/c"] != nil }

        XCTAssertEqual(model.conflicts["feat/a"], [WorktreeConflict(other: "main", files: ["auth.swift"], isBase: true)])
        XCTAssertEqual(model.conflicts["feat/b"], [WorktreeConflict(other: "feat/c", files: ["shared.swift"], isBase: false)])
        XCTAssertEqual(model.conflicts["feat/c"], [WorktreeConflict(other: "feat/b", files: ["shared.swift"], isBase: false)], "uncommitted auth.swift unseen")
        XCTAssertNil(model.conflictCheckNote)
        XCTAssertEqual(WorktreeConflict.summary(model.conflicts["feat/a"] ?? []), "conflicts with main in auth.swift")

        // No checkout was touched: each still has what it had.
        let headNow = try await Git.run(["rev-parse", "HEAD"], in: repo)
        XCTAssertEqual(headNow, headOfMain)
        XCTAssertEqual(try String(contentsOf: c.appendingPathComponent("auth.swift"), encoding: .utf8), "dirty\n")
        let status = try await Git.run(["status", "--porcelain"], in: repo)
        XCTAssertEqual(status, "", "the main checkout is clean")

        // a resolved by merging main: its conflict goes at the next read.
        try await Self.git(["merge", "-q", "-X", "ours", "--no-edit", "main"], in: a)
        model.readStatuses(force: true)
        try await waitFor { model.conflicts["feat/a"] == nil }
    }

    @MainActor private func waitFor(_ condition: () -> Bool) async throws {
        for _ in 0..<100 {
            if condition() { return }
            try await Task.sleep(nanoseconds: 100_000_000)
        }
        XCTFail("timed out")
    }
}
