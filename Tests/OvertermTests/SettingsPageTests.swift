import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSettingsPage

/// The Settings page's own rules (#86): the JSON view's draft, search,
/// shortcuts' conflicts, the controls' values.
@MainActor
final class SettingsPageTests: XCTestCase {
    private func scratch() -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("settings-page-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    // MARK: SET-U2

    /// The dot and the question follow the draft against the file it began
    /// from, not against the file now: a change under it is SET-U1's.
    func testADraftIsEditedOnlyWhenItDiffersFromItsBase() {
        let page = SettingsPageModel()
        XCTAssertFalse(page.draftEdited, "no JSON view yet")
        page.follow(saved: "{}")
        XCTAssertFalse(page.draftEdited, "untouched")
        page.draft = "{ \"a\": 1 }"
        XCTAssertTrue(page.draftEdited)
        page.draft = "{}"
        XCTAssertFalse(page.draftEdited, "typed back to the file")
        page.draft = "{ \"a\": 1 }"
        page.dropDraft()
        XCTAssertFalse(page.draftEdited)
        XCTAssertNil(page.draft)
        XCTAssertNil(page.draftBase)
    }

    /// Switching section with edits and no window to ask on: nothing is
    /// dropped and the section stays.
    func testASectionSwitchNeverDropsEditsUnasked() {
        let dir = scratch()
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.show(.general)
        page.mode = .json
        page.follow(saved: settings.fileText)
        page.draft = "{ \"general.confirmClose\": \"whenRunning\" }"
        page.select(.agents, settings: settings, keybindings: keys)
        XCTAssertEqual(page.section, .general)
        XCTAssertTrue(page.draftEdited)
        // Untouched, it switches at once.
        page.draft = page.draftBase
        page.select(.agents, settings: settings, keybindings: keys)
        XCTAssertEqual(page.section, .agents)
        XCTAssertEqual(page.mode, .ui)
    }

    /// Save writes the draft to its section's file and settles it; refused
    /// while the file changed under it.
    func testSaveWritesTheSectionsFile() {
        let dir = scratch()
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.show(.general)
        page.follow(saved: settings.fileText)
        let typed = "{\n  \"general.confirmClose\": \"whenRunning\"\n}\n"
        page.draft = typed
        page.draftConflict = true
        XCTAssertFalse(page.saveDraft(settings: settings, keybindings: keys))
        page.draftConflict = false
        XCTAssertTrue(page.saveDraft(settings: settings, keybindings: keys))
        XCTAssertEqual(settings.fileText, typed)
        XCTAssertFalse(page.draftEdited)
        XCTAssertEqual(settings.confirmClose, .whenRunning)
    }

    func testTheQuestionSaysWhatEachAnswerDoes() {
        let plain = SettingsPageModel.draftQuestion(file: "settings.json", conflict: false)
        XCTAssertEqual(plain.message, "Save your changes to settings.json?")
        XCTAssertTrue(plain.detail.contains("Discard drops them"))
        let changed = SettingsPageModel.draftQuestion(file: "keybindings.json", conflict: true)
        XCTAssertTrue(changed.detail.contains("keybindings.json changed since you began typing"))
        XCTAssertEqual(SettingsPageModel.draftAnswer(.alertFirstButtonReturn), .save)
        XCTAssertEqual(SettingsPageModel.draftAnswer(.alertSecondButtonReturn), .cancel)
        XCTAssertEqual(SettingsPageModel.draftAnswer(.alertThirdButtonReturn), .discard)
    }

    // MARK: SET-U8

    private func keybindings() -> Keybindings {
        Keybindings(url: scratch().appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
    }

    /// A taken key is asked about in the row; nothing is written first.
    func testATakenKeyIsAskedBeforeItIsWritten() throws {
        let keys = keybindings()
        let page = SettingsPageModel()
        let split = try XCTUnwrap(KeyCommands.byID["splits.right"])
        let newTab = try XCTUnwrap(KeyCommands.byID["tabs.new"])
        let taken = try XCTUnwrap(keys.key(for: newTab))
        XCTAssertEqual(keys.holders(of: taken, besides: split).map(\.id), ["tabs.new"])
        page.record(split, taken, keybindings: keys)
        XCTAssertEqual(page.shortcutClash?.holders, ["tabs.new"])
        XCTAssertTrue(keys.entries.isEmpty, "nothing written while asked")
        page.answerClash(.cancel, keybindings: keys)
        XCTAssertNil(page.shortcutClash)
        XCTAssertTrue(keys.entries.isEmpty)
        // A free key is written at once.
        let free = try XCTUnwrap(KeyCombo("ctrl+alt+cmd+f9"))
        page.record(split, free, keybindings: keys)
        XCTAssertNil(page.shortcutClash)
        XCTAssertEqual(keys.key(for: split), free)
    }

    /// Reassign: the key moves and the other loses only it; Keep Both:
    /// both on it, said in the row as a conflict.
    func testReassignTakesTheKeyAndKeepBothShares() throws {
        let split = try XCTUnwrap(KeyCommands.byID["splits.right"])
        let newTab = try XCTUnwrap(KeyCommands.byID["tabs.new"])
        let reassigned = keybindings()
        let page = SettingsPageModel()
        let taken = try XCTUnwrap(reassigned.key(for: newTab))
        page.record(split, taken, keybindings: reassigned)
        page.answerClash(.reassign, keybindings: reassigned)
        XCTAssertEqual(reassigned.key(for: split), taken)
        XCTAssertNil(reassigned.key(for: newTab))
        XCTAssertTrue(reassigned.conflicts(for: split).isEmpty)

        // A key someone gave: taken back, the other falls back to its default.
        let given = keybindings()
        let other = try XCTUnwrap(KeyCombo("ctrl+alt+cmd+f8"))
        given.set(newTab, to: other)
        given.reassign(split, to: other, from: [newTab])
        XCTAssertEqual(given.key(for: split), other)
        XCTAssertEqual(given.key(for: newTab), newTab.defaultKey.flatMap(KeyCombo.init))

        let shared = keybindings()
        page.record(split, taken, keybindings: shared)
        page.answerClash(.keepBoth, keybindings: shared)
        XCTAssertEqual(shared.key(for: split), taken)
        XCTAssertEqual(shared.key(for: newTab), taken)
        XCTAssertEqual(shared.conflicts(for: split).map(\.id), ["tabs.new"])
    }

    func testTheClashIsSaidWithItsHolders() {
        XCTAssertEqual(SettingsPageModel.clashText(key: "⌘T", holders: ["New Tab"]), "⌘T is already New Tab")
        XCTAssertEqual(SettingsPageModel.clashText(key: "⌘T", holders: ["A", "B"]), "⌘T is already A and B")
        XCTAssertEqual(SettingsPageModel.clashText(key: "⌘T", holders: ["A", "B", "C"]), "⌘T is already A, B and C")
    }

    // MARK: SET-U5

    /// The list's counts are the rows the search shows in each section.
    func testEachSectionCountsItsMatches() {
        XCTAssertEqual(SettingsSection.general.matchCount(""), 0)
        XCTAssertEqual(SettingsSection.themes.matchCount("theme"), SettingsSchema.specs(in: .themes).count, "its title matches: every row")
        XCTAssertEqual(
            SettingsSection.editor.matchCount("theme"), SettingsSchema.specs(in: .editor).filter { $0.matches("theme") }.count)
        XCTAssertEqual(SettingsSection.shortcuts.matchCount("split"), KeyCommands.all.filter { $0.matches("split") }.count)
        XCTAssertEqual(SettingsSection.about.matchCount("changelog"), 1, "About's page, when only its words match")
        XCTAssertEqual(SettingsSection.notifications.matchCount("zzzz-nothing"), 0)
        for section in SettingsSection.allCases {
            XCTAssertEqual(section.matchCount("theme") > 0, section.matches("theme"), "\(section)")
        }
    }

    func testSearchingShowsEveryMatchingSection() {
        let page = SettingsPageModel()
        XCTAssertFalse(page.searching)
        page.search = "   "
        XCTAssertFalse(page.searching)
        page.search = "theme"
        XCTAssertTrue(page.searching)
        page.reveal(.editor)
        XCTAssertEqual(page.revealed, .editor)
        XCTAssertEqual(page.revealRequest, 1)
        XCTAssertNotEqual(SettingsPageModel.resultsAnchor(.themes), SettingsPageModel.resultsAnchor(.editor))
    }

    // MARK: SET-U10

    func testATypedIntegerIsCheckedAgainstTheRange() {
        XCTAssertEqual(SettingsPageModel.integer(" 14 ", in: 9...28), .success(14))
        XCTAssertEqual(SettingsPageModel.integer("40", in: 9...28), .failure(.init(message: "40 is outside 9–28.")))
        XCTAssertEqual(SettingsPageModel.integer("big", in: 9...28), .failure(.init(message: "“big” isn't a whole number.")))
        XCTAssertEqual(SettingsPageModel.integer("1.5", in: 0...3), .failure(.init(message: "“1.5” isn't a whole number.")))
    }

    func testATypedFontIsOneInstalled() {
        let installed = ["Menlo", "JetBrains Mono", "Helvetica"]
        XCTAssertEqual(SettingsPageModel.fontFamily("jetbrains mono", installed: installed), .success("JetBrains Mono"))
        XCTAssertEqual(SettingsPageModel.fontFamily("Helvetica", installed: installed), .success("Helvetica"), "any family, not only fixed-pitch")
        guard case .failure(let refused) = SettingsPageModel.fontFamily("Comic Code", installed: installed) else { return XCTFail("installed?") }
        XCTAssertTrue(refused.message.contains("“Comic Code”") && refused.message.contains("isn't saved"))
    }

    // MARK: SET-U13

    func testGhosttysConfigIsOpenedHereAndMadeOnlyWhenAsked() {
        let page = SettingsPageModel()
        page.ghosttyConfig = scratch().appendingPathComponent("ghostty/config")
        var opened: [URL] = []
        page.openFile = { opened.append($0) }
        page.openGhosttyConfig()
        XCTAssertTrue(page.ghosttyConfigMissing)
        XCTAssertTrue(opened.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: page.ghosttyConfig.path), "never made unasked")
        page.createGhosttyConfig()
        XCTAssertFalse(page.ghosttyConfigMissing)
        XCTAssertEqual(opened, [page.ghosttyConfig])
        XCTAssertTrue((try? String(contentsOf: page.ghosttyConfig, encoding: .utf8))?.hasPrefix("# Ghostty config") == true)
    }
}
