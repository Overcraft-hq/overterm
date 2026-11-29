import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-U5: what a stopped merge's conflicts are, how many are resolved,
/// and what the agent is told.
final class MergeConflictTests: XCTestCase {
    func testStatusKeepsEachSidesLetters() {
        let files = GitStatus.parse(porcelainZ: "UU both.swift\0DU gone.swift\0UD theirs-gone.swift\0AA new.swift\0M  plain.swift\0")
        XCTAssertEqual(files.map(\.unmerged), ["UU", "DU", "AA", nil, "UD"])
        XCTAssertEqual(files.map(\.kind), [.conflicted, .conflicted, .conflicted, .modified, .conflicted])
    }

    func testTakingASide() {
        let both = MergeConflict(code: "UU")!
        XCTAssertTrue(both.hasMarkers)
        XCTAssertEqual(both.arguments(taking: .ours, path: "a.swift"), [["checkout", "--ours", "--", "a.swift"], ["add", "--", "a.swift"]])
        XCTAssertEqual(both.arguments(taking: .theirs, path: "a.swift"), [["checkout", "--theirs", "--", "a.swift"], ["add", "--", "a.swift"]])
        // The side that deleted it has no version: taking it removes the file.
        let deletedHere = MergeConflict(code: "DU")!
        XCTAssertFalse(deletedHere.hasMarkers)
        XCTAssertEqual(deletedHere.arguments(taking: .ours, path: "b"), [["rm", "--quiet", "--", "b"]])
        XCTAssertEqual(deletedHere.arguments(taking: .theirs, path: "b").first, ["checkout", "--theirs", "--", "b"])
        XCTAssertEqual(MergeConflict(code: "UD")!.arguments(taking: .theirs, path: "c"), [["rm", "--quiet", "--", "c"]])
        XCTAssertEqual(MergeConflict(code: "AU")!.summary, "added here")
        XCTAssertNil(MergeConflict(code: nil))
        let titles = GitInProgress.merge.sideTitles(branch: "main")
        XCTAssertEqual(MergeConflict.takeTitle(.ours, both, titles), "Keep main’s Version…")
        XCTAssertEqual(MergeConflict.takeTitle(.ours, deletedHere, titles), "Keep main’s Deletion…")
        XCTAssertEqual(GitInProgress.rebase.sideTitles(branch: "x").theirs, "Keep Your Commit’s Version")
    }

    func testMarkersCounted() {
        let text = """
            let a = 1
            <<<<<<< HEAD
            let b = 2
            =======
            let b = 3
            >>>>>>> feature
            middle
            <<<<<<< HEAD
            x
            ||||||| base
            y
            =======
            z
            >>>>>>> feature
            <<<<<<<< not a marker
            <<<<<<< left open
            """
        XCTAssertEqual(ConflictMarkers.count(in: text), ConflictMarkers.Count(conflicts: 2, firstLine: 2))
        XCTAssertEqual(ConflictMarkers.count(in: "clean\n"), ConflictMarkers.Count(conflicts: 0, firstLine: nil))
    }

    func testMergeMessagesList() {
        let message = """
            Merge branch 'feature/cart'

            # Conflicts:
            #\tSources/App.swift
            #\tREADME.md
            #
            # It looks like you may be committing a merge.
            """
        XCTAssertEqual(MergeConflictList.parse(mergeMessage: message), ["Sources/App.swift", "README.md"])
        XCTAssertEqual(MergeConflictList.parse(mergeMessage: "Merge branch 'x'\n"), [])
    }

    func testProgress() {
        let open = GitStatus.parse(porcelainZ: "UU b.swift\0")
        let progress = ConflictProgress(
            operation: .merge, unresolved: open, known: ["a.swift", "b.swift", "c.md"],
            markers: ["b.swift": ConflictMarkers.Count(conflicts: 2, firstLine: 4)])
        XCTAssertEqual(progress.counter, "2 of 3 resolved")
        XCTAssertEqual(progress.resolved, ["a.swift", "c.md"])
        XCTAssertEqual(progress.detail(of: open[0]), "both changed · 2 conflicts")
        let brief = ConflictBrief.text(progress, branch: "main")
        XCTAssertTrue(brief.hasPrefix("The merge on main stopped on conflicts."), brief)
        XCTAssertTrue(brief.contains("- b.swift (both changed · 2 conflicts)"), brief)
        XCTAssertTrue(brief.contains("Don't commit and don't run `git merge --continue`"), brief)
    }
}
