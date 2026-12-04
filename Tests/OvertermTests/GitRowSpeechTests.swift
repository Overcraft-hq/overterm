import XCTest

@testable import OvertermCore
@testable import OvertermOvergit

/// GIT-U15: what the git rows say to VoiceOver — the name first, then what
/// their letters, marks and glyphs only show.
@MainActor
final class GitRowSpeechTests: XCTestCase {
    func testAChangedFileSaysWhatHappenedWhereAndHowMuch() {
        var file = ChangedFile(path: "Sources/app.swift", originalPath: nil, kind: .modified, isStaged: true, hasUnstaged: false, added: 3, removed: 1)
        XCTAssertEqual(GitRowSpeech.file(file), "app.swift, modified, in Sources, 3 lines added, 1 removed")
        file = ChangedFile(path: "README.md", originalPath: "OLD.md", kind: .renamed, isStaged: false, hasUnstaged: true)
        XCTAssertEqual(GitRowSpeech.file(file), "README.md, renamed, from OLD.md", "no folder, no counts unread")
        file.added = 1
        file.removed = 0
        XCTAssertEqual(GitRowSpeech.file(file), "README.md, renamed, from OLD.md, 1 line added, 0 removed")
    }

    func testTheStageBoxSaysWhetherItIsTicked() {
        XCTAssertEqual(GitRowSpeech.stage(.none), "not staged")
        XCTAssertEqual(GitRowSpeech.stage(.partial), "partly staged")
        XCTAssertEqual(GitRowSpeech.stage(.full), "staged")
    }

    func testAConflictSaysEachSide() {
        let file = ChangedFile(path: "a/b.txt", originalPath: nil, kind: .conflicted, isStaged: false, hasUnstaged: true)
        XCTAssertEqual(GitRowSpeech.conflict(file, detail: "both modified · 2 left"), "b.txt, conflicted, in a, both modified · 2 left")
    }

    func testABranchAndAFolder() {
        let ref = BranchRef(
            name: "feature/pay", isRemote: false, sha: "abc", upstream: "origin/feature/pay", ahead: 2, behind: 1, isGone: true,
            date: Date(timeIntervalSince1970: 0), subject: "")
        let rows = BranchTree.rows([ref], expanded: ["feature"])
        let folder = rows.first { $0.isFolder }!
        let leaf = rows.first { !$0.isFolder }!
        XCTAssertEqual(GitRowSpeech.branch(folder, isCurrent: false, isOpen: true), "feature, folder of 1 branch, open")
        XCTAssertEqual(GitRowSpeech.branch(leaf, isCurrent: true, isOpen: false), "pay, checked out, 2 ahead, 1 behind, its upstream is gone")
    }

    func testAPullRequestSaysItsMarksAndCI() {
        var pr = PullRequestSummary(number: 42, title: "Stream the export", branch: "feat/billing", state: .draft, url: nil, checks: CheckSummary(passed: 3, failed: 1))
        pr.reviewDecision = .approved
        let marks = PullRequestRowView.marks(pr, me: nil).map(\.help)
        XCTAssertEqual(
            GitRowSpeech.pullRequest(pr, isCurrent: true, marks: marks),
            "Pull request 42, Stream the export, branch feat/billing, draft, this checkout's, approved, checks failing")
        pr = PullRequestSummary(number: 7, title: "t", branch: "b", state: .open, url: nil, checks: CheckSummary())
        XCTAssertEqual(GitRowSpeech.pullRequest(pr, isCurrent: false, marks: []), "Pull request 7, t, branch b", "open and no checks: nothing more")
    }

    func testChecksAndAStash() {
        XCTAssertEqual(GitRowSpeech.checkRow(Check(name: "Lint", state: .failure, url: nil, workflow: "CI")), "Lint, CI, failed")
        XCTAssertEqual(GitRowSpeech.checks(.pending), "checks running")
        XCTAssertNil(GitRowSpeech.checks(.none))
        let stash = Stash(ref: "stash@{0}", sha: "abc", relative: "2 hours ago", subject: "WIP on main")
        XCTAssertEqual(GitRowSpeech.stash(stash), "WIP on main, stash@{0}, 2 hours ago")
    }

    func testARowsMenuIsItsActionsSubmenusNamed() {
        let entries: [OvergitMenuEntry] = [
            .item("Stage") {}, .divider, .submenu("Copy", [.item("Path") {}, .item("Name") {}]), .item("Discard Changes…", destructive: true) {},
        ]
        XCTAssertEqual(OvergitMenuEntry.actions(entries).map(\.title), ["Stage", "Copy ▸ Path", "Copy ▸ Name", "Discard Changes…"])
    }
}
