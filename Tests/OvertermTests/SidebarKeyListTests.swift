import XCTest

@testable import Overterm
@testable import OvertermOvergit

/// A11Y-U2: the sidebar lists walked by keyboard — Sessions', Snippets'
/// and Overgit's worktrees.
@MainActor
final class SidebarKeyListTests: XCTestCase {
    func testTheWalkStartsAtAnEndAndHoldsAtTheOther() {
        let ids = ["a", "b", "c"]
        XCTAssertEqual(SidebarKeyList.move(from: nil, by: 1, in: ids), "a")
        XCTAssertEqual(SidebarKeyList.move(from: nil, by: -1, in: ids), "c")
        XCTAssertEqual(SidebarKeyList.move(from: "a", by: 1, in: ids), "b")
        XCTAssertEqual(SidebarKeyList.move(from: "c", by: 1, in: ids), "c")
        XCTAssertEqual(SidebarKeyList.move(from: "a", by: -1, in: ids), "a")
        XCTAssertEqual(SidebarKeyList.move(from: "gone", by: -1, in: ids), "c", "a row that went: from the end again")
        XCTAssertNil(SidebarKeyList.move(from: "a", by: 1, in: [String]()))
    }

    func testAnOpenWorktreesSectionListsItsRows() {
        let model = OvergitModel()
        let rows: [OvergitModel.KeyItem] = [.worktree("/r/main"), .worktree("/r/feature")]
        if model.isExpanded(.worktrees) { model.toggle(.worktrees) }
        XCTAssertFalse(model.keyItems(worktrees: rows).contains(.worktree("/r/main")), "closed, only its title")
        model.toggle(.worktrees)
        let items = model.keyItems(worktrees: rows)
        let title = items.firstIndex(of: .section(.worktrees))
        XCTAssertNotNil(title)
        XCTAssertEqual(title.map { Array(items[($0 + 1)...].prefix(2)) }, rows, "its worktrees right under its title")
        model.keyFocus = .section(.worktrees)
        model.moveKeyFocus(by: 1, worktrees: rows)
        XCTAssertEqual(model.keyFocus, .worktree("/r/main"))
        model.setKeySectionOpen(false)
        XCTAssertEqual(model.keyFocus, .section(.worktrees), "← on a row: back to its title")
        XCTAssertFalse(model.isExpanded(.worktrees))
    }
}
