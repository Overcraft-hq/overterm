import XCTest

@testable import OvertermShell

final class ClosedTabsTests: XCTestCase {
    private func closed(_ title: String, texts: [String?] = [nil]) -> ClosedTab {
        ClosedTab(state: .init(workingDirectory: "/tmp", isPinned: false), texts: texts, title: title)
    }

    func testTheNewestComesBackFirstAndOnlyTheLastTenAreKept() {
        var tabs = ClosedTabs()
        XCTAssertTrue(tabs.isEmpty)
        for i in 1...12 { tabs.push(closed("tab \(i)")) }
        XCTAssertEqual(tabs.tabs.count, ClosedTabs.limit)
        XCTAssertEqual(tabs.tabs.first?.title, "tab 3", "the oldest go first")
        XCTAssertEqual(tabs.pop()?.title, "tab 12")
        XCTAssertEqual(tabs.pop()?.title, "tab 11")
        XCTAssertEqual(tabs.tabs.count, 8)
    }

    func testOnlyAShellsTextIsKept() {
        XCTAssertTrue(ClosedTab.keepsText(agent: false, terraformSensitive: false))
        XCTAssertFalse(ClosedTab.keepsText(agent: true, terraformSensitive: false), "an agent's conversation isn't a shell's text")
        XCTAssertFalse(ClosedTab.keepsText(agent: false, terraformSensitive: true), "what Terraform keeps secret, never")
    }

    func testTokensNameTheirPaneAndNothingElse() {
        XCTAssertEqual(ClosedTab.index(of: ClosedTab.token(3)), 3)
        XCTAssertNil(ClosedTab.index(of: "0B1C-saved.txt"))
        XCTAssertNil(ClosedTab.index(of: nil))
    }

    func testASingleTabsTextIsWrittenOnlyWhenItComesBack() {
        var tab = closed("one", texts: ["$ make\nok"])
        tab.state.scrollback = ClosedTab.token(0)
        var written: [String] = []
        let state = tab.resolved { text in
            written.append(text)
            return "file-\(written.count).txt"
        }
        XCTAssertEqual(written, ["$ make\nok"])
        XCTAssertEqual(state.scrollback, "file-1.txt")
    }

    func testASplitTabsPanesEachGetTheirOwnText() {
        var tab = closed("split", texts: ["left", nil, "bottom"])
        tab.state.panes = .split(
            axis: "horizontal", ratio: 0.5, first: .pane(directory: "/a", scrollback: ClosedTab.token(0)),
            second: .split(
                axis: "vertical", ratio: 0.4, first: .pane(directory: "/b", scrollback: nil),
                second: .pane(directory: "/c", scrollback: ClosedTab.token(2))))
        let state = tab.resolved { "saved-\($0)" }
        XCTAssertEqual(state.panes?.scrollbackFiles, ["saved-left", "saved-bottom"])
        guard case .split(_, let ratio, .pane(let first, _), .split(_, _, .pane(let middle, nil), _)) = state.panes else {
            return XCTFail("the layout keeps its shape: \(String(describing: state.panes))")
        }
        XCTAssertEqual(ratio, 0.5)
        XCTAssertEqual(first, "/a")
        XCTAssertEqual(middle, "/b")
    }

    func testATextThatCouldntBeWrittenComesBackAsAPlainShell() {
        var tab = closed("one", texts: ["text"])
        tab.state.scrollback = ClosedTab.token(0)
        XCTAssertNil(tab.resolved { _ in nil }.scrollback)
    }
}
