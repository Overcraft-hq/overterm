import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// ⌘F's tabs: All shows a few of each kind, the others one kind in full.
final class SpotlightScopeTests: XCTestCase {
    private let names = (1...8).map { "src/file\($0).swift" }
    private let contents = (1...20).map { ContentMatch(path: "src/a.swift", line: $0, text: "match") }
    private let notes = (1...3).map { ContentMatch(path: "Note\($0).md", line: $0, text: "match") }

    private func rows(_ scope: SpotlightModel.Scope) -> [SpotlightModel.Row] {
        SpotlightModel.rows(scope: scope, query: "match", terminalTotal: 4, names: names, contents: contents, notes: notes)
    }

    func testAllShowsAFewOfEachAndTheNotesBeforeTheEnd() {
        let all = rows(.all)
        XCTAssertEqual(all.first, .terminal(total: 4))
        XCTAssertEqual(all.filter { if case .file = $0 { true } else { false } }.count, 5, "five of the files")
        XCTAssertTrue(all.contains(.more(.files, count: 28)), "and the rest behind Files")
        XCTAssertEqual(all.filter { if case .note = $0 { true } else { false } }.count, 3, "every note: there are three")
        XCTAssertFalse(all.contains { if case .more(.notes, _) = $0 { true } else { false } })
        XCTAssertLessThanOrEqual(all.count, 1 + 5 + 1 + 3, "no long scroll to the notes")
    }

    func testEachTabItsKindInFull() {
        XCTAssertEqual(rows(.files).count, 28)
        XCTAssertEqual(rows(.notes).count, 3)
        XCTAssertEqual(rows(.terminal), [.terminal(total: 4)])
        XCTAssertTrue(SpotlightModel.rows(scope: .all, query: "", terminalTotal: nil, names: [], contents: [], notes: []).isEmpty)
    }

    func testOtherPanesComeAfterTheTerminalAndInFullUnderTabs() {
        let panes = (0..<7).map { PaneMatch(tabID: UUID(), paneIndex: 0, tabTitle: "t\($0)", paneCount: 1, lines: 1, context: "match") }
        let all = SpotlightModel.rows(scope: .all, query: "match", terminalTotal: 4, names: [], contents: [], notes: [], panes: panes)
        XCTAssertEqual(all.first, .terminal(total: 4))
        XCTAssertEqual(all.dropFirst().prefix(5).map(\.id), panes.prefix(5).map { SpotlightModel.Row.pane($0).id }, "five of them next")
        XCTAssertTrue(all.contains(.more(.tabs, count: 7)))
        XCTAssertEqual(SpotlightModel.rows(scope: .tabs, query: "match", terminalTotal: 4, names: [], contents: [], notes: [], panes: panes).count, 7)
    }

    /// EDIT-U4: the editor's selection is the query — one line of it.
    func testASelectionIsTheQueryWhenItIsOneLine() {
        XCTAssertEqual(SpotlightModel.needle(fromSelection: "needleword"), "needleword")
        XCTAssertEqual(SpotlightModel.needle(fromSelection: "  let x = 1 \n"), "let x = 1", "trimmed, a line's end too")
        XCTAssertNil(SpotlightModel.needle(fromSelection: "one\ntwo"), "two lines aren't a query")
        XCTAssertNil(SpotlightModel.needle(fromSelection: " \t\n"))
        XCTAssertNil(SpotlightModel.needle(fromSelection: ""))
        XCTAssertNil(SpotlightModel.needle(fromSelection: String(repeating: "a", count: SpotlightModel.needleLimit + 1)))
        XCTAssertNotNil(SpotlightModel.needle(fromSelection: String(repeating: "a", count: SpotlightModel.needleLimit)))
    }
}
