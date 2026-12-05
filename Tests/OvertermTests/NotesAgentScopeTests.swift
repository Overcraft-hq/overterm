import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermNotes
@testable import OvertermShell

/// NOTE-G5: the vault's folders agents' notes tools reach — every tool
/// keeps to them, `..` and symlinks never leave them, a note's own
/// `agents: false` withholds it, and a new install starts with Branches.
@MainActor
final class NotesAgentScopeTests: XCTestCase {
    nonisolated(unsafe) private var dir: URL!
    nonisolated(unsafe) private var outside: URL!

    override func setUpWithError() throws {
        let files = FileManager.default
        dir = files.temporaryDirectory.appendingPathComponent("scope-\(UUID().uuidString)", isDirectory: true)
        outside = files.temporaryDirectory.appendingPathComponent("scope-out-\(UUID().uuidString)", isDirectory: true)
        for folder in ["Branches/overterm", "Private", "Work/Deep", "Excalidraw"] {
            try files.createDirectory(at: dir.appendingPathComponent(folder), withIntermediateDirectories: true)
        }
        try files.createDirectory(at: outside, withIntermediateDirectories: true)
        try "# Branch\nShip it. [[Diary]] [[Spec]]".write(to: dir.appendingPathComponent("Branches/overterm/main.md"), atomically: true, encoding: .utf8)
        try "# Diary\nquokka secret thoughts, see [[main]]".write(to: dir.appendingPathComponent("Private/Diary.md"), atomically: true, encoding: .utf8)
        try "# Spec\nquokka spec".write(to: dir.appendingPathComponent("Work/Deep/Spec.md"), atomically: true, encoding: .utf8)
        try "---\nagents: false\n---\n# Salary\nquokka numbers".write(to: dir.appendingPathComponent("Work/Salary.md"), atomically: true, encoding: .utf8)
        try "# Elsewhere\nquokka beyond".write(to: outside.appendingPathComponent("Elsewhere.md"), atomically: true, encoding: .utf8)
        // A link in an open folder to a note in a closed one.
        try files.createSymbolicLink(at: dir.appendingPathComponent("Work/Linked.md"), withDestinationURL: dir.appendingPathComponent("Private/Diary.md"))
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
        try? FileManager.default.removeItem(at: outside)
    }

    private func text(_ result: [String: Any]) -> String {
        ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    // MARK: The rule, pure

    func testEntriesAreMadePlain() {
        let scope = NotesAgentScope([" /Work/ ", "work", "./Branches/.", "", "../Private", "Work/../Private"])
        XCTAssertFalse(scope.isEverything)
        XCTAssertEqual(scope.folders, ["Work", "Branches"])
        XCTAssertTrue(NotesAgentScope(["*"]).isEverything)
        XCTAssertTrue(NotesAgentScope(["Work", "/"]).isEverything)
        XCTAssertTrue(NotesAgentScope([]).isNothing)
    }

    func testWrittenPathsStayInTheirFolders() {
        let scope = NotesAgentScope(["Work"])
        XCTAssertTrue(scope.allows(written: "Work/Plan.md"))
        XCTAssertTrue(scope.allows(written: "work/deep/Spec.md"))
        XCTAssertFalse(scope.allows(written: "Workshop/Plan.md"))
        XCTAssertFalse(scope.allows(written: "Work/../Private/Diary.md"))
        XCTAssertFalse(scope.allows(written: "Private/Diary.md"))
        XCTAssertFalse(scope.allows(written: ""))
        XCTAssertFalse(NotesAgentScope([]).allows(written: "Work/Plan.md"))
        XCTAssertTrue(NotesAgentScope.everything.allows(written: "Anything/at/all.md"))
        XCTAssertFalse(NotesAgentScope.everything.allows(written: "../outside.md"))
    }

    func testSymlinksAreFollowedBeforeAllowing() throws {
        let vault = NotesVault(root: dir)
        let scope = NotesAgentScope(["Work"])
        XCTAssertTrue(scope.allows("Work/Deep/Spec.md", in: vault))
        XCTAssertFalse(scope.allows("Work/Linked.md", in: vault), "a link out of the open folder")
        // A whole open folder that is itself a link elsewhere: it is the folder named.
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent("Shared"), withDestinationURL: outside)
        XCTAssertTrue(NotesAgentScope(["Shared"]).allows("Shared/Elsewhere.md", in: vault))
        // A folder in an open one linked to a closed one.
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent("Work/Back"), withDestinationURL: dir.appendingPathComponent("Private"))
        XCTAssertFalse(scope.allows("Work/Back/Diary.md", in: vault))
        // What isn't there yet (a drawing's new folder) is judged by what is.
        XCTAssertTrue(scope.allows("Work/New/x", in: vault))
        XCTAssertFalse(scope.allows("Work/Back/New/x", in: vault))
    }

    func testAPropertyWithholdsANote() {
        XCTAssertTrue(NotesAgentScope.isWithheld(NoteDocument(properties: ["agents": .bool(false)])))
        XCTAssertTrue(NotesAgentScope.isWithheld(NoteDocument(properties: ["agents": .text("no")])))
        XCTAssertFalse(NotesAgentScope.isWithheld(NoteDocument(properties: ["agents": .bool(true)])))
        XCTAssertFalse(NotesAgentScope.isWithheld(NoteDocument()))
        XCTAssertFalse(NotesAgentScope.isWithheld(nil))
    }

    // MARK: Every tool keeps to it

    func testSearchNamesOnlyOpenNotes() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        let said = text(try await NotesMCP.call("notes_search", ["query": "quokka"], notes: notes, scope: NotesAgentScope(["Work"])))
        XCTAssertTrue(said.contains("Work/Deep/Spec.md"), said)
        XCTAssertFalse(said.contains("Diary") || said.contains("secret"), said)
        XCTAssertFalse(said.contains("Salary") || said.contains("numbers"), "withheld by its own property: \(said)")
        let byName = text(try await NotesMCP.call("notes_search", ["query": "Diary"], notes: notes, scope: NotesAgentScope(["Work"])))
        XCTAssertFalse(byName.contains("Private/Diary.md"), byName)
        // The whole vault: what installs from before keep — but a withheld note still isn't named.
        let all = text(try await NotesMCP.call("notes_search", ["query": "quokka"], notes: notes, scope: .everything))
        XCTAssertTrue(all.contains("Private/Diary.md") && !all.contains("Salary"), all)
        // A withheld note ranked first never takes an open one's place.
        let one = text(try await NotesMCP.call("notes_search", ["query": "Sal", "limit": 1], notes: notes, scope: .everything))
        XCTAssertFalse(one.contains("Salary"), one)
    }

    func testANoteReadWithheldByItsTextIsMissing() async throws {
        // Indexed without its properties (an iCloud placeholder), withheld by what is read.
        let notes = NotesModel(vault: NotesVault(root: dir))
        _ = try await NotesMCP.call("notes_search", ["query": "x"], notes: notes, scope: .everything)
        try "---\nagents: false\n---\n# Spec\nquokka spec".write(to: dir.appendingPathComponent("Work/Deep/Spec.md"), atomically: true, encoding: .utf8)
        do {
            let said = text(try await NotesMCP.call("notes_read", ["note": "Spec"], notes: notes, scope: .everything))
            XCTFail("read a note its own text withholds: \(said)")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("No note"), error.message)
        }
    }

    func testCaseIsComparedExactlyOnACaseSensitiveDisk() {
        let scope = NotesAgentScope(["Work"])
        XCTAssertTrue(scope.allows(written: "work/Plan.md", foldsCase: true))
        XCTAssertFalse(scope.allows(written: "work/Plan.md", foldsCase: false))
        XCTAssertTrue(scope.allows(written: "Work/Plan.md", foldsCase: false))
    }

    func testReadRefusesClosedNotesAsMissingAndHidesTheirLinks() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        let scope = NotesAgentScope(["Branches", "Work"])
        for target in ["Diary", "Private/Diary.md", "Salary", "Work/Linked", "Work/../Private/Diary.md"] {
            do {
                _ = try await NotesMCP.call("notes_read", ["note": target], notes: notes, scope: scope)
                XCTFail("read \(target)")
            } catch let error as BrowserMCP.ToolError {
                XCTAssertTrue(error.message.contains("No note"), error.message)
            }
        }
        let branch = text(try await NotesMCP.call("notes_read", ["note": "main"], notes: notes, scope: scope))
        XCTAssertTrue(branch.contains("Ship it."), branch)
        XCTAssertTrue(branch.contains("Links to: Work/Deep/Spec.md"), branch)
        XCTAssertFalse(branch.contains("Private/Diary.md"), "a closed note named as a link or backlink: \(branch)")
        let nothing = NotesAgentScope([])
        do {
            _ = try await NotesMCP.call("notes_read", ["note": "main"], notes: notes, scope: nothing)
            XCTFail("an empty list reads nothing")
        } catch {}
    }

    func testBranchNoteNeedsItsFolderOpen() async throws {
        let vault = NotesVault(root: dir)
        let path = "Branches/overterm/main.md"
        let index = NotesIndex(
            notes: [path: .init(document: NoteParser.parse("# Branch\nShip it."), modified: Date())], files: [path])
        let said = NotesMCP.branchText(path: path, branch: "main", text: "# Branch", index: index) { _ in false }
        XCTAssertTrue(said.contains("# Branch"))
        XCTAssertTrue(NotesMCP.isOpen(path, index: index, vault: vault, scope: NotesAgentScope(FreshInstall.agentNoteFolders)))
        XCTAssertFalse(NotesMCP.isOpen(path, index: index, vault: vault, scope: NotesAgentScope(["Work"])))
    }

    func testADrawingGoesOnlyIntoAnOpenFolder() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        do {
            _ = try await NotesMCP.draw(
                title: "Map", elements: [["type": "rectangle"]], folder: "Private", notes: notes, scope: NotesAgentScope(["Work"]))
            XCTFail("drew into a closed folder")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("isn't a folder open to agents"), error.message)
        }
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("Private").path), ["Diary.md"])
        // The folder named is the open one's parent: the drawing would land beside it, not in it.
        do {
            _ = try await NotesMCP.draw(title: "Map", elements: [["type": "rectangle"]], folder: "Work", notes: notes, scope: NotesAgentScope(["Work/Deep"]))
            XCTFail("drew beside the open folder")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("isn't a folder open to agents"), error.message)
        }
    }

    // MARK: The setting

    func testTheSettingIsHeldAndANewInstallStartsWithBranches() throws {
        let spec = try XCTUnwrap(SettingsSchema.byKey["notes.agentFolders"])
        XCTAssertTrue(spec.heldWhenEditedOutside)
        XCTAssertEqual(spec.defaultValue, .list(["*"]), "an install from before keeps the whole vault")
        XCTAssertEqual(FreshInstall.agentNoteFolders, ["Branches"])
        XCTAssertTrue(FreshInstall.setsAgentNoteFolders(isSet: false))
        XCTAssertFalse(FreshInstall.setsAgentNoteFolders(isSet: true))

        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("scope-settings-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("settings.json")
        let settings = Settings(url: file, watch: false)
        let suite = "scope-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        XCTAssertEqual(settings.notesAgentFolders, ["*"])
        for launch in [FirstRun.Launch.upgraded(from: "1.6.8"), .same] {
            XCTAssertFalse(FreshInstallSetup.chooseAgentNoteFolders(launch, settings: settings, defaults: defaults, isolatedToo: true))
        }
        XCTAssertEqual(settings.notesAgentFolders, ["*"], "an update keeps the whole vault")
        XCTAssertTrue(FreshInstallSetup.chooseAgentNoteFolders(.fresh, settings: settings, defaults: defaults, isolatedToo: true))
        XCTAssertEqual(settings.notesAgentFolders, ["Branches"])
        settings.set("notes.agentFolders", nil)
        XCTAssertFalse(FreshInstallSetup.chooseAgentNoteFolders(.fresh, settings: settings, defaults: defaults, isolatedToo: true), "once")
        XCTAssertEqual(settings.notesAgentFolders, ["*"])
    }
}
