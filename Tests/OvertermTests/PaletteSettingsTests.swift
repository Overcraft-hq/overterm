import XCTest

@testable import Overterm

/// ⌘K's Setting and Theme rows (SET-N1): found by title and key, a plain
/// toggle turned in place, a security one only opened.
@MainActor
final class PaletteSettingsTests: XCTestCase {
    private var directory: URL!

    override func setUp() {
        super.setUp()
        directory = FileManager.default.temporaryDirectory.appendingPathComponent("palette-settings-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: directory)
        super.tearDown()
    }

    private func settings(_ text: String = "{\n}\n") -> Settings {
        let url = directory.appendingPathComponent("settings.json")
        try? text.write(to: url, atomically: true, encoding: .utf8)
        return Settings(url: url, watch: false)
    }

    /// "vim" and "font size" find their settings; a key finds its row too.
    func testSettingsAreFoundByTitleAndKey() {
        let palette = PaletteModel()
        palette.reset(with: PaletteSettings.items(settings: settings()) { _ in })
        palette.query = "vim"
        XCTAssertEqual(palette.results.first?.id, "setting.editor.vimMode", "\(palette.results.prefix(3).map(\.id))")
        palette.query = "font size"
        XCTAssertTrue(palette.results.prefix(3).contains { $0.id == "setting.editor.fontSize" }, "\(palette.results.prefix(3).map(\.id))")
        palette.query = "font-size"
        XCTAssertTrue(palette.results.contains { $0.id == "setting.appearance.fontSize" }, "Ghostty's option name: \(palette.results.prefix(5).map(\.id))")
        palette.query = "relativeLineNumbers"
        XCTAssertEqual(palette.results.first?.id, "setting.editor.relativeLineNumbers")
        XCTAssertGreaterThan(palette.count(of: .setting), 0)
    }

    /// Return turns a plain toggle; the file says so, edited in place.
    func testAPlainToggleTurnsInPlace() throws {
        let store = settings("{\n  // mine\n  \"editor.tabSize\": 2\n}\n")
        var opened: [String] = []
        let items = PaletteSettings.items(settings: store) { opened.append($0.key) }
        let vim = try XCTUnwrap(items.first { $0.id == "setting.editor.vimMode" })
        XCTAssertEqual(vim.verb, "turn it on")
        XCTAssertEqual(vim.alternate, "open it in Settings")
        vim.perform(true, [:])
        XCTAssertTrue(store.bool("editor.vimMode"))
        XCTAssertTrue(store.fileText.contains("// mine") && store.fileText.contains("\"editor.vimMode\": true"), store.fileText)
        XCTAssertEqual(opened, [], "turned, not opened")
        vim.perform(false, [:])
        XCTAssertEqual(opened, ["editor.vimMode"], "⌥Return opens its row")
        XCTAssertTrue(store.bool("editor.vimMode"), "and changes nothing")
        XCTAssertTrue(PaletteSettings.toggle("editor.vimMode", settings: store))
        XCTAssertFalse(store.bool("editor.vimMode"))
    }

    /// A held setting, a listed security one, an agent's, a toggle whose
    /// requirement is off, or one that isn't a toggle: only opened.
    func testSecuritySettingsOnlyOpen() throws {
        let store = settings("{\n  \"browser.enabled\": false\n}\n")
        let held = try XCTUnwrap(SettingsSchema.all.first { $0.heldWhenEditedOutside && { if case .toggle = $0.kind { true } else { false } }($0) })
        for key in [held.key, "terminal.secureKeyboardEntry", "database.confirmDestructive", "docker.agentAccess", "browser.reloadOnSave", "editor.fontSize"] {
            let spec = try XCTUnwrap(SettingsSchema.byKey[key], key)
            XCTAssertFalse(PaletteSettings.togglesInPlace(spec, settings: store), key)
            let before = store.fileText
            XCTAssertFalse(PaletteSettings.toggle(key, settings: store), key)
            XCTAssertEqual(store.fileText, before, "\(key): nothing written")
            var opened: [String] = []
            let item = try XCTUnwrap(PaletteSettings.items(settings: store) { opened.append($0.key) }.first { $0.id == "setting.\(key)" })
            XCTAssertNil(item.alternate, key)
            item.perform(true, [:])
            XCTAssertEqual(opened, [key], "\(key): Return opens its row")
            XCTAssertEqual(store.fileText, before, "\(key): nothing written")
        }
        // Every held toggle is refused, whatever its name.
        for spec in SettingsSchema.all where spec.heldWhenEditedOutside {
            XCTAssertTrue(PaletteSettings.isGuarded(spec), spec.key)
        }
    }

    /// A choice lists its values in the palette, the one in use marked and
    /// highlighted; one picked is written, the rest of the file kept.
    func testAChoiceListsItsValuesInPlace() throws {
        let store = settings("{\n  // mine\n  \"appearance.density\": \"compact\"\n}\n")
        let palette = PaletteModel()
        palette.reset(with: PaletteSettings.items(settings: store) { _ in XCTFail("chosen, not opened") })
        palette.query = "density"
        let row = try XCTUnwrap(palette.results.first { $0.id == "setting.appearance.density" })
        XCTAssertTrue(row.subtitle?.hasSuffix("— Compact") == true, "its label, as Settings says it: \(row.subtitle ?? "")")
        XCTAssertEqual(row.verb, "choose its value")
        palette.selectedIndex = palette.results.firstIndex { $0.id == row.id } ?? 0
        palette.choose(row)
        XCTAssertEqual(palette.results.map(\.title), ["Compact", "Regular", "Comfortable"])
        XCTAssertEqual(palette.selected?.title, "Compact")
        XCTAssertEqual(palette.selected?.subtitle, "in use")
        palette.restock([])
        XCTAssertEqual(palette.results.count, 3, "the rows behind it coming again change nothing here")
        XCTAssertTrue(palette.stopChoosing())
        XCTAssertEqual(palette.query, "density")
        XCTAssertEqual(palette.selected?.id, row.id)
        XCTAssertFalse(palette.stopChoosing())

        palette.choose(row)
        palette.query = "comf"
        palette.selected?.perform(true, [:])
        XCTAssertEqual(store.string("appearance.density"), "comfortable")
        XCTAssertTrue(store.fileText.contains("// mine"), store.fileText)
    }

    /// No security choice is listed: held ones, agents', the ones that ask.
    func testSecurityChoicesOnlyOpen() throws {
        let store = settings()
        var seen = 0
        for spec in SettingsSchema.all {
            guard case .choice = spec.kind, PaletteSettings.isGuarded(spec) else { continue }
            seen += 1
            XCTAssertNil(PaletteSettings.choosesInPlace(spec, settings: store), spec.key)
            XCTAssertNil(PaletteSettings.items(settings: store) { _ in }.first { $0.id == "setting.\(spec.key)" }?.choices, spec.key)
        }
        XCTAssertGreaterThanOrEqual(seen, 5)
        for key in ["agents.containerNetwork", "general.confirmClose", "terminal.clipboardRead", "browser.isolation"] {
            XCTAssertTrue(PaletteSettings.isGuarded(try XCTUnwrap(SettingsSchema.byKey[key])), key)
        }
    }

    /// Themes: from what the catalogue holds, the one in use said, Return
    /// applies and ⌥Return opens; they come after a setting of the query.
    func testThemeRows() throws {
        let dark = try XCTUnwrap(TerminalTheme.parse("background = #101010\nforeground = #eeeeee\n", name: "Vimbones Night"))
        let light = try XCTUnwrap(TerminalTheme.parse("background = #fafafa\nforeground = #111111\n", name: "Paper"))
        var applied: [String] = []
        var opened: [String] = []
        let themes = PaletteSettings.themeItems(
            [.init(theme: dark, source: .builtIn), .init(theme: light, source: .user)], current: "Paper", apply: { applied.append($0) },
            open: { opened.append($0) })
        XCTAssertEqual(themes.map(\.title), ["Vimbones Night", "Paper"])
        XCTAssertEqual(themes.map(\.subtitle), ["Theme — Dark", "Theme — Light, Yours, in use"])
        themes[0].perform(true, [:])
        themes[1].perform(false, [:])
        XCTAssertEqual(applied, ["Vimbones Night"])
        XCTAssertEqual(opened, ["Paper"])
        let palette = PaletteModel()
        palette.reset(with: themes + PaletteSettings.items(settings: settings()) { _ in })
        palette.query = "vim"
        XCTAssertEqual(palette.results.first?.id, "setting.editor.vimMode", "\(palette.results.prefix(3).map(\.id))")
        XCTAssertTrue(palette.results.contains { $0.id == "theme.Vimbones Night" })
        XCTAssertEqual(palette.count(of: .theme), 1)
        // Its title holding "vim" outranks an action whose words start with v, i, m.
        palette.reset(with: [PaletteItem(id: "a.col", group: .action, title: "Previous Column", subtitle: nil, symbol: "x") { _, _ in }] + PaletteSettings.items(settings: settings()) { _ in })
        palette.query = "vim"
        XCTAssertEqual(palette.results.first?.id, "setting.editor.vimMode", "\(palette.results.prefix(3).map(\.id))")
    }
}
