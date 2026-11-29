import XCTest

@testable import Overterm

/// The welcome sheet's rules (`Welcome`): every optional panel offered,
/// each with its line; the three looks read back from the settings.
@MainActor
final class WelcomeTests: XCTestCase {
    func testEveryPanelWithASwitchIsOfferedOnce() {
        let switched = SidebarPanel.allCases.filter { $0.toggleKey != nil }
        XCTAssertEqual(Set(Welcome.panels), Set(switched))
        XCTAssertEqual(Welcome.panels.count, switched.count, "none twice")
        XCTAssertEqual(Array(Welcome.panels.prefix(3)), FreshInstall.toolPanels, "the tools a fresh install looks for first")
        for panel in Welcome.panels {
            XCTAssertNotEqual(Welcome.line(of: panel), panel.title, "\(panel) has a line of its own")
        }
    }

    func testTheLookInForceIsReadBack() {
        let dark = FreshInstall.darkTheme
        let light = FreshInstall.lightTheme
        XCTAssertEqual(Welcome.ThemeChoice.current(dark: dark, light: light, follows: true), .system)
        XCTAssertEqual(Welcome.ThemeChoice.current(dark: dark, light: "", follows: false), .dark)
        XCTAssertEqual(Welcome.ThemeChoice.current(dark: light, light: dark, follows: false), .light)
        XCTAssertNil(Welcome.ThemeChoice.current(dark: "Dracula", light: "", follows: false))
        XCTAssertNil(Welcome.ThemeChoice.current(dark: dark, light: "GitHub Light", follows: true))
        XCTAssertNil(Welcome.ThemeChoice.current(dark: "", light: "", follows: false), "none set")
    }

    /// Each choice, written, reads back as itself.
    func testEachChoiceReadsBackAsItself() {
        for choice in Welcome.ThemeChoice.allCases {
            var values: [String: SettingValue] = [:]
            for (key, value) in choice.settings { values[key] = value }
            let follows: Bool
            if case .bool(let on)? = values["appearance.followSystemAppearance"] { follows = on } else { follows = false }
            var dark = ""
            if case .string(let name)? = values["appearance.theme"] { dark = name }
            var light = ""
            if case .string(let name)? = values["appearance.themeLight"] { light = name }
            XCTAssertEqual(Welcome.ThemeChoice.current(dark: dark, light: light, follows: follows), choice)
        }
    }

    func testTheNoteSaysWhatIsInForceOtherwise() {
        func theme(_ dark: String, _ light: String = "", follows: Bool = false, ghostty: Bool = false) -> StartText.Theme {
            StartText.Theme(dark: dark, light: light, follows: follows, ghosttyConfig: ghostty)
        }
        XCTAssertNil(Welcome.themeNote(theme(FreshInstall.darkTheme)), "one of the three")
        XCTAssertNil(Welcome.themeNote(theme("")), "nothing set, no Ghostty theme")
        XCTAssertEqual(Welcome.themeNote(theme("", ghostty: true)), "Your Ghostty config sets the theme now; one picked here is used instead.")
        XCTAssertEqual(Welcome.themeNote(theme("Dracula")), "Now: Dracula.")
        XCTAssertEqual(Welcome.themeNote(theme("Dracula", "GitHub Light", follows: true)), "Now: Dracula / GitHub Light.")
    }
}
