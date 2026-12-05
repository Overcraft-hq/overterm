import XCTest

@testable import Overterm
@testable import OvertermShell

/// TERM-U12: a pinned tab's rename, in its popover, takes a name as the
/// strip's in-place field does; ⌘W's note says why the tab stays.
@MainActor
final class PinnedTabTests: XCTestCase {
    func testARenameTakesTheNameTrimmedAndEmptyOrTheShellsTitleFollowsTheShell() {
        XCTAssertEqual(TabRename.customTitle(draft: "  api  ", shellTitle: "zsh"), "api")
        XCTAssertNil(TabRename.customTitle(draft: "   ", shellTitle: "zsh"))
        XCTAssertNil(TabRename.customTitle(draft: "zsh", shellTitle: "zsh"))
        XCTAssertNil(TabRename.customTitle(draft: " zsh ", shellTitle: "zsh"))
    }

    func testThePopoversRenameCommitsAndCancels() {
        let tab = Tab(terminal: TerminalView())
        tab.customTitle = "old"
        var ended = 0
        let model = PinnedRenameModel(tab: tab) { ended += 1 }
        XCTAssertEqual(model.draft, "old", "starts from the name shown")
        model.draft = "logs "
        model.commit()
        XCTAssertEqual(tab.customTitle, "logs")
        XCTAssertEqual(ended, 1)

        let again = PinnedRenameModel(tab: tab) { ended += 1 }
        again.draft = "never"
        again.cancel()
        XCTAssertEqual(tab.customTitle, "logs", "Esc changes nothing")
        XCTAssertEqual(ended, 2)

        let cleared = PinnedRenameModel(tab: tab) {}
        cleared.draft = ""
        cleared.commit()
        XCTAssertNil(tab.customTitle, "empty: back to the shell's title")
    }

    func testTheCloseNoteSaysWhy() {
        XCTAssertEqual(PinnedCloseNote.text, "Pinned: unpin to close")
    }

}
