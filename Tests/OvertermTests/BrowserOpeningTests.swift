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
}
