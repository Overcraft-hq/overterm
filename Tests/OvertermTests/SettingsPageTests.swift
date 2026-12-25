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

    /// Another section shown: the view loads its file on its next update —
    /// but never over what was typed after the section changed.
    func testASectionShownLaterKeepsWhatWasTypedSince() {
        let page = SettingsPageModel()
        page.show(.general)
        page.mode = .json
        page.follow(saved: "{}")
        page.draft = "{ \"a\": 1 }"
        page.sectionShown(saved: "{}")
        XCTAssertTrue(page.draftEdited, "typed after the change: kept")
        XCTAssertEqual(page.draft, "{ \"a\": 1 }")
        page.show(.agents)
        page.mode = .json
        page.sectionShown(saved: "{ \"b\": 2 }")
        XCTAssertEqual(page.draft, "{ \"b\": 2 }", "nothing typed: the new section's file")
        XCTAssertFalse(page.draftEdited)
        // Back to the controls (a section picked, Discard): the JSON view
        // going away sees the change last, and loads nothing.
        page.show(.general)
        page.sectionShown(saved: "{}")
        XCTAssertNil(page.draft, "the controls show: no draft")
    }

    /// The window's close and the quit name an edited draft among the
    /// unsaved changes they ask about.
    func testAnEditedDraftIsNamedForTheWindowsCloseAndTheQuit() {
        let page = SettingsPageModel()
        XCTAssertNil(page.unsavedDraftName)
        page.show(.shortcuts)
        page.follow(saved: "[]")
        XCTAssertNil(page.unsavedDraftName, "untouched")
        page.draft = "[ ]"
        XCTAssertEqual(page.unsavedDraftName, "keybindings.json in Settings")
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

    /// Save answered in a question asked over the file as it was: a file
    /// written again while the sheet was up isn't overwritten — the draft
    /// kept, the conflict said, nothing written (asked again where there is
    /// a window). The file unchanged, the answer stands.
    func testASaveAnsweredOverAnOlderFileAsksAgain() throws {
        let dir = scratch()
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.show(.general)
        let asked = settings.fileText
        page.follow(saved: asked)
        let typed = "{\n  \"general.confirmClose\": \"whenRunning\"\n}\n"
        page.draft = typed
        let other = "{\n  \"editor.fontSize\": 15\n}\n"
        try other.write(to: settings.url, atomically: true, encoding: .utf8)
        var done = 0
        page.saveAnswered(asked: asked, settings: settings, keybindings: keys) { done += 1 }
        XCTAssertEqual(settings.fileText, other, "not written over")
        XCTAssertTrue(page.draftConflict)
        XCTAssertEqual(page.draft, typed)
        XCTAssertEqual(done, 0)
        page.saveAnswered(asked: other, settings: settings, keybindings: keys) { done += 1 }
        XCTAssertEqual(settings.fileText, typed)
        XCTAssertEqual(done, 1)
    }

    /// Edit in settings.json from a search's result in another file's
    /// section opens the result's file, not the section's.
    func testEditInJSONOpensTheKeysOwnFile() throws {
        let dir = scratch()
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.show(.shortcuts)
        let spec = try XCTUnwrap(SettingsSchema.all.first { $0.section != .shortcuts })
        page.editInJSON(spec.key, settings: settings, keybindings: keys)
        XCTAssertEqual(page.section, spec.section)
        XCTAssertEqual(page.section.file, "settings.json")
        XCTAssertEqual(page.mode, .json)
        XCTAssertEqual(page.draft, settings.fileText)
    }

    /// A Save whose write fails says so: the draft stays edited, so the
    /// page isn't closed over it and nothing typed is lost.
    func testASaveThatCantWriteKeepsTheDraft() throws {
        let dir = scratch()
        // A folder where the file goes: the write fails.
        let blocked = dir.appendingPathComponent("settings.json")
        try FileManager.default.createDirectory(at: blocked, withIntermediateDirectories: true)
        let settings = Settings(url: blocked, watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.show(.general)
        page.follow(saved: "{\n}\n")
        page.draft = "{\n  \"general.confirmClose\": \"whenRunning\"\n}\n"
        XCTAssertFalse(settings.save(text: page.draft!))
        XCTAssertFalse(page.saveDraft(settings: settings, keybindings: keys))
        XCTAssertTrue(page.draftEdited)
        XCTAssertNotEqual(settings.confirmClose, .whenRunning, "nothing applied")
        XCTAssertFalse(settings.set("general.confirmClose", .string("whenRunning")))
        XCTAssertNotEqual(settings.confirmClose, .whenRunning, "nothing applied")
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

    /// keybindings.json changed while the row asked: Reassign doesn't take
    /// the key from only the commands it named — the row asks again with
    /// those holding it now, and nothing is written.
    func testReassignAsksAgainWhenTheKeysHoldersChanged() throws {
        let split = try XCTUnwrap(KeyCommands.byID["splits.right"])
        let newTab = try XCTUnwrap(KeyCommands.byID["tabs.new"])
        let palette = try XCTUnwrap(KeyCommands.byID["palette.show"])
        let keys = keybindings()
        let page = SettingsPageModel()
        let taken = try XCTUnwrap(keys.key(for: newTab))
        page.record(split, taken, keybindings: keys)
        XCTAssertEqual(page.shortcutClash?.holders, ["tabs.new"])
        // Another holder since, as a reload would bring.
        keys.set(palette, to: taken)
        page.answerClash(.reassign, keybindings: keys)
        XCTAssertEqual(Set(page.shortcutClash?.holders ?? []), ["tabs.new", "palette.show"])
        XCTAssertNotEqual(keys.key(for: split), taken, "nothing written while asked again")
        page.answerClash(.reassign, keybindings: keys)
        XCTAssertNil(page.shortcutClash)
        XCTAssertEqual(keys.key(for: split), taken)
        XCTAssertTrue(keys.holders(of: taken, besides: split).isEmpty)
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
        XCTAssertEqual(
            SettingsSection.shortcuts.matchCount("split"),
            KeyCommands.all.filter { $0.matches("split") }.count + Shortcuts.mouse.filter { $0.matches("split") }.count
                + SettingsSection.pageKeyRows("split").reduce(0) { $0 + $1.rows.count })
        XCTAssertEqual(SettingsSection.about.matchCount("changelog"), 1, "About's page, when only its words match")
        XCTAssertTrue(SettingsSection.about.aboutPageOnly("changelog"), "and the list shows that one line")
        XCTAssertFalse(SettingsSection.about.aboutPageOnly("updates"), "a setting of its own matches: its rows, no extra line")
        XCTAssertEqual(
            SettingsSection.about.matchCount("updates"), SettingsSchema.specs(in: .about).filter { $0.matches("updates") }.count)
        XCTAssertEqual(SettingsSection.notifications.matchCount("zzzz-nothing"), 0)
        for section in SettingsSection.allCases {
            XCTAssertEqual(section.matchCount("theme") > 0, section.matches("theme"), "\(section)")
        }
    }

    /// Keyboard Shortcuts' rows and count from one list, the query trimmed;
    /// a group's header only over rows of its own.
    func testShortcutsRowsAndCountAgreeTrimmed() {
        let rows = SettingsSection.shortcutRows("  split ")
        XCTAssertEqual(rows.commands.map(\.id), SettingsSection.shortcutRows("split").commands.map(\.id))
        XCTAssertFalse(rows.commands.isEmpty)
        XCTAssertEqual(
            SettingsSection.shortcuts.matchCount("  split "),
            rows.commands.count + rows.mouse.count + SettingsSection.pageKeyRows("  split ").reduce(0) { $0 + $1.rows.count })
        let titled = SettingsSection.shortcutRows(" keyboard ")
        XCTAssertEqual(titled.commands.count, KeyCommands.all.count, "its title matches: every command")
        XCTAssertEqual(titled.mouse.count, Shortcuts.mouse.count, "and every gesture")
        XCTAssertTrue(SettingsSection.shortcutRows("zzzz-nothing").mouse.isEmpty)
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

    /// The search's lazy list: every section's header, then its rows as
    /// the search found them, in order — each with an identity of its own,
    /// a setting's its key (what ⌘K's focus scrolls to).
    func testTheSearchListIsTheResultsRowByRow() {
        let index = SettingsSearchIndex.make()
        for query in ["a", "theme", "docker page", "open files zoomed", "changelog", "keyboard", "zzzz-nothing"] {
            let results = index.results(for: query)
            let items = SettingsResultItem.list(results)
            XCTAssertEqual(Set(items.map(\.id)).count, items.count, "\(query): one identity a row")
            let headers = items.compactMap { item -> SettingsSection? in
                if case .header(let section, _) = item { return section }
                return nil
            }
            XCTAssertEqual(headers, results.sections, query)
            XCTAssertEqual(items.contains { if case .empty = $0 { true } else { false } }, results.sections.isEmpty, query)
            let specs = items.compactMap { item -> String? in
                if case .spec(let spec) = item { return spec.key }
                return nil
            }
            let expected = results.sections.filter { $0 != .shortcuts }.flatMap { results.groups(in: $0).flatMap { $0.specs.map(\.key) } }
            XCTAssertEqual(specs, expected, query)
            let commands = items.compactMap { item -> String? in
                if case .command(let command) = item { return command.id }
                return nil
            }
            XCTAssertEqual(commands, results.commandGroups.flatMap { $0.commands.map(\.id) }, query)
            let pageKeys = items.filter { if case .pageKey = $0 { true } else { false } }.count
            XCTAssertEqual(pageKeys, results.pageKeys.reduce(0) { $0 + $1.rows.count }, query)
            XCTAssertEqual(items.contains { if case .aboutPage = $0 { true } else { false } }, results.aboutPageOnly, query)
            for case .spec(let spec) in items { XCTAssertEqual(SettingsResultItem.spec(spec).id, spec.key) }
        }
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

    /// An isolated run's Ghostty config is its own, never the user's.
    func testAnIsolatedRunsGhosttyConfigIsItsOwn() {
        let config = SettingsPageModel().ghosttyConfig.standardizedFileURL.path
        XCTAssertTrue(config.hasPrefix(AppEnvironment.supportDirectory.standardizedFileURL.path), config)
    }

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

    // MARK: SET-U11

    /// Keys complete from the schema inside a key's string.
    func testKeysCompleteFromTheSchema() throws {
        let answer = try XCTUnwrap(SettingsJSONCompletion.complete("  \"appearance.font", keybindings: false))
        XCTAssertEqual(answer.typed, "appearance.font")
        XCTAssertTrue(answer.candidates.contains { $0.label == "appearance.fontSize" && $0.badge == "key" })
        XCTAssertTrue(answer.candidates.allSatisfy { $0.label.lowercased().contains("appearance.font") })
        // After a comma or a brace on the line, too; all of them with nothing typed.
        XCTAssertNotNil(SettingsJSONCompletion.complete("{ \"a\": 1, \"general.", keybindings: false))
        XCTAssertEqual(SettingsJSONCompletion.complete("  \"", keybindings: false)?.candidates.count, min(200, SettingsSchema.all.count))
        // Something only inside the word: found, after those that start with it.
        let inside = try XCTUnwrap(SettingsJSONCompletion.complete("  \"fontSize", keybindings: false))
        XCTAssertTrue(inside.candidates.contains { $0.label == "appearance.fontSize" })
    }

    /// Accepted with the caret inside a key, the word's tail is replaced
    /// too (no `appearance.fontSizeSize`); the quote and colon past it stay.
    func testACompletionReplacesTheWordsRestAfterTheCaret() {
        XCTAssertEqual(SettingsJSONCompletion.rest("Size\": 13,"), "Size")
        XCTAssertEqual(SettingsJSONCompletion.rest("\": 13,"), "")
        XCTAssertEqual(SettingsJSONCompletion.rest("ue,"), "ue")
        XCTAssertEqual(SettingsJSONCompletion.rest(""), "")
    }

    /// A choice's values in its string, a toggle's true and false bare.
    func testValuesCompleteFromTheKeysKind() throws {
        let confirm = try XCTUnwrap(SettingsJSONCompletion.complete("  \"general.confirmClose\": \"wh", keybindings: false))
        XCTAssertEqual(confirm.typed, "wh")
        XCTAssertEqual(confirm.candidates.map(\.label), ["whenRunning"])
        let toggle = try XCTUnwrap(SettingsSchema.all.first { if case .toggle = $0.kind { return $0.defaultValue != nil } else { return false } })
        let bools = try XCTUnwrap(SettingsJSONCompletion.complete("  \"\(toggle.key)\": ", keybindings: false))
        XCTAssertEqual(bools.candidates.map(\.label), ["true", "false"])
        XCTAssertNil(SettingsJSONCompletion.complete("  \"\(toggle.key)\": \"", keybindings: false), "a toggle isn't a string")
        XCTAssertNil(SettingsJSONCompletion.complete("  \"no.such.key\": \"", keybindings: false))
    }

    /// keybindings.json: its two fields, and a command's id in "command".
    func testCommandsCompleteInKeybindings() throws {
        let command = try XCTUnwrap(SettingsJSONCompletion.complete("  { \"key\": \"cmd+y\", \"command\": \"tabs.n", keybindings: true))
        XCTAssertTrue(command.candidates.contains { $0.label == "tabs.new" && $0.detail == "New Tab" })
        XCTAssertEqual(SettingsJSONCompletion.complete("  { \"", keybindings: true)?.candidates.map(\.label), ["key", "command"])
        XCTAssertNil(SettingsJSONCompletion.complete("  { \"key\": \"cmd", keybindings: true), "a key is pressed, not completed")
    }

    /// Nothing offered in a comment, past a value, or for what is typed whole.
    func testNothingIsOfferedOutsideAKeyOrValue() {
        XCTAssertNil(SettingsJSONCompletion.complete("  // \"appearance.", keybindings: false))
        XCTAssertNil(SettingsJSONCompletion.complete("  \"a\": 1 // \"appearance.", keybindings: false))
        XCTAssertNil(SettingsJSONCompletion.complete("  \"general.confirmClose\": \"whenRunning\",", keybindings: false))
        XCTAssertNil(SettingsJSONCompletion.complete("  \"general.confirmClose\": \"whenRunning", keybindings: false))
        XCTAssertNil(SettingsJSONCompletion.complete("  \"has space ", keybindings: false))
    }

    // MARK: SET-U9's "Edit in settings.json"

    func testEditInSettingsJSONFindsTheKeysLine() {
        let text = "{\n  // roots\n  \"terraform.rootsX\": 1,\n  \"terraform.roots\" : {\n    \"infra/prod\": {}\n  }\n}\n"
        let range = SettingsPageModel.keyRange("terraform.roots", in: text)
        XCTAssertEqual(range.map { (text as NSString).substring(with: $0) }, "\"terraform.roots\"", "the key itself, not a longer one")
        XCTAssertNil(SettingsPageModel.keyRange("kubernetes.contexts", in: text), "not set: the view opens at the top")
        XCTAssertNil(SettingsPageModel.keyRange("terraform.roots", in: "{ \"x\": \"terraform.roots\" }"), "a value, not a key")
    }

    /// Opened fresh, the JSON view has no draft yet: "Edit in settings.json"
    /// sets it from the file and reveals the key once the editor shows it.
    func testEditInSettingsJSONRevealsTheKeyWhenTheViewOpensFresh() async throws {
        let dir = scratch()
        let url = dir.appendingPathComponent("settings.json")
        let text = "{\n  \"general.confirmClose\": \"whenRunning\",\n  \"terraform.roots\": {}\n}\n"
        try text.write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let page = SettingsPageModel()
        page.jsonFileURL = { _ in url }
        let editor = EditorViewController(
            theme: ChromeTheme(background: .black, foreground: .white), background: .black, foreground: .white, opener: ExternalOpener(), embedded: true)
        page.makeJSONEditor = { editor }
        page.show(.terraform)
        XCTAssertNil(page.draft)
        page.editInJSON("terraform.roots", settings: settings, keybindings: keys)
        XCTAssertEqual(page.mode, .json)
        XCTAssertEqual(page.draft, text, "the draft from the file, before the view's onAppear")
        XCTAssertEqual(page.pendingJSONKey, "terraform.roots", "waiting for the editor to show the buffer")
        // The JSON view puts the page's buffer in its editor.
        editor.showOnly(page.jsonBuffer)
        let expected = try XCTUnwrap(SettingsPageModel.keyRange("terraform.roots", in: text))
        for _ in 0..<40 where page.pendingJSONKey != nil { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertNil(page.pendingJSONKey)
        XCTAssertEqual(editor.textView.selectedRange(), expected)
    }

    // MARK: SET-U10's sliders

    /// Dragged: written once, on release. Moved with no drag (arrow keys,
    /// VoiceOver): written at once, since no release comes.
    func testASliderSavesOnReleaseOrAtOnceWithoutADrag() {
        var edit = SliderEdit()
        XCTAssertNil(edit.editingChanged(true, saved: 0.5))
        XCTAssertNil(edit.moved(to: 0.6, saved: 0.5))
        XCTAssertNil(edit.moved(to: 0.7, saved: 0.5))
        XCTAssertEqual(edit.held, 0.7)
        XCTAssertEqual(edit.editingChanged(false, saved: 0.5), 0.7)
        XCTAssertNil(edit.held)
        // Dragged back to where it was: nothing written.
        XCTAssertNil(edit.editingChanged(true, saved: 0.7))
        XCTAssertNil(edit.moved(to: 0.7, saved: 0.7))
        XCTAssertNil(edit.editingChanged(false, saved: 0.7))
        // An increment with no drag.
        XCTAssertEqual(edit.moved(to: 0.8, saved: 0.7), 0.8)
        XCTAssertNil(edit.held)
        XCTAssertNil(edit.moved(to: 0.8, saved: 0.8))
    }

    // MARK: SET-G7

    /// Reset Section… is offered where a section is rows of settings; its
    /// question names every setting it takes back, by title and key.
    func testASectionsResetNamesWhatItTakesBack() {
        XCTAssertTrue(SettingsPageModel.offersSectionReset(.general))
        XCTAssertTrue(SettingsPageModel.offersSectionReset(.kubernetes))
        XCTAssertFalse(SettingsPageModel.offersSectionReset(.shortcuts), "its own Reset All")
        XCTAssertFalse(SettingsPageModel.offersSectionReset(.themes), "picked through the gallery")
        XCTAssertFalse(SettingsPageModel.offersSectionReset(.about))
        let one = SettingsPageModel.sectionResetQuestion(section: "General", settings: [("Close asks", "general.confirmClose")])
        XCTAssertEqual(one.title, "Reset General to Its Defaults?")
        XCTAssertTrue(one.detail.hasPrefix("This setting goes back to the default"))
        XCTAssertTrue(one.detail.contains("• Close asks (general.confirmClose)"))
        let two = SettingsPageModel.sectionResetQuestion(section: "Editor", settings: [("A", "editor.a"), ("B", "editor.b")])
        XCTAssertTrue(two.detail.hasPrefix("These 2 settings go back"))
        XCTAssertTrue(two.detail.contains("• A (editor.a)\n• B (editor.b)"))
    }

    /// What it would take back: the section's settings the file sets, in
    /// the section's order — never another section's.
    func testASectionsResetTakesOnlyItsOwnSetSettings() {
        let settings = Settings(url: scratch().appendingPathComponent("settings.json"), watch: false)
        let page = SettingsPageModel()
        XCTAssertTrue(page.resettable(in: .general, settings: settings).isEmpty)
        settings.set("general.confirmClose", .string("whenRunning"))
        settings.set("editor.fontSize", .int(15))
        XCTAssertEqual(page.resettable(in: .general, settings: settings).map(\.key), ["general.confirmClose"])
        XCTAssertEqual(page.resettable(in: .editor, settings: settings).map(\.key), ["editor.fontSize"])
    }

    /// A security setting is never taken back by a section's Reset — its
    /// default can turn an agent's access back on —; the question names it
    /// as left.
    func testASectionsResetLeavesSecuritySettings() {
        let settings = Settings(url: scratch().appendingPathComponent("settings.json"), watch: false)
        let page = SettingsPageModel()
        settings.set("database.agentAccess", .bool(false))
        settings.set("database.enabled", .bool(true))
        XCTAssertFalse(page.resettable(in: .database, settings: settings).map(\.key).contains("database.agentAccess"))
        XCTAssertEqual(page.keptOnReset(in: .database, settings: settings).map(\.key), ["database.agentAccess"])
        let question = SettingsPageModel.sectionResetQuestion(
            section: "Database", settings: [("On", "database.enabled")], kept: [("Agents can read the databases and buckets", "database.agentAccess")])
        XCTAssertTrue(question.detail.contains("Left as they are"), question.detail)
        XCTAssertTrue(question.detail.hasSuffix("• Agents can read the databases and buckets (database.agentAccess)"), question.detail)
        XCTAssertFalse(SettingsPageModel.sectionResetQuestion(section: "General", settings: [("A", "a")]).detail.contains("Left as they are"))
    }
}
