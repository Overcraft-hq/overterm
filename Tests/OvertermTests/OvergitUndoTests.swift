import XCTest

@testable import Overterm
@testable import OvertermCore

final class OvergitUndoTests: XCTestCase {
    private func commit(_ sha: String) -> Commit {
        Commit(
            sha: sha, shortSHA: String(sha.prefix(7)), parents: [], author: "Ada", authorEmail: "ada@example.test", date: Date(), relative: "now",
            subject: "s", body: "", refs: [])
    }

    func testWhatEachUndoRuns() {
        let moved = OvergitUndo(.moved(branch: "main", from: "aaaaaaa111", to: "bbbbbbb222"), what: "Reset to bbbbbbb")
        XCTAssertEqual(moved.title, "Undo Reset to bbbbbbb")
        XCTAssertEqual(moved.arguments, ["reset", "--keep", "aaaaaaa111"], "changes in the files kept")
        XCTAssertTrue(moved.stillApplies(branch: "main", head: "bbbbbbb222"))
        XCTAssertFalse(moved.stillApplies(branch: "main", head: "ccccccc333"), "moved again since")
        XCTAssertFalse(moved.stillApplies(branch: "other", head: "bbbbbbb222"), "another branch")
        XCTAssertTrue(moved.question(branch: "main").detail.contains("back to aaaaaaa"))
        XCTAssertEqual(OvergitUndo(.deletedBranch(name: "feat", sha: "abc"), what: "Delete of feat").arguments, ["branch", "feat", "abc"])
        XCTAssertEqual(
            OvergitUndo(.droppedStash(sha: "abc", message: "WIP on main"), what: "Drop").arguments, ["stash", "store", "-m", "WIP on main", "abc"])
    }

    func testWhichCommandsMoveHEAD() {
        XCTAssertEqual(OvergitUndo.what(.reset(commit("1234567abc"), .soft)), "Reset to 1234567")
        XCTAssertEqual(OvergitUndo.what(.merge("feature")), "Merge of feature")
        XCTAssertEqual(OvergitUndo.what(.resetHere("89abcdef00")), "Reset to 89abcde")
        XCTAssertNil(OvergitUndo.what(.push), "a push moves nothing here")
        XCTAssertNil(OvergitUndo.what(.fetch))
        XCTAssertNil(OvergitUndo.what(.undo(OvergitUndo(.deletedBranch(name: "x", sha: "y"), what: "x"))))
    }

    func testTheReflogIsRead() async throws {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("reflog-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: repo) }
        @discardableResult func git(_ arguments: [String]) async throws -> String { try await Git.run(arguments, in: repo) }
        try await git(["init", "-q", "-b", "main"])
        for (key, value) in [("user.email", "a@example.test"), ("user.name", "Ada"), ("commit.gpgsign", "false")] { try await git(["config", key, value]) }
        for subject in ["One", "Two"] {
            try subject.write(to: repo.appendingPathComponent(subject), atomically: true, encoding: .utf8)
            try await git(["add", "-A"])
            try await git(["commit", "-q", "-m", subject])
        }
        let two = try await git(OvergitUndo.headArguments).trimmingCharacters(in: .whitespacesAndNewlines)
        try await git(["reset", "-q", "--hard", "HEAD~1"])
        let entries = ReflogEntry.parse(try await git(ReflogEntry.arguments()))
        XCTAssertEqual(entries.map(\.selector), ["HEAD@{0}", "HEAD@{1}", "HEAD@{2}"])
        XCTAssertTrue(entries[0].subject.hasPrefix("reset: moving to"), entries[0].subject)
        XCTAssertEqual(entries[1].sha, two)
        XCTAssertEqual(entries[1].subject, "commit: Two")

        // Undo of that reset, the way the overview's row runs it.
        let undo = OvergitUndo(.moved(branch: "main", from: two, to: entries[0].sha), what: "Reset")
        try "kept".write(to: repo.appendingPathComponent("One"), atomically: true, encoding: .utf8)
        try await git(undo.arguments)
        let head = try await git(OvergitUndo.headArguments).trimmingCharacters(in: .whitespacesAndNewlines)
        XCTAssertEqual(head, two)
        XCTAssertEqual(try String(contentsOf: repo.appendingPathComponent("One"), encoding: .utf8), "kept", "the change in the files stays")
    }
}
