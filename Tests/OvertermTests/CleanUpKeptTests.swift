import XCTest

@testable import Overterm

/// ACT-G2: Clean Up Merged names the processes that keep a worktree and
/// offers to stop them only where the whole listing allows it.
final class CleanUpKeptTests: XCTestCase {
    private func held(_ count: Int, stoppable: Int? = nil, complete: Bool = true, dirty: Bool = false) -> CleanUpKept.Held {
        CleanUpKept.Held(
            name: "web", lines: (0..<count).map { "node (pid \(4000 + $0)) — runs in it" }, stoppable: stoppable ?? count, complete: complete, dirty: dirty)
    }

    func testItsProcessesAreListedUnderIt() {
        XCTAssertEqual(
            CleanUpKept.lines(held(2)), ["• web — 2 processes run in it:", "    node (pid 4000) — runs in it", "    node (pid 4001) — runs in it"])
        let many = CleanUpKept.lines(held(7))
        XCTAssertEqual(many.count, 7, "five, then how many more")
        XCTAssertEqual(many.last, "    …and 2 more")
        XCTAssertEqual(held(1).reason, "1 process runs in it")
    }

    func testOfferedOnlyWhenEveryOneCanBeStopped() {
        XCTAssertTrue(held(2).offered)
        XCTAssertFalse(held(2, complete: false).offered, "a listing cut short stays kept")
        XCTAssertFalse(held(2, stoppable: 1).offered, "one the policy won't stop here")
        XCTAssertFalse(held(2, dirty: true).offered, "uncommitted changes: removal would refuse")
        XCTAssertFalse(held(0).offered)
        XCTAssertEqual(CleanUpKept.lines(held(1, complete: false)).last, "    (the listing may be incomplete — it stays)")
        XCTAssertEqual(CleanUpKept.lines(held(1, dirty: true)).last, "    (it has uncommitted changes — it stays)")
        XCTAssertNil(held(1).notOffered)
    }

    func testTheBoxSaysWhatItStops() {
        XCTAssertEqual(CleanUpKept.boxTitle([held(1)]), "Also stop its process and remove “web”…")
        XCTAssertEqual(CleanUpKept.boxTitle([held(2), held(1)]), "Also stop their 3 processes and remove 2 kept worktrees…")
    }
}
