import XCTest

@testable import OvertermOvergit

final class OvergitRowTapTests: XCTestCase {
    func testABranchComparesWithTheCheckedOutOne() {
        XCTAssertEqual(OvergitRowTap.branch(isFolder: false, branch: "feature/a", current: "main"), .compare(base: "main", head: "feature/a"))
        XCTAssertEqual(OvergitRowTap.branch(isFolder: false, branch: "main", current: "main"), .none, "itself: nothing to compare")
        XCTAssertEqual(OvergitRowTap.branch(isFolder: false, branch: "main", current: nil), .none, "a detached HEAD: no base")
        XCTAssertEqual(OvergitRowTap.branch(isFolder: true, branch: nil, current: "main"), .toggle, "a folder opens")
    }

    func testATagsRefIsItsOwnAndPeeled() {
        XCTAssertEqual(OvergitRowTap.tagRef("v1.6.8"), "refs/tags/v1.6.8^{commit}")
    }
}
