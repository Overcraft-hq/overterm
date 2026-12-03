import XCTest

@testable import OvertermCore
@testable import OvertermOvergit

/// A11Y-G6: what the drawn views say to VoiceOver — a commit row its
/// branches and the graph beside it, the scroll map its commands.
final class DrawnViewsAccessibilityTests: XCTestCase {
    private func commit(_ sha: String, _ parents: [String], refs: [CommitRef] = [], subject: String? = nil) -> Commit {
        Commit(
            sha: sha, shortSHA: sha, parents: parents, author: "Ada", authorEmail: "a@a",
            date: Date(timeIntervalSince1970: 0), relative: "2 hours ago", subject: subject ?? "Commit \(sha)", body: "", refs: refs)
    }

    func testACommitRowSaysItsBranchesAndTheGraph() {
        // m merges b into a's line; HEAD on main at m.
        let commits = [
            commit(
                "m", ["a", "b"],
                refs: [
                    CommitRef(kind: .head, name: "main", isHead: true), CommitRef(kind: .remote, name: "origin/main", isHead: false),
                    CommitRef(kind: .tag, name: "v1.2", isHead: false),
                ], subject: "Merge feature"),
            commit("b", ["a"], refs: [CommitRef(kind: .branch, name: "feature", isHead: false)]),
            commit("a", []),
        ]
        let rows = GraphLayout.rows(for: commits)
        let merge = CommitRowRefs.accessibilityLabel(commits[0], row: rows[0])
        XCTAssertEqual(
            merge, "Merge feature, m by Ada, 2 hours ago, HEAD, branch main, on origin/main, tag v1.2, merge of 2 parents, a branch's newest commit")
        let feature = CommitRowRefs.accessibilityLabel(commits[1], row: rows[1])
        XCTAssertTrue(feature.contains("branch feature"), feature)
        XCTAssertFalse(feature.contains("merge"), feature)
        let base = CommitRowRefs.accessibilityLabel(commits[2], row: rows[2])
        XCTAssertTrue(base.hasSuffix("2 branches join here"), "a, where the merge's two lines meet: \(base)")
        XCTAssertEqual(CommitRowRefs.accessibilityLabel(commits[2], row: nil), "Commit a, a by Ada, 2 hours ago", "no graph, no graph words")
    }

    func testTheScrollMapSaysItsCommands() {
        var ledger = CommandLedger()
        XCTAssertEqual(ledger.accessibilitySummary, "No commands yet")
        func at(_ total: UInt64) { ledger.scrolled(total: total, offset: total > 40 ? total - 40 : 0, rows: min(40, total)) }
        at(10)
        ledger.began(command: "make")
        at(20)
        ledger.finished(exitCode: 0, seconds: 1)
        XCTAssertEqual(ledger.accessibilitySummary, "1 command, none failed")
        ledger.began(command: "make test")
        at(30)
        ledger.finished(exitCode: 2, seconds: 1)
        ledger.began(command: "make e2e")
        at(1_500)
        XCTAssertEqual(ledger.accessibilitySummary, "3 commands, 1 failed, 1 running")
    }
}
