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
}
