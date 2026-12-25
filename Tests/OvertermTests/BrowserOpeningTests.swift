import XCTest

@testable import Overterm

/// Where a page opens when nothing said where (`BrowserOpening`).
final class BrowserOpeningTests: XCTestCase {
    func testTheSettingDecidesForEverySource() {
        for source in BrowserOpening.Source.allCases {
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .page), .full, "\(source)")
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .column), .beside, "\(source)")
        }
    }

    func testOptionOpensTheOtherSize() {
        for source in BrowserOpening.Source.allCases {
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .page, other: true), .beside, "\(source)")
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .column, other: true), .full, "\(source)")
        }
        XCTAssertEqual(BrowserOpening.Size.full.other, .beside)
        XCTAssertEqual(BrowserOpening.Size.beside.other, .full)
    }

    func testTheFullSizeOpenTakesThePanelsAndPalettesPages() {
        for source in [BrowserOpening.Source.panel, .palette, .newPageView] {
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .column, fullOpen: true), .full, "\(source): never the column too")
            XCTAssertEqual(BrowserOpening.size(for: source, opensIn: .column, fullOpen: true, other: true), .beside, "⌥ still asks for the other")
        }
        XCTAssertEqual(BrowserOpening.size(for: .terminalLink, opensIn: .column, fullOpen: true), .beside, "a terminal's link keeps its rule")
        XCTAssertEqual(BrowserOpening.size(for: .globe, opensIn: .column, fullOpen: true), .beside)
    }

    func testATerminalsLinkFollowsTheBrowserUnlessItWasSet() {
        XCTAssertEqual(BrowserOpening.size(for: .terminalLink, opensIn: .page, linksOpenIn: .same), .full)
        XCTAssertEqual(BrowserOpening.size(for: .terminalLink, opensIn: .column, linksOpenIn: .same), .beside)
        XCTAssertEqual(BrowserOpening.size(for: .terminalLink, opensIn: .page, linksOpenIn: .beside), .beside, "set beside before: kept")
        XCTAssertEqual(BrowserOpening.size(for: .terminalLink, opensIn: .column, linksOpenIn: .full), .full, "set full before: kept")
        XCTAssertEqual(BrowserOpening.size(for: .panel, opensIn: .page, linksOpenIn: .beside), .full, "only links read it")
    }

    func testTheLinksSettingMigrates() {
        XCTAssertEqual(BrowserOpening.LinksOpenIn(setting: nil), .same, "never set: the browser's own")
        XCTAssertEqual(BrowserOpening.LinksOpenIn(setting: "beside"), .beside, "an explicit choice of before stays")
        XCTAssertEqual(BrowserOpening.LinksOpenIn(setting: "full"), .full)
        XCTAssertEqual(BrowserOpening.LinksOpenIn(setting: "garbage"), .same)
        let spec = SettingsSchema.byKey["browser.linksOpenIn"]
        XCTAssertEqual(spec?.defaultValue, .string("same"))
        if case .choice(let choices) = spec?.kind {
            XCTAssertEqual(Set(choices.map(\.value)), ["same", "beside", "full"], "both values of before still valid")
        } else {
            XCTFail("a choice")
        }
    }

    @MainActor
    func testTheOpensInSettingDefaultsToFullSizeAndKeepsItsValues() {
        let spec = SettingsSchema.byKey["browser.opensIn"]
        XCTAssertEqual(spec?.defaultValue, .string("page"))
        if case .choice(let choices) = spec?.kind {
            XCTAssertEqual(choices.map(\.value), ["page", "column"], "the values people's settings.json already holds")
            XCTAssertEqual(choices.first?.label, "Full size (a tab of its own)")
        } else {
            XCTFail("a choice")
        }
        XCTAssertEqual(Settings.shared.browserOpenSize(for: .panel, fullOpen: false), .full)
    }

    /// ⋯ ▸ Browser Opens: the setting follows the pick, and the browser
    /// showing moves to it — every size showing × every size picked.
    func testBrowserOpensMovesTheBrowserShowing() {
        typealias Choice = BrowserOpening.Choice
        // Full size showing.
        XCTAssertEqual(BrowserOpening.choose(.full, showing: .full, fullOpen: true), Choice(opensIn: .page, move: nil, closeFull: false))
        XCTAssertEqual(BrowserOpening.choose(.beside, showing: .full, fullOpen: true), Choice(opensIn: .column, move: .beside, closeFull: false))
        // Beside showing.
        XCTAssertEqual(BrowserOpening.choose(.full, showing: .beside, fullOpen: false), Choice(opensIn: .page, move: .full, closeFull: false))
        XCTAssertEqual(BrowserOpening.choose(.beside, showing: .beside, fullOpen: false), Choice(opensIn: .column, move: nil, closeFull: false))
        // None showing: only the setting.
        XCTAssertEqual(BrowserOpening.choose(.full, showing: nil, fullOpen: false), Choice(opensIn: .page, move: nil, closeFull: false))
        XCTAssertEqual(BrowserOpening.choose(.beside, showing: nil, fullOpen: false), Choice(opensIn: .column, move: nil, closeFull: false))
        // The full size's chip in the strip, not on screen: Beside puts it away, or pages would still open full size.
        XCTAssertEqual(BrowserOpening.choose(.beside, showing: nil, fullOpen: true), Choice(opensIn: .column, move: nil, closeFull: true))
        XCTAssertEqual(BrowserOpening.choose(.beside, showing: .beside, fullOpen: true), Choice(opensIn: .column, move: nil, closeFull: true))
        XCTAssertEqual(BrowserOpening.choose(.full, showing: nil, fullOpen: true), Choice(opensIn: .page, move: nil, closeFull: false))
        // …and what the setting then says for a page from the panel.
        let after = BrowserOpening.choose(.beside, showing: nil, fullOpen: true)
        XCTAssertEqual(BrowserOpening.size(for: .panel, opensIn: after.opensIn, fullOpen: !after.closeFull), .beside)
        for size in BrowserOpening.Size.allCases { XCTAssertEqual(BrowserOpening.Size(size.opensIn), size) }
        XCTAssertEqual(BrowserOpening.Size.allCases.map(\.choiceTitle), ["Full Size", "Beside the Terminal"])
    }
}
