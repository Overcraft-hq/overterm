import AppKit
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
        XCTAssertTrue(all.contains(.more(.files, count: 28, cut: false)), "and the rest behind Files")
        XCTAssertEqual(all.filter { if case .note = $0 { true } else { false } }.count, 3, "every note: there are three")
        XCTAssertFalse(all.contains { if case .more(.notes, _, _) = $0 { true } else { false } })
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
        XCTAssertTrue(all.contains(.more(.tabs, count: 7, cut: false)))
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

    // MARK: Cut short (EDIT-U5)

    /// A list cut at a limit ends with the refine row in its own tab, and
    /// All's "more" row says there are more than it counted.
    func testACutListEndsWithTheRefineRowInEveryScope() {
        let files = SpotlightModel.rows(
            scope: .files, query: "match", terminalTotal: 4, names: names, contents: contents, notes: notes, cut: [.files])
        XCTAssertEqual(files.count, 28 + 1)
        XCTAssertEqual(files.last, .refine(.files))
        let notesTab = SpotlightModel.rows(
            scope: .notes, query: "match", terminalTotal: 4, names: names, contents: contents, notes: notes, cut: [.notes])
        XCTAssertEqual(notesTab.last, .refine(.notes))
        XCTAssertEqual(notesTab.count, 3 + 1)
        let all = SpotlightModel.rows(
            scope: .all, query: "match", terminalTotal: 4, names: names, contents: contents, notes: notes, cut: [.files, .notes])
        XCTAssertTrue(all.contains(.more(.files, count: 28, cut: true)))
        XCTAssertTrue(all.contains(.more(.notes, count: 3, cut: true)), "three notes shown, but more matched: said, not hidden")
        XCTAssertFalse(all.contains { if case .refine = $0 { true } else { false } }, "All says it with its more rows")
    }

    func testAListNotCutHasNoRefineRow() {
        XCTAssertFalse(rows(.files).contains(.refine(.files)))
        XCTAssertFalse(rows(.notes).contains(.refine(.notes)))
        XCTAssertTrue(
            SpotlightModel.rows(scope: .files, query: "match", terminalTotal: nil, names: [], contents: [], notes: [], cut: [.files]).isEmpty,
            "nothing found is never 'more'")
    }

    /// The chip says "50+" when the search was cut, the count alone otherwise.
    func testTheChipSaysPlusWhenCut() {
        XCTAssertEqual(SpotlightModel.countLabel(50, cut: true), "50+")
        XCTAssertEqual(SpotlightModel.countLabel(50, cut: false), "50")
        XCTAssertNil(SpotlightModel.countLabel(nil, cut: true))
    }

    func testRankSaysWhenMoreNamesMatched() {
        let files = (1...20).map { "src/match\($0).swift" }
        let ranked = CheckoutSearch.ranked(files, query: "match", limit: 12)
        XCTAssertEqual(ranked.items.count, 12)
        XCTAssertTrue(ranked.cut)
        XCTAssertFalse(CheckoutSearch.ranked(files, query: "match", limit: 20).cut)
        XCTAssertEqual(CheckoutSearch.rank(files, query: "match"), ranked.items)
        XCTAssertEqual(CheckoutSearch.ranked(files, query: "", limit: 12), .nothing)
    }

    /// git is asked for a line more a file than is kept: that file says the
    /// list is cut, as does the overall limit or git's output stopped.
    func testGrepsLinesAreCollectedAndCut() {
        func lines(_ path: String, _ count: Int) -> [ContentMatch] { (1...count).map { ContentMatch(path: path, line: $0, text: "match") } }
        let fits = CheckoutSearch.collect(lines("a", 3) + lines("b", 2), perFile: 3, limit: 50, stopped: false)
        XCTAssertEqual(fits.items.count, 5)
        XCTAssertFalse(fits.cut)
        let longFile = CheckoutSearch.collect(lines("a", 4) + lines("b", 1), perFile: 3, limit: 50, stopped: false)
        XCTAssertEqual(longFile.items.map(\.path), ["a", "a", "a", "b"], "the fourth line of a is git's extra one")
        XCTAssertTrue(longFile.cut)
        let many = CheckoutSearch.collect((1...60).flatMap { lines("f\($0)", 1) }, perFile: 3, limit: 50, stopped: false)
        XCTAssertEqual(many.items.count, 50)
        XCTAssertTrue(many.cut)
        let exactly = CheckoutSearch.collect((1...50).flatMap { lines("f\($0)", 1) }, perFile: 3, limit: 50, stopped: false)
        XCTAssertFalse(exactly.cut, "fifty of fifty")
        XCTAssertTrue(CheckoutSearch.collect(lines("a", 1), perFile: 3, limit: 50, stopped: true).cut, "git's output stopped")
    }

    /// The Files tab reads the checkout wider than All, as Notes reads its vault.
    func testTheFilesTabReadsWider() {
        let all = CheckoutSearch.Limits.all
        let wide = CheckoutSearch.Limits.wide
        XCTAssertEqual(all, CheckoutSearch.Limits(names: 12, perFile: 3, lines: 50, output: CheckoutSearch.grepOutputLimit))
        XCTAssertGreaterThan(wide.names, all.names)
        XCTAssertGreaterThan(wide.perFile, all.perFile)
        XCTAssertGreaterThan(wide.lines, all.lines)
        XCTAssertGreaterThan(wide.output, all.output)
    }

    // MARK: Why nothing shows (EDIT-U6)

    private func status(
        _ scope: SpotlightModel.Scope, rows: [SpotlightModel.Row] = [], searching: Bool = false, unavailable: Bool = false,
        failure: String? = nil, query: String = "match"
    ) -> String? {
        SpotlightModel.status(scope: scope, query: query, rows: rows, searching: searching, unavailable: unavailable, failure: failure)
    }

    /// Files and Notes with nothing under the chips say one line of why:
    /// still searching, nothing matched, or nothing to search in.
    func testFilesAndNotesSayWhyTheyShowNothing() {
        XCTAssertEqual(status(.files, searching: true), "Searching…")
        XCTAssertEqual(status(.files), "No files or lines match")
        XCTAssertEqual(status(.files, unavailable: true), "Not a git checkout")
        XCTAssertEqual(status(.files, searching: true, unavailable: true), "Not a git checkout", "no checkout is never 'searching'")
        XCTAssertEqual(status(.files, failure: SpotlightModel.listingFailed), "Couldn't list the files (git failed)", "git failed in a checkout")
        XCTAssertEqual(status(.files, failure: SpotlightModel.searchFailed), "Couldn't search the files (git failed)", "not 'no match'")
        XCTAssertEqual(status(.files, searching: true, failure: SpotlightModel.searchFailed), "Searching…")
        XCTAssertNil(status(.files, rows: [.file("a.swift")], failure: SpotlightModel.searchFailed), "names found still show")
        XCTAssertEqual(status(.notes, searching: true), "Searching…")
        XCTAssertEqual(status(.notes), "No notes or lines match")
        XCTAssertEqual(status(.notes, unavailable: true), "No notes to search")
    }

    /// NOTE-G7: Notes says what it couldn't look in — notes only in iCloud —
    /// with lines found or none, once the search is done.
    func testNotesSaysWhatICloudHasntDownloaded() {
        func notes(rows: [SpotlightModel.Row] = [], searching: Bool = false) -> String? {
            SpotlightModel.status(scope: .notes, query: "match", rows: rows, searching: searching, unavailable: false, notDownloaded: 3)
        }
        let skipped = "3 notes in iCloud aren't downloaded on this Mac, so they weren't searched"
        XCTAssertEqual(notes(), "No notes or lines match — " + skipped)
        XCTAssertEqual(notes(rows: [.refine(.notes)]), skipped)
        XCTAssertEqual(notes(searching: true), "Searching…")
        XCTAssertNil(
            SpotlightModel.status(scope: .files, query: "match", rows: [.file("a.swift")], searching: false, unavailable: false, notDownloaded: 3))
    }

    func testTheLineIsOnlyForAnEmptyFilesOrNotesTabWithAQuery() {
        XCTAssertNil(status(.files, rows: [.file("a.swift")]), "rows say it themselves")
        XCTAssertNil(status(.notes, rows: [.refine(.notes)]))
        XCTAssertNil(status(.files, query: ""), "no query, no chips")
        XCTAssertNil(status(.all))
        XCTAssertNil(status(.terminal))
        XCTAssertNil(status(.tabs))
    }

    // MARK: EDIT-G12 — ⌥↩ and ⌘↩ on a file's or a line's row

    func testOnlyFileAndLineRowsHaveAFileTarget() {
        XCTAssertEqual(SpotlightModel.fileTarget(of: .file("src/a.swift")), .init(path: "src/a.swift"))
        XCTAssertEqual(
            SpotlightModel.fileTarget(of: .content(ContentMatch(path: "src/a.swift", line: 12, text: "x"))), .init(path: "src/a.swift", line: 12))
        XCTAssertNil(SpotlightModel.fileTarget(of: .terminal(total: 3)))
        XCTAssertNil(SpotlightModel.fileTarget(of: .note(ContentMatch(path: "Note.md", line: 1, text: "x"))))
        XCTAssertNil(SpotlightModel.fileTarget(of: .more(.files, count: 9, cut: false)))
        XCTAssertNil(SpotlightModel.fileTarget(of: .refine(.files)))
    }

    func testTheInsertionIsThePathWithItsLineQuotedAsInsertPathQuotes() {
        XCTAssertEqual(SpotlightModel.insertion(relativePath: "src/a.swift", line: nil), "src/a.swift ")
        XCTAssertEqual(SpotlightModel.insertion(relativePath: "src/a.swift", line: 12), "src/a.swift:12 ")
        XCTAssertEqual(SpotlightModel.insertion(relativePath: "my dir/a b.swift", line: 3), "'my dir/a b.swift:3' ")
        XCTAssertEqual(SpotlightModel.insertion(relativePath: "it's.txt", line: nil), "'it'\\''s.txt' ")
    }

    func testCommandReturnIsCommandAloneOnReturnOrEnter() {
        XCTAssertTrue(PaletteTextField.isCommandReturn(keyCode: 36, modifiers: .command))
        XCTAssertTrue(PaletteTextField.isCommandReturn(keyCode: 76, modifiers: [.command, .numericPad]))
        XCTAssertFalse(PaletteTextField.isCommandReturn(keyCode: 36, modifiers: []))
        XCTAssertFalse(PaletteTextField.isCommandReturn(keyCode: 36, modifiers: [.command, .shift]))
        XCTAssertFalse(PaletteTextField.isCommandReturn(keyCode: 36, modifiers: .option))
        XCTAssertFalse(PaletteTextField.isCommandReturn(keyCode: 0, modifiers: .command))
    }
}
