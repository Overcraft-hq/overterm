import XCTest

@testable import Overterm
@testable import OvertermCore

/// AGT-N2: Finish Task's steps, from what is read of a worktree — in order,
/// each to do, done or blocked with why; the worktree's removal never
/// offered while a tab is in it, nor for the main checkout.
final class FinishTaskTests: XCTestCase {
    private func facts(
        ahead: Int? = 2, files: Int = 0, pr: PullRequestSummary? = nil, merged: String? = nil, tabs: [String] = ["claude"], working: Int = 0,
        stack: String? = nil, stackUp: Bool = false, isMain: Bool = false
    ) -> FinishTask.Facts {
        FinishTask.Facts(
            name: "billing", path: "/tmp/fake-acme-billing", branch: "feat/billing", isMain: isMain, base: "origin/main", ahead: ahead, files: files,
            insertions: files * 3, deletions: files, pullRequest: pr, merged: merged, tabs: tabs, working: working, stack: stack, stackUp: stackUp)
    }

    private func pr(_ state: PullRequestSummary.State, failed: Int = 0) -> PullRequestSummary {
        PullRequestSummary(
            number: 42, title: "Stream the export", branch: "feat/billing", state: state, url: nil, checks: CheckSummary(passed: 3, failed: failed))
    }

    func testTheStepsComeInTheOrderATaskIsFinished() {
        XCTAssertEqual(FinishTask.rows(facts()).map(\.step), [.review, .pullRequest, .stack, .tabs, .worktree])
        XCTAssertEqual(FinishTask.next(facts()), .review)
        XCTAssertEqual(FinishTask.headline(facts(files: 1)), "feat/billing · 2 commits ahead of origin/main · 1 file not committed (+3 −1)")
    }

    func testReviewAndPullRequest() {
        let none = FinishTask.row(.review, facts(ahead: 0))
        XCTAssertEqual(none.state, .done)
        XCTAssertNil(none.button)
        XCTAssertEqual(FinishTask.row(.review, facts(files: 2)).detail, "2 commits since origin/main, 2 files not committed, in a review tab.")

        let create = FinishTask.row(.pullRequest, facts())
        XCTAssertEqual(create.state, .todo)
        XCTAssertEqual(create.button, "Create Pull Request…")
        XCTAssertEqual(FinishTask.row(.pullRequest, facts(ahead: 0, files: 1)).state, .blocked, "nothing committed: nothing to open one for")
        XCTAssertTrue(FinishTask.row(.pullRequest, facts(ahead: 0, files: 1)).detail.contains("commit first"))

        let open = FinishTask.row(.pullRequest, facts(pr: pr(.open, failed: 1)))
        XCTAssertEqual(open.title, "Pull request #42")
        XCTAssertEqual(open.detail, "Stream the export — open, 1 check failing.")
        XCTAssertEqual(open.state, .todo)
        XCTAssertEqual(FinishTask.row(.pullRequest, facts(pr: pr(.merged))).state, .done)
        XCTAssertEqual(FinishTask.row(.pullRequest, facts(merged: "merged into main")).state, .done)
        XCTAssertEqual(FinishTask.row(.pullRequest, facts(isMain: true)).state, .blocked)
    }

    func testTheStackIsTakenDownOnlyWhenUp() {
        XCTAssertEqual(FinishTask.row(.stack, facts()).state, .done)
        XCTAssertEqual(FinishTask.row(.stack, facts(stack: "stack down")).state, .done)
        let up = FinishTask.row(.stack, facts(stack: "stack 3/4 up", stackUp: true))
        XCTAssertEqual(up.state, .todo)
        XCTAssertTrue(up.destroys)
        XCTAssertTrue(up.detail.hasPrefix("Stack 3/4 up: docker compose down"), up.detail)
    }

    func testTabsThenTheWorktreeNeverWhileATabIsInIt() {
        let tabs = FinishTask.row(.tabs, facts(tabs: ["claude", "zsh"], working: 1))
        XCTAssertEqual(tabs.state, .todo)
        XCTAssertEqual(tabs.button, "Close 2 Tabs…")
        XCTAssertTrue(tabs.detail.contains("Its agent is still working"))

        let blocked = FinishTask.row(.worktree, facts())
        XCTAssertEqual(blocked.state, .blocked)
        XCTAssertNil(blocked.button, "no removal while a tab is in it")

        let remove = FinishTask.row(.worktree, facts(files: 1, tabs: []))
        XCTAssertEqual(remove.state, .todo)
        XCTAssertTrue(remove.destroys)
        XCTAssertEqual(remove.button, "Remove Worktree…")
        XCTAssertTrue(remove.detail.contains("The branch feat/billing is kept"), remove.detail)
        XCTAssertTrue(remove.detail.contains("asked again, with Force"), remove.detail)

        let main = FinishTask.row(.worktree, facts(tabs: [], isMain: true))
        XCTAssertEqual(main.state, .blocked)
        XCTAssertNil(main.button)
    }

    func testEveryDestructiveStepSaysSo() {
        let all = FinishTask.rows(facts(files: 1, tabs: ["claude"], stack: "stack 1/1 up", stackUp: true))
        XCTAssertEqual(all.filter(\.destroys).map(\.step), [.stack, .tabs])
        XCTAssertFalse(all.contains { $0.button?.lowercased().contains("delete") == true }, "nothing here deletes a branch")
    }
}
