import XCTest

@testable import Overterm
@testable import OvertermSettingsPage

/// Settings ▸ Themes' gallery by keyboard and VoiceOver (SET-U7).
final class ThemeGalleryTests: XCTestCase {
    func testARowHoldsAsManyCardsAsTheGridLays() {
        XCTAssertEqual(ThemeGallery.columns(width: 0), 1)
        XCTAssertEqual(ThemeGallery.columns(width: 100), 1)
        XCTAssertEqual(ThemeGallery.columns(width: 208), 1)
        // Two cards and the gap between them.
        XCTAssertEqual(ThemeGallery.columns(width: 208 * 2 + 14), 2)
        XCTAssertEqual(ThemeGallery.columns(width: 208 * 2 + 13), 1)
        XCTAssertEqual(ThemeGallery.columns(width: 1176), 5)
    }

    func testArrowsMoveAlongTheGridAndStopAtItsEdges() {
        // Ten cards, four a row: 0 1 2 3 / 4 5 6 7 / 8 9.
        func go(_ index: Int?, _ move: ThemeGallery.Move) -> Int? { ThemeGallery.target(from: index, move, columns: 4, count: 10) }
        XCTAssertEqual(go(nil, .down), 0, "no card yet: the first")
        XCTAssertEqual(go(1, .right), 2)
        XCTAssertEqual(go(1, .left), 0)
        XCTAssertNil(go(0, .left), "the row's first stays")
        XCTAssertNil(go(3, .right), "the row's last stays")
        XCTAssertEqual(go(1, .down), 5)
        XCTAssertEqual(go(5, .up), 1)
        XCTAssertNil(go(1, .up), "the top row stays")
        XCTAssertNil(go(6, .down), "nothing under it")
        XCTAssertEqual(go(5, .down), 9)
        XCTAssertNil(go(9, .right), "the last card stays")
        XCTAssertNil(ThemeGallery.target(from: nil, .down, columns: 4, count: 0))
    }

    func testACardIsSaidByNameKindAndWhetherItIsPicked() {
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Dracula", isDark: true, isSelected: true, isYours: false), "Dracula, dark, selected")
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Claude Light", isDark: false, isSelected: false, isYours: false), "Claude Light, light")
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Mine", isDark: true, isSelected: false, isYours: true), "Mine, dark, yours")
    }
}
