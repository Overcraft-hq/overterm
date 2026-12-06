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

    // MARK: Back to the theme before (SET-U6)

    func testHistoryRemembersTheThemeBeforeEachSlotsLastPick() {
        var history = ThemeHistory()
        XCTAssertNil(history.previous(in: .dark), "nothing picked this session: no Back")
        history.picked("Dracula", over: "", in: .dark)
        XCTAssertEqual(history.previous(in: .dark), "", "your Ghostty config's theme")
        history.picked("Nord", over: "Dracula", in: .dark)
        XCTAssertEqual(history.previous(in: .dark), "Dracula")
        history.picked("Nord", over: "Nord", in: .dark)
        XCTAssertEqual(history.previous(in: .dark), "Dracula", "the same theme again changes nothing")
        XCTAssertNil(history.previous(in: .light), "a slot each")
        XCTAssertEqual(ThemeHistory.backTitle("Dracula"), "Back to Dracula")
        XCTAssertEqual(ThemeHistory.backTitle(""), "Back to your Ghostty config's theme")
    }

    @MainActor func testBackIsAPickSoASecondBackGoesForward() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("theme-back-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let model = SettingsPageModel()
        model.setTheme("Dracula", in: .dark, settings: settings)
        model.setTheme("Nord", in: .dark, settings: settings)
        XCTAssertEqual(settings.value("appearance.theme")?.string, "Nord")
        model.themeBack(in: .dark, settings: settings)
        XCTAssertEqual(settings.value("appearance.theme")?.string, "Dracula")
        model.themeBack(in: .dark, settings: settings)
        XCTAssertEqual(settings.value("appearance.theme")?.string, "Nord", "and forward again")
        model.setTheme(nil, in: .dark, settings: settings)
        XCTAssertNil(settings.value("appearance.theme")?.string, "the reset is your Ghostty config's")
        model.themeBack(in: .dark, settings: settings)
        XCTAssertEqual(settings.value("appearance.theme")?.string, "Nord", "and Back undoes it")
    }

    /// A pick the settings refuse — settings.json doesn't parse — leaves
    /// Back where it was.
    @MainActor func testARefusedPickKeepsBack() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("theme-refused-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let model = SettingsPageModel()
        model.setTheme("Dracula", in: .dark, settings: settings)
        model.setTheme("Nord", in: .dark, settings: settings)
        try "{ \"appearance.theme\": \"Nord\",,".write(to: settings.url, atomically: true, encoding: .utf8)
        settings.reload()
        model.setTheme("Gruvbox Dark", in: .dark, settings: settings)
        XCTAssertEqual(settings.value("appearance.theme")?.string, "Nord")
        XCTAssertEqual(model.themeHistory.previous(in: .dark), "Dracula")
    }

    /// A theme picked in a row — the search's list of Themes — is a pick
    /// as the gallery's is: Back offered after it.
    @MainActor func testAThemeSetInARowIsRememberedForBack() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("theme-row-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let model = SettingsPageModel()
        model.setSetting("appearance.theme", .string("Dracula"), settings: settings)
        model.setSetting("appearance.theme", .string("Nord"), settings: settings)
        XCTAssertEqual(model.themeHistory.previous(in: .dark), "Dracula")
        model.setSetting("appearance.themeLight", .string("Catppuccin Latte"), settings: settings)
        XCTAssertEqual(model.themeHistory.previous(in: .light), "")
        XCTAssertEqual(settings.value("appearance.themeLight")?.string, "Catppuccin Latte")
        model.setSetting("appearance.theme", nil, settings: settings)
        XCTAssertEqual(model.themeHistory.previous(in: .dark), "Nord", "the row's reset is a pick too")
    }

    func testACardIsSaidByNameKindAndWhetherItIsPicked() {
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Dracula", isDark: true, isSelected: true, isYours: false), "Dracula, dark, selected")
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Claude Light", isDark: false, isSelected: false, isYours: false), "Claude Light, light")
        XCTAssertEqual(ThemeGallery.spokenLabel(name: "Mine", isDark: true, isSelected: false, isYours: true), "Mine, dark, yours")
    }
}
