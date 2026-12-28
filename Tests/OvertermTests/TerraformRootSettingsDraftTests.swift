import XCTest

@testable import Overterm
@testable import OvertermTerraform

/// A root's settings form (SET-U9): `terraform.roots` written in place,
/// what it doesn't hold kept, a production root made less strict only
/// with its name typed.
final class TerraformRootSettingsDraftTests: XCTestCase {
    private func card(_ path: String = "envs/prod", name: String? = nil, _ rootClass: TerraformClass = .production, reason: String = "path envs/prod")
        -> TerraformRootCard
    {
        TerraformRootCard(
            path: path, name: name ?? (path.isEmpty ? "." : path), folder: URL(fileURLWithPath: "/tmp/checkout/\(path)"), kind: .root,
            facts: TerraformRootFacts(), backendSummary: "local", identity: nil, verdict: .init(rootClass: rootClass, reason: reason))
    }

    func testTheFormOpensOnTheEntryAsTheFileHasIt() {
        let roots = SettingValue.entries(["envs/prod": ["displayName": .string("Prod"), "writable": .bool(false), "owner": .string("ops")]])
        let draft = TerraformRootSettingsDraft(card: card(), roots: roots)
        XCTAssertEqual(draft.key, "envs/prod")
        XCTAssertEqual(draft.displayName, "Prod")
        XCTAssertEqual(draft.writable, false)
        XCTAssertNil(draft.rootClass)
        XCTAssertTrue(draft.isProduction)
        // The top folder's key is ".", unless the file names it "".
        XCTAssertEqual(TerraformRootSettingsDraft.key(for: "", in: nil), ".")
        XCTAssertEqual(TerraformRootSettingsDraft.key(for: "", in: .entries(["": [:]])), "")
        XCTAssertEqual(TerraformRootSettingsDraft.key(for: "envs/dev", in: .entries(["./envs/dev": [:]])), "./envs/dev", "the entry the file has, not a second one")
    }

    /// The top root saved under "." by its form is read there by every
    /// reader — plan only blocks applies, its name shows — and an entry
    /// the file keeps under "" names it; plan only under either holds.
    func testTheTopRootsEntryIsReadUnderDotToo() throws {
        var draft = TerraformRootSettingsDraft(card: card("", .remote), roots: nil)
        draft.writable = false
        draft.displayName = "Top"
        let written = try draft.applied(roots: nil).get()
        XCTAssertNotNil(written.entries?["."])
        let roots = TerraformRootSettings.all(from: written)
        XCTAssertEqual(TerraformRootSettings.entry(for: "", in: roots)?.writable, false)
        XCTAssertEqual(TerraformRootSettings.entry(for: "", in: roots)?.displayName, "Top")
        let both = TerraformRootSettings.all(from: .entries([".": ["writable": .bool(false)], "": ["writable": .bool(true)]]))
        XCTAssertEqual(TerraformRootSettings.entry(for: "", in: both)?.writable, false, "two entries for one root: the stronger guard holds")
        let named = TerraformRootSettings.all(from: .entries([".": ["displayName": .string("Dot")], "": ["displayName": .string("Top")]]))
        XCTAssertEqual(TerraformRootSettings.entry(for: "", in: named)?.displayName, "Top", "an entry under \"\" first")
        XCTAssertNil(TerraformRootSettings.entry(for: "envs/dev", in: roots), "only the top falls back to \".\"")
    }

    func testSavingChangesOnlyWhatTheFormChanged() throws {
        let roots = SettingValue.entries([
            "envs/dev": ["class": .string("remote"), "future": .string("kept")],
            "envs/other": ["displayName": .string("Other")],
        ])
        var draft = TerraformRootSettingsDraft(card: card("envs/dev", .remote, reason: "set by hand in terraform.roots"), roots: roots)
        draft.displayName = "  Dev  "
        let written = try draft.applied(roots: roots).get().entries
        XCTAssertEqual(written?["envs/dev"]?["displayName"], .string("Dev"))
        XCTAssertEqual(written?["envs/dev"]?["class"], .string("remote"))
        XCTAssertEqual(written?["envs/dev"]?["future"], .string("kept"), "a field this build doesn't know is kept")
        XCTAssertEqual(written?["envs/other"]?["displayName"], .string("Other"), "another root's entry is kept")
        // Everything taken off: the entry goes.
        var cleared = TerraformRootSettingsDraft(card: card("envs/other", .local), roots: roots)
        cleared.displayName = ""
        XCTAssertNil(try cleared.applied(roots: roots).get().entries?["envs/other"])
    }

    func testAProductionRootMadeLessStrictNeedsItsNameTyped() throws {
        let roots = SettingValue.entries(["envs/prod": ["class": .string("production"), "writable": .bool(false)]])
        var draft = TerraformRootSettingsDraft(card: card(reason: "set by hand in terraform.roots"), roots: roots)
        XCTAssertFalse(draft.lessStrict(entry: roots.entries?["envs/prod"]), "nothing changed yet")
        draft.rootClass = .remote
        XCTAssertTrue(draft.lessStrict(entry: roots.entries?["envs/prod"]))
        XCTAssertTrue(draft.lessStrictSaid.contains("Type envs/prod to confirm"), draft.lessStrictSaid)
        guard case .failure = draft.applied(roots: roots) else { return XCTFail("written without the name") }
        draft.typedName = "envs/prod"
        XCTAssertEqual(try draft.applied(roots: roots).get().entries?["envs/prod"]?["class"], .string("remote"))

        // Plan only made writable is less strict too; the other way isn't.
        var writable = TerraformRootSettingsDraft(card: card(reason: "set by hand in terraform.roots"), roots: roots)
        writable.writable = nil
        XCTAssertTrue(writable.lessStrict(entry: roots.entries?["envs/prod"]))
        var stricter = TerraformRootSettingsDraft(card: card(), roots: .entries([:]))
        stricter.writable = false
        stricter.rootClass = .production
        XCTAssertFalse(stricter.lessStrict(entry: nil))
        XCTAssertNoThrow(try stricter.applied(roots: .entries([:])).get())
    }

    func testARootNotProductionIsNeverAsked() {
        let roots = SettingValue.entries(["envs/dev": ["writable": .bool(false)]])
        var draft = TerraformRootSettingsDraft(card: card("envs/dev", .remote, reason: "backend s3"), roots: roots)
        draft.writable = true
        XCTAssertFalse(draft.lessStrict(entry: roots.entries?["envs/dev"]))
    }

    @MainActor func testThePanelWritesSettingsJSONInPlace() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("tf-root-settings-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("settings.json")
        try "{\n  // mine\n  \"terraform.roots\": { \"envs/prod\": { \"class\": \"production\" } }\n}\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let panel = TerraformPanelModel()
        panel.openRootSettings(card(reason: "set by hand in terraform.roots"), settings: settings)
        panel.rootSettingsDraft?.rootClass = nil
        panel.saveRootSettings(settings: settings)
        XCTAssertEqual(panel.rootSettingsDraft?.confirmingLessStrict, true, "asked first, nothing written")
        XCTAssertEqual(settings.terraformRoots["envs/prod"]?.rootClass, .production)
        panel.rootSettingsDraft?.typedName = "envs/prod"
        panel.saveRootSettings(settings: settings)
        XCTAssertNil(panel.rootSettingsDraft, "closed once written")
        XCTAssertNil(settings.terraformRoots["envs/prod"]?.rootClass)
        let text = try String(contentsOf: url, encoding: .utf8)
        XCTAssertTrue(text.contains("// mine"), text)
    }

    /// A save that can't write settings.json keeps the form open with the
    /// draft and says so; nothing is applied.
    @MainActor func testASaveThatCantWriteKeepsTheForm() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("tf-root-settings-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("settings.json")
        try "{ \"terraform.roots\": { \"envs/dev\": { \"displayName\": \"Dev\" } } }\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let panel = TerraformPanelModel()
        panel.openRootSettings(card("envs/dev", .remote, reason: "backend s3"), settings: settings)
        panel.rootSettingsDraft?.writable = false
        // The folder read-only: the file can't be replaced.
        try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: dir.path)
        defer {
            try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.path)
            try? FileManager.default.removeItem(at: dir)
        }
        panel.saveRootSettings(settings: settings)
        XCTAssertEqual(panel.rootSettingsDraft?.problem, TerraformPanelModel.rootSettingsUnwritten)
        XCTAssertEqual(panel.rootSettingsDraft?.writable, false, "the draft kept")
        XCTAssertEqual(settings.terraformRoots["envs/dev"]?.writable, true, "nothing applied")
    }

    /// A plan-only remote root that becomes production while its form is
    /// open is judged as production: Writable then needs its name typed.
    func testTheFormFollowsTheRootsClass() throws {
        let roots = SettingValue.entries(["envs/dev": ["writable": .bool(false)]])
        var draft = TerraformRootSettingsDraft(card: card("envs/dev", .remote, reason: "backend s3"), roots: roots)
        draft.writable = nil
        XCTAssertFalse(draft.lessStrict(entry: roots.entries?["envs/dev"]))
        draft.follow(card("envs/other", .production))
        XCTAssertEqual(draft.currentClass, .remote, "another root's card changes nothing")
        draft.follow(card("envs/dev", .production, reason: "workspace prod"))
        XCTAssertEqual(draft.currentClass, .production)
        XCTAssertTrue(draft.lessStrict(entry: roots.entries?["envs/dev"]))
        guard case .failure = draft.applied(roots: roots) else { return XCTFail("made writable without the name") }
    }

    /// A display name with spaces around it (" Prod ") is typed without
    /// them; anything else still doesn't match.
    func testTheNameTypedIsMatchedTrimmedOnBothSides() throws {
        let roots = SettingValue.entries(["envs/prod": ["class": .string("production"), "displayName": .string(" Prod ")]])
        var draft = TerraformRootSettingsDraft(card: card(name: " Prod ", reason: "set by hand in terraform.roots"), roots: roots)
        draft.rootClass = .remote
        draft.typedName = "prod"
        XCTAssertFalse(draft.nameTyped)
        guard case .failure = draft.applied(roots: roots) else { return XCTFail("written with the wrong name") }
        draft.typedName = "Prod"
        XCTAssertTrue(draft.nameTyped)
        XCTAssertEqual(try draft.applied(roots: roots).get().entries?["envs/prod"]?["class"], .string("remote"))
    }

    func testAFieldTheFormLeavesIsNeverCountedAsLowered() {
        // The file holds class: production; the form changes only the name, so class isn't written.
        let roots = SettingValue.entries(["envs/prod": ["class": .string("production"), "writable": .bool(false)]])
        var draft = TerraformRootSettingsDraft(card: card(reason: "set by hand in terraform.roots"), roots: roots)
        draft.displayName = "Prod"
        XCTAssertFalse(draft.lessStrict(entry: roots.entries?["envs/prod"]))
        XCTAssertNoThrow(try draft.applied(roots: roots).get())
        // Opened before the file said production, the class left alone: not lowered either.
        var opened = TerraformRootSettingsDraft(card: card("envs/dev", .remote, reason: "backend s3"), roots: .entries([:]))
        opened.displayName = "Dev"
        XCTAssertFalse(opened.lessStrict(entry: ["class": .string("production")]))
    }

    @MainActor func testTheSheetAsksForTheNameWheneverSaveNeedsIt() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("tf-root-settings-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("settings.json")
        try "{ \"terraform.roots\": { \"envs/dev\": { \"writable\": false } } }\n".write(to: url, atomically: true, encoding: .utf8)
        let settings = Settings(url: url, watch: false)
        let panel = TerraformPanelModel()
        panel.openRootSettings(card("envs/dev", .remote, reason: "backend s3"), settings: settings)
        XCTAssertEqual(panel.rootSettingsDraft?.asksForName, false)
        // Meanwhile the file makes it production by hand; the form makes it writable.
        settings.set("terraform.roots", .entries(["envs/dev": ["class": .string("production"), "writable": .bool(false)]]))
        panel.rootSettingsDraft?.writable = nil
        panel.saveRootSettings(settings: settings)
        XCTAssertEqual(panel.rootSettingsDraft?.asksForName, true, "Save needs the name, so the sheet shows its field")
        panel.saveRootSettings(settings: settings)
        XCTAssertEqual(settings.terraformRoots["envs/dev"]?.writable, false, "never loosened without the name")
        XCTAssertEqual(panel.rootSettingsDraft?.asksForName, true)
        panel.rootSettingsDraft?.typedName = "envs/dev"
        panel.saveRootSettings(settings: settings)
        XCTAssertNil(panel.rootSettingsDraft)
        XCTAssertEqual(settings.terraformRoots["envs/dev"]?.writable, true)
        XCTAssertEqual(settings.terraformRoots["envs/dev"]?.rootClass, .production)
    }
}
