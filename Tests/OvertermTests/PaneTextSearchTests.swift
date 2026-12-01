import XCTest

@testable import Overterm

final class PaneTextSearchTests: XCTestCase {
    private let api = UUID(), web = UUID()

    private var sources: [PaneTextSearch.Source] {
        [
            .init(tabID: api, paneIndex: 0, tabTitle: "api", paneCount: 2, text: "$ make\nerror: Connection refused\nok\nERROR: connection refused again\n"),
            .init(tabID: api, paneIndex: 1, tabTitle: "api", paneCount: 2, text: "$ ls\nREADME.md\n"),
            .init(tabID: web, paneIndex: 0, tabTitle: "web", paneCount: 1, text: "Connection refused: token=abc\n", hidesText: true),
        ]
    }

    func testEachPaneThatPrintedItIsARowWithItsNewestLine() {
        let found = PaneTextSearch.matches("connection refused", in: sources)
        XCTAssertEqual(found.map(\.tabID), [api, web], "the strip's order; the pane that didn't print it isn't a row")
        XCTAssertEqual(found[0].lines, 2, "case aside")
        XCTAssertEqual(found[0].context, "ERROR: connection refused again", "the newest of them")
        XCTAssertEqual(found[0].title, "api · pane 1 of 2")
        XCTAssertEqual(found[1].title, "web", "a single pane isn't named")
    }

    func testAPaneThatPrintedTerraformsSecretsIsCountedNotShown() {
        let web = PaneTextSearch.matches("refused", in: sources).last
        XCTAssertEqual(web?.lines, 1)
        XCTAssertNil(web?.context)
    }

    func testOneCharacterSearchesNothing() {
        XCTAssertTrue(PaneTextSearch.matches("e", in: sources).isEmpty)
        XCTAssertTrue(PaneTextSearch.matches("  ", in: sources).isEmpty)
    }

    func testALongLineIsCutAroundTheMatch() {
        let line = String(repeating: "a", count: 300) + " needle " + String(repeating: "b", count: 300)
        let context = PaneTextSearch.context(Substring(line), around: "needle")
        XCTAssertTrue(context.contains("needle"))
        XCTAssertTrue(context.hasPrefix("…") && context.hasSuffix("…"))
        XCTAssertLessThanOrEqual(context.count, PaneTextSearch.contextLength + 2)
    }
}
